//! Lua 5.1 pattern matching behind `PatternMatcher`, with a step budget.
//!
//! Used only by `tc-modparser`, and by `tc-crosscheck` to score it against PoB (L0 luapat).
//!
//! [`LuaPatterns`] answers `string.find` exactly as the LuaJIT that runs PoB does: the same
//! matches and captures, the same errors raised lazily, only when matching reaches the faulty
//! part of the pattern, and "pattern too complex" past [`MAX_DEPTH`] nested match calls. Every
//! step is charged to the request budget as [`Counter::Iterations`], so a pathological pattern
//! stops with [`PatError::Budget`] instead of running away.
//!
//! ```
//! use tc_core::RequestBudget;
//! use tc_luapat::{Capture, LuaPatterns, PatternMatcher, Search};
//!
//! let budget = &mut RequestBudget::default();
//! let subject = b"adds 3 to 7 fire damage";
//! let found = LuaPatterns
//!     .find(subject, b"(%d+) to (%d+)", 0, Search::Pattern, budget)?
//!     .expect("the pattern matches");
//! assert_eq!(found.range, 5..11);
//! assert_eq!(found.captures, [Capture::Text(5..6), Capture::Text(10..11)]);
//! # Ok::<(), tc_luapat::PatError>(())
//! ```

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]

mod analyse;
mod matcher;
mod pattern;

use std::ops::Range;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, Counter};

pub use analyse::{Analysis, analyse};

/// The deepest nesting of match calls before "pattern too complex" (LuaJIT's `LJ_MAX_XLEVEL`).
pub const MAX_DEPTH: usize = 200;

/// The most captures a pattern may open (Lua's `LUA_MAXCAPTURES`).
pub const MAX_CAPTURES: usize = 32;

/// How [`PatternMatcher::find`] reads the pattern, as `string.find`'s `plain` argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    /// The pattern is a Lua pattern; one without special characters is searched as plain text.
    Pattern,
    /// The pattern is plain text.
    Plain,
}

/// One capture of a match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Capture {
    /// The captured bytes, as a range of the subject.
    Text(Range<usize>),
    /// A position capture `()`: the subject offset it stood at.
    Position(usize),
}

/// A match: the matched range of the subject and the captures in pattern order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The matched bytes, as a range of the subject.
    pub range: Range<usize>,
    /// The captures; empty when the pattern has none.
    pub captures: Vec<Capture>,
}

/// Why a pattern could not be matched. `Display` is LuaJIT's message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PatError {
    /// More than [`MAX_DEPTH`] nested match calls.
    #[error("pattern too complex")]
    TooComplex,
    /// The pattern ends with an unescaped `%`.
    #[error("malformed pattern (ends with '%')")]
    EndsWithEscape,
    /// A set `[` has no closing `]`.
    #[error("malformed pattern (missing ']')")]
    MissingBracket,
    /// `%f` is not followed by a set.
    #[error("missing '[' after '%f' in pattern")]
    FrontierWithoutSet,
    /// `%b` is not followed by two characters.
    #[error("unbalanced pattern")]
    Unbalanced,
    /// A back reference `%n` names no closed capture.
    #[error("invalid capture index")]
    InvalidCaptureIndex,
    /// A `)` closes no open capture.
    #[error("invalid pattern capture")]
    InvalidPatternCapture,
    /// The pattern matched with a capture still open.
    #[error("unfinished capture")]
    UnfinishedCapture,
    /// More than [`MAX_CAPTURES`] captures.
    #[error("too many captures")]
    TooManyCaptures,
    /// The request budget ran out.
    #[error(transparent)]
    Budget(#[from] BudgetExceeded),
}

/// A string matcher with Lua 5.1 `string.find` semantics.
pub trait PatternMatcher {
    /// The first match of `pattern` in `subject` at or after byte offset `from` (clamped to the
    /// subject's length), or `None`.
    ///
    /// # Errors
    ///
    /// A [`PatError`] when matching reaches a malformed part of the pattern, nests too deep or
    /// runs out of budget.
    fn find(
        &self,
        subject: &[u8],
        pattern: &[u8],
        from: usize,
        search: Search,
        budget: &mut RequestBudget,
    ) -> Result<Option<Found>, PatError>;
}

/// The Lua 5.1 matcher of the LuaJIT that runs PoB.
#[derive(Clone, Copy, Debug, Default)]
pub struct LuaPatterns;

impl PatternMatcher for LuaPatterns {
    fn find(
        &self,
        subject: &[u8],
        pattern: &[u8],
        from: usize,
        search: Search,
        budget: &mut RequestBudget,
    ) -> Result<Option<Found>, PatError> {
        let from = from.min(subject.len());
        if search == Search::Plain || !has_specials(pattern) {
            return find_plain(subject, pattern, from, budget);
        }
        matcher::find(subject, pattern, from, budget)
    }
}

/// The subject offset `string.find` starts at for its 1-based `init`: negative values count
/// from the end, and the result is clamped to `0..=subject_len`.
///
/// ```
/// assert_eq!(tc_luapat::init_offset(1, 5), 0);
/// assert_eq!(tc_luapat::init_offset(-2, 5), 3);
/// assert_eq!(tc_luapat::init_offset(9, 5), 5);
/// ```
#[must_use]
pub fn init_offset(init: i64, subject_len: usize) -> usize {
    let len = i64::try_from(subject_len).unwrap_or(i64::MAX);
    let start = if init < 0 {
        init.saturating_add(len)
    } else {
        init.saturating_sub(1)
    };
    usize::try_from(start).map_or(0, |start| start.min(subject_len))
}

/// Whether `pattern` has a character that makes `string.find` match it as a pattern.
fn has_specials(pattern: &[u8]) -> bool {
    pattern.iter().any(|c| b"^$*+?.([%-".contains(c))
}

fn find_plain(
    subject: &[u8],
    pattern: &[u8],
    from: usize,
    budget: &mut RequestBudget,
) -> Result<Option<Found>, PatError> {
    let rest = subject.get(from..).unwrap_or_default();
    budget.charge_iter(Counter::Iterations, rest.len().saturating_add(1))?;
    let at = if pattern.is_empty() {
        Some(0)
    } else {
        rest.windows(pattern.len())
            .position(|window| window == pattern)
    };
    Ok(at.map(|at| Found {
        range: from + at..from + at + pattern.len(),
        captures: Vec::new(),
    }))
}
