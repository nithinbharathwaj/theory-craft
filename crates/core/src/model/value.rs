//! Mod values: numbers, booleans, strings, functions, radius jewel functions and lossless Lua
//! tables.

// Behaviour reference: ModStore.lua ModStoreClass:ScaleAddMod (value.mod) @ 0ed218c5

use std::collections::BTreeMap;

use crate::canon::{CanonKey, CanonValue, IntKey, is_sequence};
use crate::error::ModProblem;
use crate::model::heap::{self, Heap};
use crate::model::{Fault, JewelFunc, Modifier, field};

/// The table key under which PoB nests a whole mod in a value (`value.mod`).
pub(crate) const MOD_KEY: &str = "mod";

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
    /// The `{ func, type }` table of a `JewelFunc` mod, as the parser makes it. Decoding never
    /// gives one: canon holds only the table.
    JewelFunc(Box<JewelFunc>),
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
///
/// Key `mod` holds a whole mod, which PoB scales and re-sources (`value.mod`), and nothing
/// else; [`nested_mod`](Self::nested_mod) reads it and the other methods leave it alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LuaTable {
    entries: BTreeMap<TableKey, ModValue>,
    nested_mod: Option<Box<Modifier>>,
}

impl LuaTable {
    /// An empty table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The value at `key`, other than the nested mod.
    #[must_use]
    pub fn get(&self, key: &TableKey) -> Option<&ModValue> {
        self.entries.get(key)
    }

    /// Sets `key` to `value`, returning the value it replaces.
    ///
    /// # Errors
    ///
    /// Gives `value` back when `key` is `mod`, which only a nested mod can hold: set that with
    /// [`set_nested_mod`](Self::set_nested_mod).
    pub fn insert(&mut self, key: TableKey, value: ModValue) -> Result<Option<ModValue>, ModValue> {
        if matches!(&key, TableKey::Str(name) if &**name == MOD_KEY) {
            return Err(value);
        }
        Ok(self.entries.insert(key, value))
    }

    /// Sets a named field. `name` is a field name of the crate, never `mod`.
    pub(crate) fn insert_field(&mut self, name: &'static str, value: ModValue) {
        if name != MOD_KEY {
            self.entries.insert(TableKey::Str(name.into()), value);
        }
    }

    /// Removes the value at `key`, other than the nested mod.
    pub(crate) fn remove(&mut self, key: &TableKey) -> Option<ModValue> {
        self.entries.remove(key)
    }

    /// A sequence: `items` at keys `1..n`. A table cannot hold 2^53 items, so every index is a
    /// valid key.
    pub(crate) fn sequence(items: impl IntoIterator<Item = ModValue>) -> Self {
        let entries = (1..)
            .zip(items)
            .filter_map(|(index, item)| Some((TableKey::Int(IntKey::try_from(index).ok()?), item)))
            .collect();
        Self {
            entries,
            nested_mod: None,
        }
    }

    /// The entries in key order, without the nested mod.
    pub fn iter(&self) -> impl Iterator<Item = (&TableKey, &ModValue)> {
        self.entries.iter()
    }

    /// The number of keys, counting `mod`.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len() + usize::from(self.nested_mod.is_some())
    }

    /// Whether the table has no keys, counting `mod`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The mod at key `mod`, if any.
    #[must_use]
    pub fn nested_mod(&self) -> Option<&Modifier> {
        self.nested_mod.as_deref()
    }

    /// Sets or clears the mod at key `mod`, returning the one it replaces.
    pub fn set_nested_mod(&mut self, modifier: Option<Modifier>) -> Option<Modifier> {
        let old = std::mem::replace(&mut self.nested_mod, modifier.map(Box::new));
        old.map(|boxed| *boxed)
    }
}

impl Heap for LuaTable {
    /// std's B-tree allocates whole nodes of 11 entries, plus 12 edges and a header in an
    /// internal node, and every node but the root holds at least 5 entries.
    fn heap(&self) -> usize {
        let word = size_of::<usize>();
        let node = 11 * (size_of::<TableKey>() + size_of::<ModValue>()) + 14 * word;
        let len = self.entries.len();
        let nodes = if len == 0 { 0 } else { 1 + len / 5 };
        let entries = self
            .entries
            .iter()
            .fold(nodes.saturating_mul(node), |bytes, (key, value)| {
                heap::sum([bytes, key.heap(), value.heap()])
            });
        let nested = self.nested_mod.as_deref().map_or(0, |modifier| {
            size_of::<Modifier>().saturating_add(modifier.heap())
        });
        entries.saturating_add(nested)
    }
}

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

    /// The most heap bytes the value owns beyond its inline size: its string, function or
    /// table, nested mods included.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        Heap::heap(self)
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
            Self::JewelFunc(jewel) => jewel.encode(),
            Self::Table(table) => encode_table(table),
        }
    }
}

impl TryFrom<&CanonValue> for ModValue {
    type Error = crate::Error;

    /// Decodes a canon value: a number, boolean, string or function, or any table.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidMod`](crate::Error::InvalidMod) for a table holding an invalid nested
    /// mod.
    fn try_from(value: &CanonValue) -> Result<Self, Self::Error> {
        Self::decode(value).map_err(Fault::into_error)
    }
}

/// Decodes a canon table. The entry under `mod` must be a valid mod; there is no raw fallback.
///
/// Decoding recurses once per level of nesting. That is bounded because
/// [`canon::decode`](crate::canon::decode) rejects input nested deeper than
/// [`canon::MAX_DEPTH`](crate::canon::MAX_DEPTH).
///
/// # Errors
///
/// A fault for a value that is not a table, or for a nested mod that is not valid.
pub(crate) fn decode_table(value: &CanonValue) -> Result<LuaTable, Fault> {
    let mut table = LuaTable::new();
    match value {
        CanonValue::Empty => {}
        CanonValue::Array(items) => {
            for (index, item) in (1..).zip(items) {
                let key =
                    IntKey::try_from(index).map_err(|_| Fault::new(ModProblem::KeyOutOfRange))?;
                let key = CanonKey::Int(key);
                table
                    .decode_entry(&key, item)
                    .map_err(|fault| fault.within(key))?;
            }
        }
        CanonValue::Object(entries) => {
            for (key, item) in entries {
                table
                    .decode_entry(key, item)
                    .map_err(|fault| fault.within(key.clone()))?;
            }
        }
        _ => return Err(Fault::new(ModProblem::WrongType)),
    }
    Ok(table)
}

impl LuaTable {
    pub(crate) fn decode_entry(&mut self, key: &CanonKey, item: &CanonValue) -> Result<(), Fault> {
        let key = match key {
            CanonKey::Int(k) => TableKey::Int(*k),
            CanonKey::Str(k) if k == MOD_KEY => {
                self.nested_mod = Some(Box::new(Modifier::decode(item)?));
                return Ok(());
            }
            CanonKey::Str(k) => TableKey::Str(k.as_str().into()),
        };
        self.entries.insert(key, ModValue::decode(item)?);
        Ok(())
    }
}

/// Encodes a table; the canon encoder picks the array, object or empty shape from the keys.
pub(crate) fn encode_table(table: &LuaTable) -> CanonValue {
    if table.is_empty() {
        return CanonValue::Empty;
    }
    let mut entries: BTreeMap<CanonKey, CanonValue> = table
        .iter()
        .map(|(key, value)| (canon_key(key), value.encode()))
        .collect();
    if let Some(modifier) = table.nested_mod() {
        entries.insert(field(MOD_KEY), CanonValue::from(modifier));
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_from_canon_decodes_scalars_and_tables_and_counts_their_heap() {
        let text = CanonValue::Str("100".into());
        let value = ModValue::try_from(&text).unwrap();
        assert_eq!(value, ModValue::Str("100".into()));
        assert!(value.heap_bytes() >= 3);
        let number = ModValue::try_from(&CanonValue::Number(1.5)).unwrap();
        assert_eq!(number, ModValue::Number(1.5));
        assert_eq!(number.heap_bytes(), 0);
        let table = ModValue::try_from(&CanonValue::Empty).unwrap();
        assert_eq!(table, ModValue::Table(LuaTable::new()));
        let bad_mod = CanonValue::Object(BTreeMap::from([(
            CanonKey::Str(MOD_KEY.into()),
            CanonValue::Number(1.0),
        )]));
        let err = ModValue::try_from(&bad_mod).unwrap_err();
        assert!(matches!(err, crate::Error::InvalidMod { .. }), "{err}");
    }
}
