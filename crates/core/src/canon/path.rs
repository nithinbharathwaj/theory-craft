//! Typed paths (crosscheck §3.4).

use std::fmt;

use crate::canon::CanonKey;

/// A typed path: each table key on the way to a value, written as `/` and the encoded key, for
/// example `/SkillDPS/#1/dps`. The empty path is the root.
///
/// Paths order by their encoded bytes, which is the order of the flattened form.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TypedPath(String);

impl TypedPath {
    /// The path to `key` in the table at this path.
    #[must_use]
    pub fn join(&self, key: &CanonKey) -> Self {
        let mut path = self.0.clone();
        path.push('/');
        key.encode_into(&mut path);
        Self(path)
    }

    /// The encoded path.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TypedPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
