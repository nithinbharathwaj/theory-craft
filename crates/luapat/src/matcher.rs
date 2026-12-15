//! The pattern interpreter behind [`LuaPatterns`](crate::LuaPatterns).
//!
//! The pattern is read item by item as matching reaches it, never compiled ahead, because Lua
//! raises a malformed-pattern error only when matching gets to the malformed item. Offsets past
//! the end of the pattern or subject read as NUL, as Lua's C strings do: a pattern ends at its
//! first NUL, and `%f` and `%b` see NUL past the subject's end.

// Behaviour reference: Modules/ModParser.lua scan (string.find under the pinned LuaJIT) @ 868135ae

use tc_core::RequestBudget;
use tc_core::budget::Counter;

use crate::pattern::{Class, Item, Pattern, Quantifier};
use crate::{Capture, Found, MAX_CAPTURES, MAX_DEPTH, PatError};

type Step = Result<Option<usize>, PatError>;

/// The length state of one capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Span {
    Open,
    Position,
    Closed(usize),
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    start: usize,
    span: Span,
}

struct Matcher<'a> {
    subject: &'a [u8],
    pattern: Pattern<'a>,
    budget: &'a mut RequestBudget,
    depth: usize,
    level: usize,
    slots: [Slot; MAX_CAPTURES],
}

/// Finds `pattern`, which has a special character, in `subject` from offset `from`.
pub(crate) fn find(
    subject: &[u8],
    pattern: &[u8],
    from: usize,
    budget: &mut RequestBudget,
) -> Result<Option<Found>, PatError> {
    let pattern = Pattern::new(pattern);
    let mut matcher = Matcher {
        subject,
        pattern,
        budget,
        depth: 0,
        level: 0,
        slots: [Slot {
            start: 0,
            span: Span::Open,
        }; MAX_CAPTURES],
    };
    for start in from..=subject.len() {
        matcher.depth = 0;
        matcher.level = 0;
        if let Some(end) = matcher.descend(start, 0)? {
            return Ok(Some(Found {
                range: start..end,
                captures: matcher.captures()?,
            }));
        }
        if pattern.anchored() {
            break;
        }
    }
    Ok(None)
}

impl Matcher<'_> {
    fn byte(&self, s: usize) -> u8 {
        self.subject.get(s).copied().unwrap_or(0)
    }

    fn step(&mut self) -> Result<(), PatError> {
        Ok(self.budget.charge_iter(Counter::Iterations, 1)?)
    }

    /// One nested match call: what Lua counts toward [`MAX_DEPTH`].
    fn descend(&mut self, s: usize, p: usize) -> Step {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(PatError::TooComplex);
        }
        let end = self.items(s, p);
        self.depth -= 1;
        end
    }

    /// Matches the items from `p` on at subject offset `s`; the end of the match, if any.
    fn items(&mut self, mut s: usize, mut p: usize) -> Step {
        loop {
            self.step()?;
            match self.pattern.item(p)? {
                Item::End => return Ok(Some(s)),
                Item::EndAnchor => return Ok((s == self.subject.len()).then_some(s)),
                Item::Position { next } => return self.open(s, next, Span::Position),
                Item::Open { next } => return self.open(s, next, Span::Open),
                Item::Close { next } => return self.close(s, next),
                Item::Balanced { open, close, next } => match self.balanced(s, open, close)? {
                    Some(end) => (s, p) = (end, next),
                    None => return Ok(None),
                },
                Item::Frontier { set, next } => {
                    let before = s.checked_sub(1).map_or(0, |i| self.byte(i));
                    if self.pattern.in_set(before, set) || !self.pattern.in_set(self.byte(s), set) {
                        return Ok(None);
                    }
                    p = next;
                }
                Item::BackReference { digit, next } => match self.back_reference(s, digit)? {
                    Some(end) => (s, p) = (end, next),
                    None => return Ok(None),
                },
                Item::Single {
                    class,
                    quantifier,
                    next,
                } => {
                    let here = self.single_at(s, class);
                    match quantifier {
                        Quantifier::Optional => {
                            if here && let Some(end) = self.descend(s + 1, next)? {
                                return Ok(Some(end));
                            }
                            p = next;
                        }
                        Quantifier::Star => return self.longest(s, class, next),
                        Quantifier::Plus if here => return self.longest(s + 1, class, next),
                        Quantifier::Plus => return Ok(None),
                        Quantifier::Lazy => return self.shortest(s, class, next),
                        Quantifier::One if here => (s, p) = (s + 1, next),
                        Quantifier::One => return Ok(None),
                    }
                }
            }
        }
    }

    /// Whether the subject byte at `s` exists and matches `class`.
    fn single_at(&self, s: usize, class: Class) -> bool {
        self.subject
            .get(s)
            .is_some_and(|&c| self.pattern.matches(c, class))
    }

    /// `%b` with delimiters `open` and `close`: the end of the balanced run starting at `s`, if
    /// any.
    fn balanced(&mut self, s: usize, open: u8, close: u8) -> Step {
        if self.byte(s) != open {
            return Ok(None);
        }
        let mut depth = 1_usize;
        for (i, &c) in self.subject.iter().enumerate().skip(s + 1) {
            self.budget.charge_iter(Counter::Iterations, 1)?;
            if c == close {
                depth -= 1;
                if depth == 0 {
                    return Ok(Some(i + 1));
                }
            } else if c == open {
                depth += 1;
            }
        }
        Ok(None)
    }

    fn back_reference(&mut self, s: usize, digit: u8) -> Step {
        let slot = usize::from(digit)
            .checked_sub(usize::from(b'1'))
            .filter(|&l| l < self.level)
            .and_then(|l| self.slots.get(l).copied())
            .filter(|slot| slot.span != Span::Open)
            .ok_or(PatError::InvalidCaptureIndex)?;
        let Span::Closed(len) = slot.span else {
            return Ok(None);
        };
        let captured = self.subject.get(slot.start..slot.start + len);
        let here = self.subject.get(s..s.saturating_add(len));
        Ok((captured.is_some() && captured == here).then_some(s + len))
    }

    fn open(&mut self, s: usize, p: usize, span: Span) -> Step {
        let level = self.level;
        let slot = self.slots.get_mut(level).ok_or(PatError::TooManyCaptures)?;
        *slot = Slot { start: s, span };
        self.level += 1;
        let end = self.descend(s, p)?;
        if end.is_none() {
            self.level -= 1;
        }
        Ok(end)
    }

    fn close(&mut self, s: usize, p: usize) -> Step {
        let open = self
            .slots
            .iter()
            .take(self.level)
            .rposition(|slot| slot.span == Span::Open);
        let slot = open
            .and_then(|l| self.slots.get_mut(l))
            .ok_or(PatError::InvalidPatternCapture)?;
        slot.span = Span::Closed(s - slot.start);
        let end = self.descend(s, p)?;
        if end.is_none()
            && let Some(slot) = open.and_then(|l| self.slots.get_mut(l))
        {
            slot.span = Span::Open;
        }
        Ok(end)
    }

    /// `*` and `+`: the longest run of `class` from `s` that lets the rest, from `next`, match.
    fn longest(&mut self, s: usize, class: Class, next: usize) -> Step {
        let mut run = 0;
        while self.single_at(s + run, class) {
            self.step()?;
            run += 1;
        }
        for len in (0..=run).rev() {
            if let Some(end) = self.descend(s + len, next)? {
                return Ok(Some(end));
            }
        }
        Ok(None)
    }

    /// `-`: the shortest run of `class` from `s` that lets the rest, from `next`, match.
    fn shortest(&mut self, mut s: usize, class: Class, next: usize) -> Step {
        loop {
            if let Some(end) = self.descend(s, next)? {
                return Ok(Some(end));
            }
            if !self.single_at(s, class) {
                return Ok(None);
            }
            s += 1;
        }
    }

    fn captures(&mut self) -> Result<Vec<Capture>, PatError> {
        let slots = self.slots.get(..self.level).unwrap_or_default();
        self.budget
            .reserve_bytes(slots.len() * size_of::<Capture>())?;
        slots
            .iter()
            .map(|slot| match slot.span {
                Span::Open => Err(PatError::UnfinishedCapture),
                Span::Position => Ok(Capture::Position(slot.start)),
                Span::Closed(len) => Ok(Capture::Text(slot.start..slot.start + len)),
            })
            .collect()
    }
}
