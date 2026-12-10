//! Property tests for the canon codec: round trips, and no panic on arbitrary input (native only).

#![cfg(not(target_arch = "wasm32"))]
// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, RngSeed, TestRunner};
use tc_core::canon::{self, CanonKey, CanonValue, IntKey, TypedPath};

mod canon_lua;

const TWO_53: i64 = 1 << 53;

fn config() -> Config {
    Config {
        cases: 1000,
        rng_seed: RngSeed::Fixed(0xca_7011),
        failure_persistence: None,
        ..Config::default()
    }
}

fn int_key(range: std::ops::RangeInclusive<i64>) -> impl Strategy<Value = CanonKey> {
    range.prop_map(|k| CanonKey::Int(IntKey::try_from(k).unwrap()))
}

/// Keys biased towards escapes, small indexes (so tables are sometimes sequences) and ±2^53.
fn key() -> impl Strategy<Value = CanonKey> {
    prop_oneof![
        int_key(-1..=4),
        int_key(-TWO_53..=TWO_53),
        Just(CanonKey::Int(IntKey::try_from(TWO_53).unwrap())),
        "[~/#$01a-c\u{e9}\u{0}\t\u{1b}]{0,4}".prop_map(CanonKey::Str),
    ]
}

fn leaf() -> impl Strategy<Value = CanonValue> {
    let text = "(?s).{0,6}";
    prop_oneof![
        proptest::num::f64::ANY.prop_map(CanonValue::Number),
        any::<bool>().prop_map(CanonValue::Bool),
        text.prop_map(CanonValue::Str),
        Just(CanonValue::Empty),
        (text, text).prop_map(|(site, key)| CanonValue::Function { site, key }),
    ]
}

fn value() -> impl Strategy<Value = CanonValue> {
    leaf().prop_recursive(4, 64, 6, |inner| {
        prop_oneof![
            vec(inner.clone(), 0..6).prop_map(CanonValue::Array),
            btree_map(key(), inner, 0..6).prop_map(CanonValue::Object),
        ]
    })
}

fn table() -> impl Strategy<Value = CanonValue> {
    btree_map(key(), value(), 1..6).prop_map(CanonValue::Object)
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn encode_then_decode_reencodes_identically(value in value()) {
        let bytes = canon::encode(&value);
        let decoded = canon::decode(bytes.as_bytes()).unwrap();
        prop_assert_eq!(canon::encode(&decoded), bytes);
    }

    #[test]
    fn finite_number_decodes_to_same_bits(bits in any::<u64>()) {
        let x = f64::from_bits(bits);
        prop_assume!(x.is_finite());
        let decoded = canon::decode(canon::encode(&CanonValue::Number(x)).as_bytes());
        let CanonValue::Number(back) = decoded.unwrap() else {
            return Err(TestCaseError::fail("not a number"));
        };
        prop_assert_eq!(back.to_bits(), bits);
    }

    #[test]
    fn decode_arbitrary_bytes_never_panics(bytes in vec(any::<u8>(), 0..256)) {
        let _ = canon::decode(&bytes);
        let _ = canon::decode_flat(&bytes);
    }

    #[test]
    fn decode_corrupted_encoding_never_panics(
        value in value(),
        at in any::<usize>(),
        byte in any::<u8>(),
    ) {
        let mut bytes = canon::encode(&value).into_bytes();
        let len = bytes.len();
        bytes[at % len] = byte;
        let _ = canon::decode(&bytes);
    }

    #[test]
    fn flat_encode_then_decode_restores_the_table(table in table()) {
        let flat = canon::encode_flat(&table).unwrap();
        let decoded = canon::decode_flat(flat.as_bytes()).unwrap();
        prop_assert_eq!(canon::encode(&decoded), canon::encode(&table));
        prop_assert_eq!(canon::encode_flat(&decoded).unwrap(), flat);
    }

    #[test]
    fn decode_flat_corrupted_encoding_never_panics(
        table in table(),
        at in any::<usize>(),
        byte in any::<u8>(),
    ) {
        let mut bytes = canon::encode_flat(&table).unwrap().into_bytes();
        let len = bytes.len();
        bytes[at % len] = byte;
        let _ = canon::decode_flat(&bytes);
    }

    #[test]
    fn typed_path_parse_inverts_join(keys in vec(key(), 1..6)) {
        let path = keys.iter().fold(TypedPath::default(), |path, key| path.join(key));
        prop_assert_eq!(TypedPath::parse(path.as_str()).unwrap(), path);
    }

    #[test]
    fn typed_path_parse_accepts_exactly_the_paths_decode_flat_accepts(
        text in "[~/#$01a\\-]{0,8}",
    ) {
        let flat = format!("{{{}:1}}", serde_json::to_string(&text).unwrap());
        let parsed = TypedPath::parse(&text);
        prop_assert_eq!(parsed.is_ok(), canon::decode_flat(flat.as_bytes()).is_ok());
        if let Ok(path) = parsed {
            prop_assert_eq!(path.as_str(), text.as_str());
        }
    }
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn random_values_round_trip_through_lua_byte_identically() {
    let mut runner = TestRunner::new(config());
    let values: Vec<CanonValue> = (0..2000)
        .map(|_| value().new_tree(&mut runner).unwrap().current())
        .collect();
    canon_lua::assert_round_trips("random", &canon_lua::lines(&values));
}
