//! Property tests for the modifier model: lossless round trips, and no panic on any mod-shaped
//! canon value (native only).

#![cfg(not(target_arch = "wasm32"))]
// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use tc_core::canon::{self, CanonKey, CanonValue, IntKey};
use tc_core::model::{
    Fallback, FnRef, GlobalLimit, KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue,
    Modifier, RawTag, Source, StatId, TableKey, Tag, TagKind, VarId,
};

const TWO_53: u64 = 1 << 53;

fn config() -> Config {
    Config {
        cases: 1000,
        rng_seed: RngSeed::Fixed(0x30de1),
        failure_persistence: None,
        ..Config::default()
    }
}

/// Every number but NaN, whose payload canon does not keep; biased to the edge cases.
fn number() -> impl Strategy<Value = f64> {
    prop_oneof![
        proptest::num::f64::ANY.prop_filter("NaN payloads are not kept", |x| !x.is_nan()),
        prop::sample::select(vec![-0.0, f64::INFINITY, f64::NEG_INFINITY, 5e-324, 9e15]),
    ]
}

fn text() -> impl Strategy<Value = Box<str>> {
    "[a-zA-Z:~/#$ ]{0,6}".prop_map(String::into_boxed_str)
}

fn table_key() -> impl Strategy<Value = TableKey> {
    prop_oneof![
        (-2_i64..6).prop_map(|k| TableKey::Int(IntKey::try_from(k).unwrap())),
        "[a-z#$/~]{1,5}"
            .prop_filter("`mod` holds a nested mod", |k| k != "mod")
            .prop_map(|k| TableKey::Str(k.into())),
    ]
}

fn value() -> impl Strategy<Value = ModValue> {
    let leaf = prop_oneof![
        number().prop_map(ModValue::Number),
        any::<bool>().prop_map(ModValue::Bool),
        text().prop_map(ModValue::Str),
        (text(), text()).prop_map(|(site, key)| ModValue::Function(FnRef { site, key })),
    ];
    leaf.prop_recursive(3, 32, 4, |inner| table(inner).prop_map(ModValue::Table))
}

/// A table of `values`, sometimes with a nested mod whose value is one of `values`.
fn table(values: BoxedStrategy<ModValue>) -> impl Strategy<Value = LuaTable> {
    let nested = proptest::option::of(modifier_with(values.clone()));
    (btree_map(table_key(), values, 0..4), nested).prop_map(|(entries, nested)| {
        let mut table = LuaTable::new();
        for (key, value) in entries {
            table.insert(key, value).unwrap();
        }
        table.set_nested_mod(nested);
        table
    })
}

fn name() -> impl Strategy<Value = ModName> {
    let var = "[A-Za-z]{0,5}".prop_map(|v| VarId::from_pob(&v));
    prop_oneof![
        "[A-Za-z]{0,8}"
            .prop_filter("prefixed names decode as conditions or multipliers", |n| {
                !n.starts_with("Condition:") && !n.starts_with("Multiplier:")
            })
            .prop_map(|n| ModName::Stat(StatId::from_pob(&n))),
        var.clone().prop_map(ModName::Condition),
        var.prop_map(ModName::Multiplier),
    ]
}

/// A raw tag as decoding leaves it: shared fields moved out, the reason matching its `type`.
fn tag() -> impl Strategy<Value = Tag> {
    let kind = prop::sample::select(vec!["Condition", "PerStat", "SkillType", "Bogus"]);
    let limit = proptest::option::of(
        (number(), text()).prop_map(|(limit, key)| GlobalLimit { limit, key }),
    );
    (kind, text(), limit, any::<bool>()).prop_map(|(kind, var, global_limit, unscalable)| {
        let mut table = LuaTable::new();
        let typ = ModValue::Str(kind.into());
        table.insert(TableKey::Str("type".into()), typ).unwrap();
        table
            .insert(TableKey::Str("var".into()), ModValue::Str(var))
            .unwrap();
        let reason = if kind == "Bogus" {
            Fallback::UnrecognisedType
        } else {
            Fallback::Deferred
        };
        Tag {
            kind: TagKind::Unknown(RawTag { table, reason }),
            global_limit,
            unscalable,
        }
    })
}

fn modifier() -> impl Strategy<Value = Modifier> {
    modifier_with(value())
}

/// A mod whose value is one of `values`.
fn modifier_with(values: impl Strategy<Value = ModValue>) -> impl Strategy<Value = Modifier> {
    let flags = (0..=TWO_53, 0..=TWO_53);
    let source = proptest::option::of(text().prop_map(|s| Source::new(&s)));
    let kind = prop::sample::select(ModKind::ALL.to_vec());
    (name(), kind, values, flags, source, vec(tag(), 0..4)).prop_map(
        |(name, kind, value, (flags, keyword_flags), source, tags)| Modifier {
            name,
            kind,
            value,
            flags: ModFlags::from_bits_retain(flags),
            keyword_flags: KeywordFlags::from_bits_retain(keyword_flags),
            source,
            tags: tags.into_boxed_slice(),
        },
    )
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
    fn model_survives_canon_bytes_unchanged(modifier in modifier()) {
        let bytes = canon::encode(&CanonValue::from(&modifier));
        let decoded = Modifier::try_from(&canon::decode(bytes.as_bytes()).unwrap()).unwrap();
        prop_assert_eq!(canon::encode(&CanonValue::from(&decoded)), bytes);
        prop_assert_eq!(decoded, modifier);
    }

    #[test]
    fn mod_shaped_value_fails_or_reencodes_identically(value in mod_shaped()) {
        if let Ok(modifier) = Modifier::try_from(&value) {
            prop_assert_eq!(canon::encode(&CanonValue::from(&modifier)), canon::encode(&value));
        }
    }
}
