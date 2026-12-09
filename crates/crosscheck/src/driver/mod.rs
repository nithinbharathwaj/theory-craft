//! The BASE-side driver of the `crosscheck-gate` workflow (docs/design/crosscheck.md §14.2).
//!
//! A gate run is bound to one [`identity::RunIdentity`] and selects only the [`kinds`] BASE
//! supports. Everything read from an artifact or from the candidate is untrusted data: it is
//! size-capped and validated before use.

pub mod identity;
pub mod kinds;

use sha2::{Digest, Sha256};

use crate::Error;

/// The most characters an [`excerpt`] keeps.
pub const EXCERPT_LEN: usize = 200;

/// Untrusted text reduced for errors, logs and results: at most [`EXCERPT_LEN`] characters, each
/// in `[A-Za-z0-9 ._:/()=,+'-]`, anything else replaced by `?`. Idempotent. Not markdown-inert on
/// its own (GitHub auto-links `https://…` and `www.x.y`): a report renders it in a code span.
#[must_use]
pub fn excerpt(text: &str) -> String {
    text.chars()
        .take(EXCERPT_LEN)
        .map(|c| if is_excerpt_char(c) { c } else { '?' })
        .collect()
}

/// Whether `text` could be an [`excerpt`]: within the length, and only allowlisted characters
/// or the `?` that replaces the others.
#[must_use]
pub fn is_excerpt(text: &str) -> bool {
    text.chars().count() <= EXCERPT_LEN && text.chars().all(is_excerpt_char)
}

fn is_excerpt_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || " ._:/()=,+'-?".contains(c)
}

/// Lowercase hex sha256 of `bytes`.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Checks a lowercase hex digest of `len` characters (40 for a commit, 64 for a sha256).
pub(crate) fn check_hex(field: &'static str, value: &str, len: usize) -> Result<(), Error> {
    let ok = value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if ok {
        Ok(())
    } else {
        Err(Error::invalid(field, value))
    }
}

/// Checks an id against `^[a-z0-9][a-z0-9._-]{0,63}$` (design note §2).
pub(crate) fn check_id(field: &'static str, value: &str) -> Result<(), Error> {
    let mut bytes = value.bytes();
    let first_ok = bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let rest_ok = bytes
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'));
    if first_ok && rest_ok && value.len() <= 64 {
        Ok(())
    } else {
        Err(Error::invalid(field, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_of_empty_input() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn excerpts_keep_only_allowlisted_characters() {
        let hostile = "@x <!-- [a](b) | \u{202e}\n##[x]";
        assert_eq!(excerpt(hostile), "?x ??-- ?a?(b) ? ?????x?");
        assert!(!is_excerpt(hostile));
        assert!(is_excerpt(&excerpt(hostile)));
        assert!(is_excerpt("run timeout: 30s (a/b=c,d+e'f-g)"));
        assert_eq!(excerpt(&"é".repeat(500)).chars().count(), EXCERPT_LEN);
        assert!(!is_excerpt(&"x".repeat(EXCERPT_LEN + 1)));
    }

    #[test]
    fn hex_and_ids_are_validated() {
        assert!(check_hex("sha", &"a".repeat(40), 40).is_ok());
        assert!(check_hex("sha", &"A".repeat(40), 40).is_err());
        assert!(check_hex("sha", &"a".repeat(39), 40).is_err());
        assert!(check_id("id", "l4.warrior_1-a").is_ok());
        for bad in ["", "-a", "A", "a/b", &"a".repeat(65)] {
            assert!(check_id("id", bad).is_err(), "{bad}");
        }
    }
}
