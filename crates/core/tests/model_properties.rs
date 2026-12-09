//! Property tests for the modifier model: no panic on any mod-shaped canon value, and a lossless
//! round trip whenever it decodes (native only).

#![cfg(not(target_arch = "wasm32"))]
// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use tc_core::canon::{self, CanonKey, CanonValue, IntKey};
use tc_core::model::Modifier;

fn config() -> Config {
    Config {
        cases: 1000,
        rng_seed: RngSeed::Fixed(0x30de1),
        failure_persistence: None,
        ..Config::default()
    }
}

/// Any canon value, biased to the keys and leaves a mod table has.
fn canon_value() -> impl Strategy<Value = CanonValue> {
    let leaf = prop_oneof![
        proptest::num::f64::ANY.prop_map(CanonValue::Number),
        prop::sample::select(vec![0.0, 1.0, 9_007_199_254_740_992.0]).prop_map(CanonValue::Number),
        any::<bool>().prop_map(CanonValue::Bool),
        prop::sample::select(vec!["BASE", "Flag", "Condition", "Condition:X", "K", ""])
            .prop_map(|s| CanonValue::Str(s.into())),
        Just(CanonValue::Empty),
    ];
    leaf.prop_recursive(3, 32, 5, |inner| {
        prop_oneof![
            vec(inner.clone(), 0..4).prop_map(CanonValue::Array),
            btree_map(canon_key(), inner, 0..5).prop_map(CanonValue::Object),
        ]
    })
}

fn canon_key() -> impl Strategy<Value = CanonKey> {
    let names = [
        "name",
        "type",
        "value",
        "flags",
        "keywordFlags",
        "source",
        "mod",
        "globalLimit",
        "globalLimitKey",
        "unscalable",
        "var",
    ];
    prop_oneof![
        (1_i64..4).prop_map(|k| CanonKey::Int(IntKey::try_from(k).unwrap())),
        prop::sample::select(names.to_vec()).prop_map(|k| CanonKey::Str(k.into())),
    ]
}

fn mod_shaped() -> impl Strategy<Value = CanonValue> {
    let base = BTreeMap::from([
        (CanonKey::Str("name".into()), CanonValue::Str("Life".into())),
        (CanonKey::Str("type".into()), CanonValue::Str("BASE".into())),
        (CanonKey::Str("value".into()), CanonValue::Number(1.0)),
        (CanonKey::Str("flags".into()), CanonValue::Number(0.0)),
        (
            CanonKey::Str("keywordFlags".into()),
            CanonValue::Number(0.0),
        ),
    ]);
    btree_map(canon_key(), canon_value(), 0..5).prop_map(move |changes| {
        let mut table = base.clone();
        table.extend(changes);
        CanonValue::Object(table)
    })
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn mod_shaped_value_fails_or_reencodes_identically(value in mod_shaped()) {
        if let Ok(modifier) = Modifier::try_from(&value) {
            prop_assert_eq!(canon::encode(&CanonValue::from(&modifier)), canon::encode(&value));
        }
    }
}
