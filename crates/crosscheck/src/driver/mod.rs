//! The BASE-side driver of the `crosscheck-gate` workflow (docs/design/crosscheck.md §14.2).
//!
//! `plan` writes a [`plan::Plan`] bound to a [`identity::RunIdentity`], selecting only
//! [`kinds`] BASE supports; `collect` stages its inputs with [`staging::stage_verified`],
//! runs the candidate in the [`sandbox`] through a [`session`] over [`protocol`] v1 and writes
//! [`results::Results`]; `evaluate` checks those with [`results::verify`]. Everything read from
//! an artifact or from the candidate is untrusted data: it is size-capped and validated before
//! use. The serde types are the schemas of `plan.json` and `results.json`.

pub mod identity;
pub mod kinds;
pub mod log;
pub mod plan;
pub mod protocol;
pub mod results;
pub mod sandbox;
pub mod session;
pub mod staging;

use std::io::Read;

use serde::de::DeserializeOwned;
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

/// Reads `reader` to its end, but never more than `cap + 1` bytes, and fails with
/// [`Error::TooLarge`] if it holds more than `cap`.
pub fn read_capped(what: &'static str, reader: impl Read, cap: u64) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    reader
        .take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| Error::io(format!("reading {what}"), e))?;
    if bytes.len() as u64 > cap {
        return Err(Error::TooLarge {
            what,
            len: cap.saturating_add(1),
            cap,
        });
    }
    Ok(bytes)
}

/// Parses `bytes` as JSON into `T` after checking them against `cap`.
pub(crate) fn parse_capped<T: DeserializeOwned>(
    what: &'static str,
    bytes: &[u8],
    cap: u64,
) -> Result<T, Error> {
    let len = bytes.len() as u64;
    if len > cap {
        return Err(Error::TooLarge { what, len, cap });
    }
    serde_json::from_slice(bytes).map_err(|source| Error::Schema {
        what,
        source: source.into(),
    })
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

/// Checks a relative path whose components are ids: no root, no `..`, no empty component.
pub(crate) fn check_rel_path(field: &'static str, value: &str) -> Result<(), Error> {
    let ok = value.len() <= 256
        && value
            .split('/')
            .all(|part| part != ".." && check_id(field, part).is_ok());
    if ok {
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
    fn hex_ids_and_paths_are_validated() {
        assert!(check_hex("sha", &"a".repeat(40), 40).is_ok());
        assert!(check_hex("sha", &"A".repeat(40), 40).is_err());
        assert!(check_hex("sha", &"a".repeat(39), 40).is_err());
        assert!(check_id("id", "l4.warrior_1-a").is_ok());
        for bad in ["", "-a", "A", "a/b", &"a".repeat(65)] {
            assert!(check_id("id", bad).is_err(), "{bad}");
        }
        assert!(check_rel_path("path", "items/a.json").is_ok());
        for bad in ["/etc/passwd", "a/../b", "..", "a//b", "a/", "a\\b"] {
            assert!(check_rel_path("path", bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn read_capped_accepts_the_cap_and_rejects_one_byte_more() {
        assert_eq!(read_capped("doc", &b"1234"[..], 4).unwrap(), b"1234");
        let err = read_capped("doc", &b"12345"[..], 4).unwrap_err();
        assert!(matches!(
            err,
            Error::TooLarge {
                what: "doc",
                len: 5,
                cap: 4
            }
        ));
        let endless = std::io::repeat(7);
        let err = read_capped("doc", endless, 8).unwrap_err();
        assert!(matches!(err, Error::TooLarge { len: 9, .. }));
    }

    #[test]
    fn capped_parse_rejects_oversized_and_malformed() {
        let err = parse_capped::<u32>("doc", b"12345", 4).unwrap_err();
        assert!(matches!(err, Error::TooLarge { len: 5, cap: 4, .. }));
        let err = parse_capped::<u32>("doc", b"\"x\"", 4).unwrap_err();
        assert!(matches!(err, Error::Schema { what: "doc", .. }));
        assert_eq!(parse_capped::<u32>("doc", b"7", 4).unwrap(), 7);
    }
}
