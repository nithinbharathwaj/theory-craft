//! Typed paths (crosscheck §3.4).

use std::fmt;

use crate::Error;
use crate::canon::CanonKey;
use crate::canon::flat::decode_path;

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

    /// Parses an encoded typed path: `/` and a §3.2-encoded key, one or more times, as
    /// [`Self::join`] writes it. `TypedPath::parse(path.as_str())` gives back `path` for every
    /// path with at least one key.
    ///
    /// ```
    /// use tc_core::canon::{CanonKey, IntKey, TypedPath};
    ///
    /// let path = TypedPath::default()
    ///     .join(&CanonKey::Str("a/b".into()))
    ///     .join(&CanonKey::Int(IntKey::try_from(1)?));
    /// assert_eq!(path.as_str(), "/a~1b/#1");
    /// assert_eq!(TypedPath::parse("/a~1b/#1")?, path);
    /// # Ok::<(), tc_core::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`Error::NonCanonical`] for the empty path, a missing leading `/`, a key the §3.2 encoder
    /// never writes, or more keys than [`MAX_DEPTH`](crate::canon::MAX_DEPTH);
    /// [`Error::IntKeyOutOfRange`] for `#k` with `|k| > 2^53`.
    pub fn parse(path: &str) -> Result<Self, Error> {
        decode_path(path, 0)?;
        Ok(Self(path.to_owned()))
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
