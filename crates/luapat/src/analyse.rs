// Behaviour reference: Modules/ModParser.lua scan (string.find under the pinned LuaJIT) @ 868135ae

use std::mem;

use crate::pattern::{Item, Pattern, Quantifier};
use crate::{MAX_CAPTURES, MAX_DEPTH, PatError, Search, has_specials};

/// What a pattern statically guarantees about every subject it matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Analysis {
    literal: Vec<u8>,
    captures: usize,
}

impl Analysis {
    /// The longest run of bytes every match contains; empty when the pattern has none.
    #[must_use]
    pub fn literal(&self) -> &[u8] {
        &self.literal
    }

    /// How many captures every match gives; 0 for a plain search.
    #[must_use]
    pub fn captures(&self) -> usize {
        self.captures
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CaptureState {
    Open,
    Done,
}

/// The run of literal bytes being collected and the longest one ended so far.
#[derive(Debug, Default)]
struct Runs {
    run: Vec<u8>,
    longest: Vec<u8>,
}

impl Runs {
    fn push(&mut self, byte: Option<u8>) {
        match byte {
            Some(byte) => self.run.push(byte),
            None => self.end(),
        }
    }

    fn end(&mut self) {
        if self.run.len() > self.longest.len() {
            self.longest = mem::take(&mut self.run);
        }
        self.run.clear();
    }

    fn into_longest(mut self) -> Vec<u8> {
        self.end();
        self.longest
    }
}

fn open_capture(captures: &mut Vec<CaptureState>, state: CaptureState) -> Result<(), PatError> {
    if captures.len() == MAX_CAPTURES {
        return Err(PatError::TooManyCaptures);
    }
    captures.push(state);
    Ok(())
}

/// Checks `pattern` statically and finds its longest mandatory literal.
///
/// An accepted pattern never makes [`PatternMatcher::find`](crate::PatternMatcher::find) raise
/// anything but [`PatError::Budget`], and every subject it matches contains
/// [`Analysis::literal`]. A plain search's literal is the whole pattern.
///
/// ```
/// use tc_luapat::{Search, analyse};
///
/// let analysis = analyse(b"(%d+)%% increased fire damage", Search::Pattern)?;
/// assert_eq!(analysis.literal(), b"% increased fire damage");
/// # Ok::<(), tc_luapat::PatError>(())
/// ```
///
/// # Errors
///
/// The [`PatError`] matching could raise somewhere in `pattern`: a malformed item, a bad capture
/// or back reference, or [`PatError::TooComplex`] when one more than the recursing items (a
/// capture open or close, an item quantified `*`, `+`, `-` or `?`) exceeds [`MAX_DEPTH`].
pub fn analyse(pattern: &[u8], search: Search) -> Result<Analysis, PatError> {
    if search == Search::Plain || !has_specials(pattern) {
        return Ok(Analysis {
            literal: pattern.to_vec(),
            captures: 0,
        });
    }
    let pattern = Pattern::new(pattern);
    let mut captures = Vec::new();
    let mut recursing = 0_usize;
    let mut runs = Runs::default();
    let mut p = 0;
    loop {
        p = match pattern.item(p)? {
            Item::End | Item::EndAnchor => break,
            Item::Open { next } => {
                open_capture(&mut captures, CaptureState::Open)?;
                recursing += 1;
                next
            }
            Item::Position { next } => {
                open_capture(&mut captures, CaptureState::Done)?;
                recursing += 1;
                next
            }
            Item::Close { next } => {
                let open = captures
                    .iter_mut()
                    .rfind(|state| **state == CaptureState::Open)
                    .ok_or(PatError::InvalidPatternCapture)?;
                *open = CaptureState::Done;
                recursing += 1;
                next
            }
            Item::BackReference { digit, next } => {
                usize::from(digit)
                    .checked_sub(usize::from(b'1'))
                    .and_then(|level| captures.get(level))
                    .filter(|&&state| state == CaptureState::Done)
                    .ok_or(PatError::InvalidCaptureIndex)?;
                runs.end();
                next
            }
            Item::Balanced { next, .. } | Item::Frontier { next, .. } => {
                runs.end();
                next
            }
            Item::Single {
                class,
                quantifier,
                next,
            } => {
                let literal = pattern.literal(class);
                match quantifier {
                    Quantifier::One => runs.push(literal),
                    Quantifier::Plus => {
                        runs.push(literal);
                        runs.end();
                    }
                    Quantifier::Optional | Quantifier::Star | Quantifier::Lazy => runs.end(),
                }
                if quantifier != Quantifier::One {
                    recursing += 1;
                }
                next
            }
        };
    }
    if captures.contains(&CaptureState::Open) {
        return Err(PatError::UnfinishedCapture);
    }
    if recursing >= MAX_DEPTH {
        return Err(PatError::TooComplex);
    }
    Ok(Analysis {
        literal: runs.into_longest(),
        captures: captures.len(),
    })
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;

    use super::*;
    use crate::{Found, LuaPatterns, PatternMatcher};

    fn literal(pattern: &str) -> Result<String, PatError> {
        let analysis = analyse(pattern.as_bytes(), Search::Pattern)?;
        Ok(String::from_utf8_lossy(analysis.literal()).into_owned())
    }

    #[test]
    fn analyse_each_construct_yields_its_longest_mandatory_literal() {
        let cases = [
            ("ab", "ab"),
            ("^abc$", "abc"),
            ("ab(cd)e", "abcde"),
            ("a()bc", "abc"),
            ("%%%.x%a", "%.x"),
            ("%qrs.", "rs"),
            ("x^y$z", "x^y$z"),
            ("$x$", "$x"),
            ("ab?cd", "cd"),
            ("abc*de", "ab"),
            ("ab-cd", "cd"),
            ("abc+de", "abc"),
            ("a.+bc", "bc"),
            ("ab[cd]ef", "ab"),
            ("ab%dcde", "cde"),
            ("ab.cde", "cde"),
            ("ab%b()cde", "cde"),
            ("ab%f[%w]cde", "cde"),
            ("(a)bc%1de", "abc"),
            ("a*b-c?", ""),
            ("*+?-", "*"),
        ];
        for (pattern, want) in cases {
            assert_eq!(literal(pattern), Ok(want.to_owned()), "{pattern:?}");
        }
    }

    #[test]
    fn analyse_plain_or_without_specials_takes_the_whole_pattern() {
        let plain = analyse(b"a.(b)", Search::Plain).unwrap();
        assert_eq!((plain.literal(), plain.captures()), (&b"a.(b)"[..], 0));
        let no_specials = analyse(b"a)b]\0c", Search::Pattern).unwrap();
        assert_eq!(no_specials.literal(), b"a)b]\0c");
    }

    #[test]
    fn analyse_counts_text_and_position_captures_but_not_escaped_parentheses() {
        let cases = [("abc", 0), ("%(a%)", 0), ("[(]a", 0), ("(a)()(b(c))", 4)];
        for (pattern, want) in cases {
            let got = analyse(pattern.as_bytes(), Search::Pattern).unwrap();
            assert_eq!(got.captures(), want, "{pattern:?}");
        }
    }

    #[test]
    fn analyse_pattern_ends_at_its_first_nul() {
        assert_eq!(literal("ab.\0cdefg[").unwrap(), "ab");
    }

    #[test]
    fn analyse_malformed_pattern_returns_the_error_find_would_raise() {
        let cases = [
            ("a.%", PatError::EndsWithEscape),
            ("a.[b", PatError::MissingBracket),
            ("%fa", PatError::FrontierWithoutSet),
            ("%f[a", PatError::MissingBracket),
            ("%bx", PatError::Unbalanced),
            ("%0", PatError::InvalidCaptureIndex),
            ("(a)%2", PatError::InvalidCaptureIndex),
            ("(a%1)", PatError::InvalidCaptureIndex),
            ("a.)", PatError::InvalidPatternCapture),
            ("(a", PatError::UnfinishedCapture),
            ("(a$", PatError::UnfinishedCapture),
        ];
        for (pattern, want) in cases {
            assert_eq!(literal(pattern), Err(want), "{pattern:?}");
        }
    }

    #[test]
    fn analyse_well_formed_captures_and_references_are_accepted() {
        for pattern in ["()%1", "(a(b)%2)%1", "[%]]+", "%b)("] {
            assert!(literal(pattern).is_ok(), "{pattern:?}");
        }
    }

    fn find(pattern: &str, subject: &str) -> Result<Option<Found>, PatError> {
        let budget = &mut RequestBudget::default();
        LuaPatterns.find(
            subject.as_bytes(),
            pattern.as_bytes(),
            0,
            Search::Pattern,
            budget,
        )
    }

    /// `n` items alternating `a` and `b` under `quantifier`, and the subject each matches once.
    fn quantified_chain(quantifier: &str, n: usize) -> (String, String) {
        let letters = || ["a", "b"].into_iter().cycle().take(n);
        let pattern = letters()
            .map(|letter| format!("{letter}{quantifier}"))
            .collect();
        (pattern, letters().collect())
    }

    #[test]
    fn analyse_depth_bound_at_the_limit_accepts_and_one_more_is_too_complex() {
        for (quantifier, want) in [("*", ""), ("-", ""), ("?", ""), ("+", "a")] {
            let (deepest, subject) = quantified_chain(quantifier, MAX_DEPTH - 1);
            assert_eq!(literal(&deepest), Ok(want.to_owned()), "{deepest}");
            assert!(find(&deepest, &subject).unwrap().is_some(), "{deepest}");
            let (too_deep, subject) = quantified_chain(quantifier, MAX_DEPTH);
            assert_eq!(literal(&too_deep), Err(PatError::TooComplex), "{too_deep}");
            assert_eq!(
                find(&too_deep, &subject),
                Err(PatError::TooComplex),
                "{too_deep}"
            );
        }
        let captured = |n| format!("{}({})", "()".repeat(MAX_CAPTURES - 1), "a?".repeat(n));
        let subject = "a".repeat(MAX_DEPTH);
        let deepest = captured(MAX_DEPTH - MAX_CAPTURES - 2);
        assert_eq!(literal(&deepest), Ok(String::new()));
        assert!(find(&deepest, &subject).unwrap().is_some());
        let too_deep = captured(MAX_DEPTH - MAX_CAPTURES - 1);
        assert_eq!(literal(&too_deep), Err(PatError::TooComplex));
        assert_eq!(find(&too_deep, &subject), Err(PatError::TooComplex));
    }

    #[test]
    fn analyse_capture_count_at_the_limit_accepts_and_one_more_is_too_many() {
        let most = "()".repeat(MAX_CAPTURES);
        assert_eq!(literal(&most), Ok(String::new()));
        assert_eq!(
            find(&most, "").unwrap().unwrap().captures.len(),
            MAX_CAPTURES
        );
        let too_many = "()".repeat(MAX_CAPTURES + 1);
        assert_eq!(literal(&too_many), Err(PatError::TooManyCaptures));
        assert_eq!(find(&too_many, ""), Err(PatError::TooManyCaptures));
    }
}
