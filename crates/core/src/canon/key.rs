//! Table keys and their escapes (crosscheck §3.2).

use crate::Error;

/// The largest integer key magnitude, `2^53`: every integer up to it is an exact `f64`.
const MAX_INT_KEY: i64 = 1 << 53;

/// An integer table key in `[-2^53, 2^53]`, encoded as `#k`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IntKey(i64);

impl IntKey {
    /// The key's value.
    #[must_use]
    pub fn get(self) -> i64 {
        self.0
    }
}

impl TryFrom<i64> for IntKey {
    type Error = Error;

    /// Fails with [`Error::IntKeyOutOfRange`] outside `[-2^53, 2^53]`.
    fn try_from(key: i64) -> Result<Self, Error> {
        if (-MAX_INT_KEY..=MAX_INT_KEY).contains(&key) {
            Ok(Self(key))
        } else {
            Err(Error::IntKeyOutOfRange)
        }
    }
}

/// A Lua table key that the canonical form can encode. Any other key is an encoding error, which
/// this type rules out.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CanonKey {
    /// An integer key, encoded as `#k`.
    Int(IntKey),
    /// A string key, encoded with the escapes `~0`, `~1`, a leading `~2` and a leading `~3`.
    Str(String),
}

impl CanonKey {
    /// Appends the encoded key (before JSON string escaping) to `out`.
    pub(crate) fn encode_into(&self, out: &mut String) {
        match self {
            Self::Int(key) => {
                out.push('#');
                out.push_str(&key.get().to_string());
            }
            Self::Str(key) => {
                for (at, c) in key.char_indices() {
                    match c {
                        '~' => out.push_str("~0"),
                        '/' => out.push_str("~1"),
                        '#' if at == 0 => out.push_str("~2"),
                        '$' if at == 0 => out.push_str("~3"),
                        c => out.push(c),
                    }
                }
            }
        }
    }
}
