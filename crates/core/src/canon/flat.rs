//! The flattened form (crosscheck §3.4): one object that maps each typed path to a leaf.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use crate::Error;
use crate::canon::decode::{Json, parse, value};
use crate::canon::encode::{push_string, push_value};
use crate::canon::{
    CanonKey, CanonValue, IntKey, MAX_DEPTH, NonCanonicalKind, TypedPath, is_sequence,
};

/// The leaves of `table`, keyed by typed path. An empty table nested in `table` is a leaf.
///
/// # Errors
///
/// [`Error::FlatRoot`] if `table` is not a non-empty table.
pub fn flatten(table: &CanonValue) -> Result<BTreeMap<TypedPath, &CanonValue>, Error> {
    if !is_table(table) {
        return Err(Error::FlatRoot);
    }
    let mut leaves = BTreeMap::new();
    collect(TypedPath::default(), table, &mut leaves)?;
    Ok(leaves)
}

/// Encodes `table` in the flattened form: compact JSON, with paths in byte order.
///
/// # Errors
///
/// [`Error::FlatRoot`] if `table` is not a non-empty table.
pub fn encode_flat(table: &CanonValue) -> Result<String, Error> {
    let mut out = String::from("{");
    for (at, (path, leaf)) in flatten(table)?.into_iter().enumerate() {
        if at > 0 {
            out.push(',');
        }
        push_string(path.as_str(), &mut out);
        out.push(':');
        push_value(leaf, &mut out);
    }
    out.push('}');
    Ok(out)
}

/// Decodes the flattened form back into the nested table, in its canonical shape.
///
/// A path is rejected as too deep when its nested table would be: `k` keys make `k` levels, and
/// one more when the leaf is a marker object.
///
/// # Errors
///
/// [`Error::FlatRoot`] unless the bytes are a non-empty JSON object, [`Error::NonCanonical`]
/// for a malformed or too deep path, a table as a leaf, a path that is both a leaf and a table,
/// or a duplicate path, and the errors of [`decode`](super::decode) for each leaf.
pub fn decode_flat(bytes: &[u8]) -> Result<CanonValue, Error> {
    let Json::Object(entries) = parse(bytes)? else {
        return Err(Error::FlatRoot);
    };
    if entries.is_empty() {
        return Err(Error::FlatRoot);
    }
    let mut root = BTreeMap::new();
    for (path, json) in entries {
        let marker_level = usize::from(matches!(json, Json::Object(_)));
        let keys = decode_path(&path, marker_level)?;
        let leaf_path = path_of(&keys);
        let leaf = value(json, &leaf_path)?;
        if is_table(&leaf) {
            return Err(NonCanonicalKind::TableAsLeaf.at(&leaf_path));
        }
        insert(&mut root, keys, leaf)?;
    }
    Ok(canonical(root))
}

fn is_table(value: &CanonValue) -> bool {
    match value {
        CanonValue::Array(items) => !items.is_empty(),
        CanonValue::Object(table) => !table.is_empty(),
        _ => false,
    }
}

fn collect<'a>(
    path: TypedPath,
    value: &'a CanonValue,
    leaves: &mut BTreeMap<TypedPath, &'a CanonValue>,
) -> Result<(), Error> {
    match value {
        CanonValue::Array(items) if !items.is_empty() => {
            for (index, item) in (1..).zip(items) {
                let key = CanonKey::Int(IntKey::try_from(index)?);
                collect(path.join(&key), item, leaves)?;
            }
        }
        CanonValue::Object(table) if !table.is_empty() => {
            for (key, item) in table {
                collect(path.join(key), item, leaves)?;
            }
        }
        leaf => {
            leaves.insert(path, leaf);
        }
    }
    Ok(())
}

/// The path of `keys` from the root.
fn path_of(keys: &[CanonKey]) -> TypedPath {
    keys.iter()
        .fold(TypedPath::default(), |path, key| path.join(key))
}

/// Decodes the keys of a flattened-form path whose leaf adds `leaf_levels` levels of nesting.
pub(crate) fn decode_path(path: &str, leaf_levels: usize) -> Result<Vec<CanonKey>, Error> {
    let Some(encoded) = path.strip_prefix('/') else {
        return Err(NonCanonicalKind::InvalidPath.at(&TypedPath::default()));
    };
    let mut keys = Vec::new();
    let mut prefix = TypedPath::default();
    for segment in encoded.split('/') {
        if keys.len() == MAX_DEPTH {
            return Err(NonCanonicalKind::TooDeep.at(&prefix));
        }
        let key = CanonKey::decode(segment, &prefix)?;
        prefix = prefix.join(&key);
        keys.push(key);
    }
    if keys.len() + leaf_levels > MAX_DEPTH {
        return Err(NonCanonicalKind::TooDeep.at(&prefix));
    }
    Ok(keys)
}

fn insert(
    root: &mut BTreeMap<CanonKey, CanonValue>,
    mut keys: Vec<CanonKey>,
    leaf: CanonValue,
) -> Result<(), Error> {
    let conflict = |keys: &[CanonKey]| NonCanonicalKind::PathConflict.at(&path_of(keys));
    let Some(last) = keys.pop() else {
        return Err(NonCanonicalKind::InvalidPath.at(&TypedPath::default()));
    };
    let mut table = root;
    for (depth, key) in keys.iter().enumerate() {
        let child = table
            .entry(key.clone())
            .or_insert_with(|| CanonValue::Object(BTreeMap::new()));
        let CanonValue::Object(child) = child else {
            return Err(conflict(keys.get(..=depth).unwrap_or_default()));
        };
        table = child;
    }
    keys.push(last.clone());
    match table.entry(last) {
        Entry::Vacant(slot) => {
            slot.insert(leaf);
            Ok(())
        }
        Entry::Occupied(slot) if matches!(slot.get(), CanonValue::Object(_)) => {
            Err(conflict(&keys))
        }
        Entry::Occupied(_) => Err(NonCanonicalKind::DuplicateKey.at(&path_of(&keys))),
    }
}

/// Turns every table built from paths whose keys are exactly `1..n` into an array.
fn canonical(table: BTreeMap<CanonKey, CanonValue>) -> CanonValue {
    let table: BTreeMap<_, _> = table
        .into_iter()
        .map(|(key, child)| match child {
            CanonValue::Object(child) => (key, canonical(child)),
            leaf => (key, leaf),
        })
        .collect();
    if is_sequence(&table) {
        CanonValue::Array(table.into_values().collect())
    } else {
        CanonValue::Object(table)
    }
}
