//! Table keys and their escapes (crosscheck §3.2).

use crate::Error;
use crate::canon::{NonCanonicalKind, TypedPath};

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

    /// Decodes one encoded key of the table at `table`. Only the exact output of
    /// [`Self::encode_into`] is accepted.
    pub(crate) fn decode(encoded: &str, table: &TypedPath) -> Result<Self, Error> {
        let invalid = || NonCanonicalKind::InvalidKey.at(table);
        if let Some(digits) = encoded.strip_prefix('#') {
            return decode_int(digits).ok_or_else(invalid)?.map(Self::Int);
        }
        let mut key = String::with_capacity(encoded.len());
        let mut chars = encoded.chars();
        let mut leading = true;
        while let Some(c) = chars.next() {
            let decoded = match (c, leading) {
                ('~', _) => match (chars.next(), leading) {
                    (Some('0'), _) => '~',
                    (Some('1'), _) => '/',
                    (Some('2'), true) => '#',
                    (Some('3'), true) => '$',
                    _ => return Err(invalid()),
                },
                ('/', _) | ('$', true) => return Err(invalid()),
                (c, _) => c,
            };
            key.push(decoded);
            leading = false;
        }
        Ok(Self::Str(key))
    }
}

/// Decodes the digits of `#k`: `0`, or an optional `-` and digits without a leading zero. `None`
/// if the digits are malformed.
fn decode_int(digits: &str) -> Option<Result<IntKey, Error>> {
    let magnitude = digits.strip_prefix('-').unwrap_or(digits);
    let canonical = match magnitude.as_bytes() {
        [b'0'] => magnitude.len() == digits.len(),
        [b'1'..=b'9', rest @ ..] => rest.iter().all(u8::is_ascii_digit),
        _ => false,
    };
    canonical.then(|| {
        let key: i64 = digits.parse().map_err(|_| Error::IntKeyOutOfRange)?;
        IntKey::try_from(key)
    })
}
