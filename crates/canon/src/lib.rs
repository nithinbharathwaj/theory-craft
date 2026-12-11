//! The canonical encoding of Lua values shared with the harness's `canon.lua`
//! (`docs/design/crosscheck.md` §3).
//!
//! [`CanonValue`] is the nested form (§3.3). [`encode`] writes the exact bytes the format
//! defines, and [`decode`] reads them back:
//!
//! ```
//! use std::collections::BTreeMap;
//! use tc_canon::{self as canon, CanonKey, CanonValue, IntKey};
//!
//! let table = CanonValue::Object(BTreeMap::from([
//!     (CanonKey::Int(IntKey::try_from(1)?), CanonValue::Number(0.1)),
//!     (CanonKey::Str("#1".into()), CanonValue::Number(-0.0)),
//!     (CanonKey::Str("a/b".into()), CanonValue::Empty),
//! ]));
//! assert_eq!(
//!     canon::encode(&table),
//!     r##"{"#1":0.10000000000000001,"a~1b":{"$t":"empty"},"~21":{"$f":"-0"}}"##,
//! );
//! assert_eq!(canon::decode(canon::encode(&table).as_bytes())?, table);
//! # Ok::<(), tc_canon::Error>(())
//! ```
//!
//! Decoding is correctly rounded, so every encoded number decodes to the double it came from.
//! Decoding accepts any JSON spelling of a number, any whitespace and any key order, and rejects
//! every structure the encoder never produces ([`NonCanonicalKind`]).
//!
//! The flattened form (§3.4) writes a table as one object from [`TypedPath`] to leaf, with
//! [`encode_flat`] and [`decode_flat`]:
//!
//! ```
//! use std::collections::BTreeMap;
//! use tc_canon::{self as canon, CanonKey, CanonValue};
//!
//! let dps = (CanonKey::Str("dps".into()), CanonValue::Number(2.5));
//! let skill = CanonValue::Object(BTreeMap::from([dps]));
//! let table = CanonValue::Object(BTreeMap::from([
//!     (CanonKey::Str("SkillDPS".into()), CanonValue::Array(vec![skill])),
//!     (CanonKey::Str("a/b".into()), CanonValue::Empty),
//! ]));
//! let flat = canon::encode_flat(&table)?;
//! assert_eq!(flat, r##"{"/SkillDPS/#1/dps":2.5,"/a~1b":{"$t":"empty"}}"##);
//! assert_eq!(canon::decode_flat(flat.as_bytes())?, table);
//! # Ok::<(), tc_canon::Error>(())
//! ```

#![forbid(unsafe_code)]

mod decode;
mod encode;
mod flat;
mod key;
mod number;
mod path;

use std::collections::BTreeMap;

pub use decode::decode;
pub use encode::encode;
pub use flat::{decode_flat, encode_flat, flatten};
pub use key::{CanonKey, IntKey};
pub use path::TypedPath;

/// How deeply arrays and objects may nest in decoded input (crosscheck §3.6). The outermost
/// container is level 1, and every array or object counts, marker objects included.
pub const MAX_DEPTH: usize = 127;

/// A Lua value in the canonical nested form.
///
/// A Lua table is an [`Array`](Self::Array), an [`Object`](Self::Object) or
/// [`Empty`](Self::Empty). The encoder chooses the shape from the keys, as §3.3 defines: a
/// non-empty array, or an object whose keys are exactly `1..n`, encodes as a JSON array, and an
/// empty array or object encodes as `{"$t":"empty"}`. [`decode`] only produces the canonical
/// shape.
#[derive(Clone, Debug, PartialEq)]
pub enum CanonValue {
    /// A number. `-0`, the infinities and NaN encode as `$f` markers. A NaN's payload and sign are
    /// not kept.
    Number(f64),
    /// A boolean.
    Bool(bool),
    /// A string.
    Str(String),
    /// A table whose keys are exactly `1..n`, in index order.
    Array(Vec<CanonValue>),
    /// Any other non-empty table.
    Object(BTreeMap<CanonKey, CanonValue>),
    /// The empty table, `{"$t":"empty"}`.
    Empty,
    /// A Lua function, `{"$fn":"<site>","key":"<key>"}`.
    Function {
        /// `<file relative to PoB src/>:<linedefined>`.
        site: String,
        /// The function's stable key.
        key: String,
    },
}

/// The rule of the canonical form that a decoded input breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum NonCanonicalKind {
    /// A JSON `null`; Lua `nil` has no encoding.
    #[error("null has no encoding")]
    Null,
    /// An empty JSON array or object; the empty table is `{"$t":"empty"}`.
    #[error("empty array or object")]
    EmptyContainer,
    /// An object whose keys are exactly `#1..#n`; that table is a JSON array.
    #[error("object with the keys of an array")]
    ArrayAsObject,
    /// An object key that is not an encoded string key or `#k`.
    #[error("malformed key")]
    InvalidKey,
    /// Two object keys that decode to the same table key.
    #[error("duplicate key")]
    DuplicateKey,
    /// An object with a `$`-prefixed key that is not exactly one of the markers.
    #[error("malformed marker")]
    InvalidMarker,
    /// An array or object nested deeper than [`MAX_DEPTH`].
    #[error("nested deeper than {MAX_DEPTH} levels")]
    TooDeep,
    /// A flattened-form key that is not `/` followed by encoded keys.
    #[error("malformed typed path")]
    InvalidPath,
    /// A typed path that runs through a leaf, or a leaf at a path that other paths run through.
    #[error("path is both a leaf and a table")]
    PathConflict,
    /// A non-empty array or object as a flattened-form leaf.
    #[error("table where a leaf belongs")]
    TableAsLeaf,
}

impl NonCanonicalKind {
    /// This problem, found at `path`.
    pub(crate) fn at(self, path: &TypedPath) -> crate::Error {
        crate::Error::NonCanonical {
            path: path.clone(),
            problem: self,
        }
    }
}

/// Why canon input or a canon value is rejected.
///
/// No variant carries input text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Canon input is not valid JSON. This includes invalid UTF-8, a number outside the `f64`
    /// range and trailing data.
    #[error("canon input is not valid JSON (line {line}, column {column})")]
    CanonSyntax {
        /// One-based line of the error.
        line: usize,
        /// One-based column of the error.
        column: usize,
    },
    /// Canon input is valid JSON but breaks a rule of the canonical form.
    #[error("canon input is not canonical at path \"{path}\": {problem}")]
    NonCanonical {
        /// Where the problem is: the value, or the table whose keys break the rule. It holds
        /// table keys only, never other input values.
        path: TypedPath,
        /// The rule that is broken.
        problem: NonCanonicalKind,
    },
    /// An integer table key is outside `[-2^53, 2^53]`.
    #[error("integer table key is outside ±2^53")]
    IntKeyOutOfRange,
    /// The flattened form was given a root that is not a non-empty table. Crosscheck §3.4
    /// requires a non-empty table at the root, so both directions fail closed.
    #[error("flattened form needs a non-empty table at the root")]
    FlatRoot,
}

/// Whether a table's keys are exactly `1..n` with `n ≥ 1`, which makes it an array (§3.3).
pub fn is_sequence(table: &BTreeMap<CanonKey, CanonValue>) -> bool {
    !table.is_empty()
        && table
            .keys()
            .zip(1..)
            .all(|(key, index)| matches!(key, CanonKey::Int(k) if k.get() == index))
}
