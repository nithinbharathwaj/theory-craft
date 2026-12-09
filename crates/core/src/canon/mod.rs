//! The canonical encoding of Lua values shared with the harness's `canon.lua`
//! (`docs/design/crosscheck.md` §3).
//!
//! [`CanonValue`] is the nested form (§3.3), and [`encode`] writes the exact bytes the format
//! defines:
//!
//! ```
//! use std::collections::BTreeMap;
//! use tc_core::canon::{self, CanonKey, CanonValue, IntKey};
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
//! # Ok::<(), tc_core::Error>(())
//! ```

mod encode;
mod key;
mod number;
mod path;

use std::collections::BTreeMap;

pub use encode::encode;
pub use key::{CanonKey, IntKey};
pub use path::TypedPath;

/// A Lua value in the canonical nested form.
///
/// A Lua table is an [`Array`](Self::Array), an [`Object`](Self::Object) or
/// [`Empty`](Self::Empty). The encoder chooses the shape from the keys, as §3.3 defines: a
/// non-empty array, or an object whose keys are exactly `1..n`, encodes as a JSON array, and an
/// empty array or object encodes as `{"$t":"empty"}`.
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

/// Whether a table's keys are exactly `1..n` with `n ≥ 1`, which makes it an array (§3.3).
pub(crate) fn is_sequence(table: &BTreeMap<CanonKey, CanonValue>) -> bool {
    !table.is_empty()
        && table
            .keys()
            .zip(1..)
            .all(|(key, index)| matches!(key, CanonKey::Int(k) if k.get() == index))
}
