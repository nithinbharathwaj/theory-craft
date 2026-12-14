//! The pattern interpreter behind [`LuaPatterns`](crate::LuaPatterns).
//!
//! The pattern is read item by item as matching reaches it, never compiled ahead, because Lua
//! raises a malformed-pattern error only when matching gets to the malformed item. Offsets past
//! the end of the pattern or subject read as NUL, as Lua's C strings do: a pattern ends at its
//! first NUL, and `%f` and `%b` see NUL past the subject's end.

// Behaviour reference: Modules/ModParser.lua scan (string.find under the pinned LuaJIT) @ 868135ae

use tc_core::RequestBudget;
use tc_core::budget::Counter;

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
    pattern: &'a [u8],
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
    let pattern = pattern.split(|&c| c == 0).next().unwrap_or_default();
    let (anchored, body) = match pattern.strip_prefix(b"^") {
        Some(body) => (true, body),
        None => (false, pattern),
    };
    let mut matcher = Matcher {
        subject,
        pattern: body,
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
        if anchored {
            break;
        }
    }
    Ok(None)
}

impl Matcher<'_> {
    fn pat(&self, p: usize) -> u8 {
        self.pattern.get(p).copied().unwrap_or(0)
    }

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
            match (self.pat(p), self.pat(p + 1)) {
                (0, _) => return Ok(Some(s)),
                (b'(', b')') => return self.open(s, p + 2, Span::Position),
                (b'(', _) => return self.open(s, p + 1, Span::Open),
                (b')', _) => return self.close(s, p + 1),
                (b'$', 0) => return Ok((s == self.subject.len()).then_some(s)),
                (b'%', b'b') => match self.balanced(s, p + 2)? {
                    Some(end) => (s, p) = (end, p + 4),
                    None => return Ok(None),
                },
                (b'%', b'f') => {
                    p += 2;
                    if self.pat(p) != b'[' {
                        return Err(PatError::FrontierWithoutSet);
                    }
                    let next = self.item_end(p)?;
                    let before = s.checked_sub(1).map_or(0, |i| self.byte(i));
                    if self.in_set(before, p, next - 1) || !self.in_set(self.byte(s), p, next - 1) {
                        return Ok(None);
                    }
                    p = next;
                }
                (b'%', digit @ b'0'..=b'9') => match self.back_reference(s, digit)? {
                    Some(end) => (s, p) = (end, p + 2),
                    None => return Ok(None),
                },
                _ => {
                    let next = self.item_end(p)?;
                    let here = self.single_at(s, p, next);
                    match self.pat(next) {
                        b'?' => {
                            if here && let Some(end) = self.descend(s + 1, next + 1)? {
                                return Ok(Some(end));
                            }
                            p = next + 1;
                        }
                        b'*' => return self.longest(s, p, next),
                        b'+' if here => return self.longest(s + 1, p, next),
                        b'+' => return Ok(None),
                        b'-' => return self.shortest(s, p, next),
                        _ if here => (s, p) = (s + 1, next),
                        _ => return Ok(None),
                    }
                }
            }
        }
    }

    /// The offset just past the single-character item at `p`.
    fn item_end(&self, p: usize) -> Result<usize, PatError> {
        match self.pat(p) {
            b'%' if self.pat(p + 1) == 0 => Err(PatError::EndsWithEscape),
            b'%' => Ok(p + 2),
            b'[' => {
                let mut q = p + 1 + usize::from(self.pat(p + 1) == b'^');
                loop {
                    let c = self.pat(q);
                    if c == 0 {
                        return Err(PatError::MissingBracket);
                    }
                    q += 1;
                    if c == b'%' && self.pat(q) != 0 {
                        q += 1;
                    }
                    if self.pat(q) == b']' {
                        return Ok(q + 1);
                    }
                }
            }
            _ => Ok(p + 1),
        }
    }

    /// Whether the subject byte at `s` exists and matches the item spanning `p..next`.
    fn single_at(&self, s: usize, p: usize, next: usize) -> bool {
        self.subject
            .get(s)
            .is_some_and(|&c| self.single(c, p, next))
    }

    fn single(&self, c: u8, p: usize, next: usize) -> bool {
        match self.pat(p) {
            b'.' => true,
            b'%' => in_class(c, self.pat(p + 1)),
            b'[' => self.in_set(c, p, next - 1),
            literal => literal == c,
        }
    }

    /// Whether `c` is in the set from `[` at `open` to `]` at `close`.
    fn in_set(&self, c: u8, open: usize, close: usize) -> bool {
        let negated = self.pat(open + 1) == b'^';
        let mut p = open + usize::from(negated) + 1;
        while p < close {
            let item = self.pat(p);
            let found = if item == b'%' {
                p += 1;
                in_class(c, self.pat(p))
            } else if self.pat(p + 1) == b'-' && p + 2 < close {
                p += 2;
                (item..=self.pat(p)).contains(&c)
            } else {
                item == c
            };
            if found {
                return !negated;
            }
            p += 1;
        }
        negated
    }

    /// `%b` with the delimiters at `p`: the end of the balanced run starting at `s`, if any.
    fn balanced(&mut self, s: usize, p: usize) -> Step {
        let (open, close) = (self.pat(p), self.pat(p + 1));
        if open == 0 || close == 0 {
            return Err(PatError::Unbalanced);
        }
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

    /// `*` and `+`: the longest run of the item at `p` from `s` that lets the rest match.
    fn longest(&mut self, s: usize, p: usize, next: usize) -> Step {
        let mut run = 0;
        while self.single_at(s + run, p, next) {
            self.step()?;
            run += 1;
        }
        for len in (0..=run).rev() {
            if let Some(end) = self.descend(s + len, next + 1)? {
                return Ok(Some(end));
            }
        }
        Ok(None)
    }

    /// `-`: the shortest run of the item at `p` from `s` that lets the rest match.
    fn shortest(&mut self, mut s: usize, p: usize, next: usize) -> Step {
        loop {
            if let Some(end) = self.descend(s, next + 1)? {
                return Ok(Some(end));
            }
            if !self.single_at(s, p, next) {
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

/// Whether `c` is in the class `%<class>`: LuaJIT's ASCII classes (Lua 5.1's and `%g`), upper
/// case for the complement; any other character stands for itself.
fn in_class(c: u8, class: u8) -> bool {
    let member = match class.to_ascii_lowercase() {
        b'a' => c.is_ascii_alphabetic(),
        b'c' => c.is_ascii_control(),
        b'd' => c.is_ascii_digit(),
        b'g' => c.is_ascii_graphic(),
        b'l' => c.is_ascii_lowercase(),
        b'p' => c.is_ascii_punctuation(),
        b's' => matches!(c, b'\t'..=b'\r' | b' '),
        b'u' => c.is_ascii_uppercase(),
        b'w' => c.is_ascii_alphanumeric(),
        b'x' => c.is_ascii_hexdigit(),
        b'z' => c == 0,
        _ => return class == c,
    };
    member != class.is_ascii_uppercase()
}
