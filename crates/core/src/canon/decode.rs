//! The canonical nested decoder (crosscheck §3.1 to §3.3 and §3.6).
//!
//! Decoding has two steps: `serde_json` parses the bytes into a [`Json`] tree that keeps every
//! object entry (so duplicates stay visible) and stops descending below [`MAX_DEPTH`], then
//! [`value`] applies the canonical form's rules.

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::Error;
use crate::canon::{
    CanonKey, CanonValue, IntKey, MAX_DEPTH, NonCanonicalKind, TypedPath, is_sequence,
};

/// Decodes canonical nested bytes into a [`CanonValue`].
///
/// Numbers are correctly rounded. Arrays and objects nest at most [`MAX_DEPTH`] levels.
///
/// # Errors
///
/// [`Error::CanonSyntax`] if the bytes are not JSON, [`Error::NonCanonical`] if they break a
/// rule of the canonical form, and [`Error::IntKeyOutOfRange`] for a key `#k` with `|k| > 2^53`.
pub fn decode(bytes: &[u8]) -> Result<CanonValue, Error> {
    value(parse(bytes)?, &TypedPath::default())
}

/// Parses JSON bytes into a [`Json`] tree, without applying any canonical rule.
pub(super) fn parse(bytes: &[u8]) -> Result<Json, Error> {
    let syntax = |error: serde_json::Error| Error::CanonSyntax {
        line: error.line(),
        column: error.column(),
    };
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    // JsonSeed bounds the recursion at MAX_DEPTH and skips anything deeper iteratively.
    deserializer.disable_recursion_limit();
    let json = JsonSeed { depth: 0 }
        .deserialize(&mut deserializer)
        .map_err(syntax)?;
    deserializer.end().map_err(syntax)?;
    Ok(json)
}

/// A parsed JSON value whose objects keep every entry in input order.
pub(super) enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
    /// An array or object nested deeper than [`MAX_DEPTH`], skipped unparsed.
    TooDeep,
}

/// Applies the rules of the canonical nested form to a value parsed at `path`.
pub(super) fn value(json: Json, path: &TypedPath) -> Result<CanonValue, Error> {
    match json {
        Json::Null => Err(NonCanonicalKind::Null.at(path)),
        Json::TooDeep => Err(NonCanonicalKind::TooDeep.at(path)),
        Json::Bool(b) => Ok(CanonValue::Bool(b)),
        Json::Number(x) => Ok(CanonValue::Number(x)),
        Json::Str(s) => Ok(CanonValue::Str(s)),
        Json::Array(items) if items.is_empty() => Err(NonCanonicalKind::EmptyContainer.at(path)),
        Json::Array(items) => (1..)
            .zip(items)
            .map(|(index, item)| {
                let key = CanonKey::Int(IntKey::try_from(index)?);
                value(item, &path.join(&key))
            })
            .collect::<Result<_, _>>()
            .map(CanonValue::Array),
        Json::Object(entries) if entries.iter().any(|(key, _)| key.starts_with('$')) => {
            marker(entries).ok_or_else(|| NonCanonicalKind::InvalidMarker.at(path))
        }
        Json::Object(entries) if entries.is_empty() => {
            Err(NonCanonicalKind::EmptyContainer.at(path))
        }
        Json::Object(entries) => table(entries, path),
    }
}

fn table(entries: Vec<(String, Json)>, path: &TypedPath) -> Result<CanonValue, Error> {
    let mut table = BTreeMap::new();
    for (key, json) in entries {
        let key = CanonKey::decode(&key, path)?;
        let child = value(json, &path.join(&key))?;
        if table.insert(key, child).is_some() {
            return Err(NonCanonicalKind::DuplicateKey.at(path));
        }
    }
    if is_sequence(&table) {
        return Err(NonCanonicalKind::ArrayAsObject.at(path));
    }
    Ok(CanonValue::Object(table))
}

fn marker(mut entries: Vec<(String, Json)>) -> Option<CanonValue> {
    entries.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    match <[(String, Json); 1]>::try_from(entries) {
        Ok([(key, Json::Str(tag))]) => match (key.as_str(), tag.as_str()) {
            ("$f", "-0") => Some(CanonValue::Number(-0.0)),
            ("$f", "inf") => Some(CanonValue::Number(f64::INFINITY)),
            ("$f", "-inf") => Some(CanonValue::Number(f64::NEG_INFINITY)),
            ("$f", "nan") => Some(CanonValue::Number(f64::NAN)),
            ("$t", "empty") => Some(CanonValue::Empty),
            _ => None,
        },
        Ok(_) => None,
        Err(entries) => match <[(String, Json); 2]>::try_from(entries) {
            Ok([(fn_tag, Json::Str(site)), (key_tag, Json::Str(key))])
                if fn_tag == "$fn" && key_tag == "key" =>
            {
                Some(CanonValue::Function { site, key })
            }
            _ => None,
        },
    }
}

/// Parses one JSON value inside `depth` enclosing arrays and objects.
#[derive(Clone, Copy)]
struct JsonSeed {
    depth: usize,
}

impl<'de> DeserializeSeed<'de> for JsonSeed {
    type Value = Json;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Json, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl JsonSeed {
    /// The seed for the values inside a container at this seed's level, or `None` when that
    /// container is deeper than [`MAX_DEPTH`].
    fn inner(self) -> Option<Self> {
        let depth = self.depth + 1;
        (depth <= MAX_DEPTH).then_some(Self { depth })
    }
}

impl<'de> Visitor<'de> for JsonSeed {
    type Value = Json;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_bool<E>(self, b: bool) -> Result<Json, E> {
        Ok(Json::Bool(b))
    }

    // An integer literal converts with round-to-nearest-even, which is the correctly rounded
    // value of its decimal text.
    fn visit_i64<E>(self, n: i64) -> Result<Json, E> {
        Ok(Json::Number(n as f64))
    }

    fn visit_u64<E>(self, n: u64) -> Result<Json, E> {
        Ok(Json::Number(n as f64))
    }

    fn visit_f64<E>(self, x: f64) -> Result<Json, E> {
        Ok(Json::Number(x))
    }

    fn visit_str<E>(self, s: &str) -> Result<Json, E> {
        Ok(Json::Str(s.to_owned()))
    }

    fn visit_string<E>(self, s: String) -> Result<Json, E> {
        Ok(Json::Str(s))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
        let Some(inner) = self.inner() else {
            while seq.next_element::<IgnoredAny>()?.is_some() {}
            return Ok(Json::TooDeep);
        };
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(inner)? {
            items.push(item);
        }
        Ok(Json::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
        let Some(inner) = self.inner() else {
            while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            return Ok(Json::TooDeep);
        };
        let mut entries = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            entries.push((key, map.next_value_seed(inner)?));
        }
        Ok(Json::Object(entries))
    }
}
