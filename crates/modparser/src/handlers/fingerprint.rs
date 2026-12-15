//! The fingerprint a binding is written against: a function's own record and every record its
//! function upvalues reach, so a change to a shared helper or a captured closure changes it.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};
use tc_core::canon::{CanonKey, CanonValue, encode};
use tc_data::{Captured, Enums, HandlerRef};

/// How many hex digits of the sha256 a fingerprint keeps, as `source_digest` does.
const DIGITS: usize = 16;

/// The fingerprint of the function `key` in `functions`: the first 16 hex digits of the sha256
/// of the canonical encoding of each record it reaches, itself included, one per line in key
/// order. `None` when a reached record is missing.
pub(crate) fn fingerprint(functions: &BTreeMap<Box<str>, HandlerRef>, key: &str) -> Option<String> {
    let mut reached = BTreeSet::new();
    let mut pending = vec![key];
    while let Some(key) = pending.pop() {
        if !reached.insert(key) {
            continue;
        }
        let function = functions.get(key)?;
        pending.extend(
            function
                .upvalues
                .iter()
                .filter_map(|upvalue| match &upvalue.value {
                    Captured::Value(CanonValue::Function { key, .. }) => Some(key.as_str()),
                    Captured::Value(_) | Captured::Nil | Captured::Named => None,
                }),
        );
    }
    let mut hasher = Sha256::new();
    for key in reached {
        let function = functions.get(key)?;
        hasher.update(encode(&record(function)));
        hasher.update(b"\n");
    }
    Some(hex(hasher))
}

/// The fingerprint of the `ModFlag`, `KeywordFlag` and `SkillType` globals: the first 16 hex
/// digits of the sha256 of every constant, one `<table>.<name>=<value>` per line in name order.
pub(crate) fn globals(enums: &Enums) -> String {
    let mut hasher = Sha256::new();
    for (table, constants) in enums {
        for (name, value) in constants {
            hasher.update(format!("{table}.{name}={value}\n"));
        }
    }
    hex(hasher)
}

/// The first [`DIGITS`] hex digits of `hasher`'s digest.
fn hex(hasher: Sha256) -> String {
    let mut hex: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    hex.truncate(DIGITS);
    hex
}

/// The parts of a record that define what the function does: its key, its source digest and
/// its upvalues; its site and lines only locate it.
fn record(function: &HandlerRef) -> CanonValue {
    let field = |name: &str, value| (CanonKey::Str(name.into()), value);
    let upvalues = (function.upvalues.iter()).map(|upvalue| {
        let value = match &upvalue.value {
            Captured::Value(value) => field("value", value.clone()),
            Captured::Nil => field("nil", CanonValue::Bool(true)),
            Captured::Named => field("named", CanonValue::Bool(true)),
        };
        let name = field("name", CanonValue::Str(upvalue.name.to_string()));
        CanonValue::Object([name, value].into_iter().collect())
    });
    CanonValue::Object(
        [
            field("key", CanonValue::Str(function.key.to_string())),
            field(
                "source_digest",
                CanonValue::Str(function.source_digest.to_string()),
            ),
            field("upvalues", CanonValue::Array(upvalues.collect())),
        ]
        .into_iter()
        .collect(),
    )
}
