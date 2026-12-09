//! Mod values: numbers, booleans, strings, functions and lossless Lua tables.

use std::collections::BTreeMap;

use crate::canon::{CanonKey, CanonValue, IntKey, is_sequence};
use crate::error::ModProblem;
use crate::model::{Fault, field};

/// A mod's `value`, or a value inside a value table.
///
/// Numbers keep their exact bit pattern, including `-0`, the infinities and NaN.
#[derive(Clone, Debug, PartialEq)]
pub enum ModValue {
    /// A Lua number.
    Number(f64),
    /// A Lua boolean.
    Bool(bool),
    /// A Lua string.
    Str(Box<str>),
    /// A Lua function, named by its canon `$fn` marker.
    Function(FnRef),
    /// A Lua table, such as a LIST payload. Typing a payload is its consumer's job.
    Table(LuaTable),
}

/// A Lua function value: where PoB defines it and its stable key (crosscheck §3.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FnRef {
    /// `<file relative to PoB src/>:<linedefined>`.
    pub site: Box<str>,
    /// The function's stable key.
    pub key: Box<str>,
}

/// A Lua table key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TableKey {
    /// An integer key in `[-2^53, 2^53]`.
    Int(IntKey),
    /// A string key.
    Str(Box<str>),
}

/// A Lua table, kept losslessly. Key order carries no meaning: canon sorts keys when encoding.
pub type LuaTable = BTreeMap<TableKey, ModValue>;

impl ModValue {
    pub(crate) fn decode(value: &CanonValue) -> Result<Self, Fault> {
        Ok(match value {
            CanonValue::Number(x) => Self::Number(*x),
            CanonValue::Bool(b) => Self::Bool(*b),
            CanonValue::Str(s) => Self::Str(s.as_str().into()),
            CanonValue::Function { site, key } => Self::Function(FnRef {
                site: site.as_str().into(),
                key: key.as_str().into(),
            }),
            CanonValue::Empty | CanonValue::Array(_) | CanonValue::Object(_) => {
                Self::Table(decode_table(value)?)
            }
        })
    }

    pub(crate) fn encode(&self) -> CanonValue {
        match self {
            Self::Number(x) => CanonValue::Number(*x),
            Self::Bool(b) => CanonValue::Bool(*b),
            Self::Str(s) => CanonValue::Str(s.as_ref().to_owned()),
            Self::Function(f) => CanonValue::Function {
                site: f.site.as_ref().to_owned(),
                key: f.key.as_ref().to_owned(),
            },
            Self::Table(table) => encode_table(table),
        }
    }
}

/// Decodes a canon table.
///
/// Decoding recurses once per level of nesting. That is bounded because
/// [`canon::decode`](crate::canon::decode) rejects input nested deeper than
/// [`canon::MAX_DEPTH`](crate::canon::MAX_DEPTH).
///
/// # Errors
///
/// A fault for a value that is not a table, or for a key out of range.
pub(crate) fn decode_table(value: &CanonValue) -> Result<LuaTable, Fault> {
    let mut table = LuaTable::new();
    match value {
        CanonValue::Empty => {}
        CanonValue::Array(items) => {
            for (index, item) in (1..).zip(items) {
                let key =
                    IntKey::try_from(index).map_err(|_| Fault::new(ModProblem::KeyOutOfRange))?;
                let key = CanonKey::Int(key);
                let entry = decode_entry(&key, item).map_err(|fault| fault.within(key))?;
                table.insert(entry.0, entry.1);
            }
        }
        CanonValue::Object(entries) => {
            for (key, item) in entries {
                let entry = decode_entry(key, item).map_err(|fault| fault.within(key.clone()))?;
                table.insert(entry.0, entry.1);
            }
        }
        _ => return Err(Fault::new(ModProblem::WrongType)),
    }
    Ok(table)
}

fn decode_entry(key: &CanonKey, item: &CanonValue) -> Result<(TableKey, ModValue), Fault> {
    Ok(match key {
        CanonKey::Int(k) => (TableKey::Int(*k), ModValue::decode(item)?),
        CanonKey::Str(k) => (TableKey::Str(k.as_str().into()), ModValue::decode(item)?),
    })
}

/// Encodes a table; the canon encoder picks the array, object or empty shape from the keys.
pub(crate) fn encode_table(table: &LuaTable) -> CanonValue {
    if table.is_empty() {
        return CanonValue::Empty;
    }
    let entries: BTreeMap<CanonKey, CanonValue> = table
        .iter()
        .map(|(key, value)| (canon_key(key), value.encode()))
        .collect();
    if is_sequence(&entries) {
        CanonValue::Array(entries.into_values().collect())
    } else {
        CanonValue::Object(entries)
    }
}

fn canon_key(key: &TableKey) -> CanonKey {
    match key {
        TableKey::Int(k) => CanonKey::Int(*k),
        TableKey::Str(k) => field(k),
    }
}
