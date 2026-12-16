// Behaviour reference: Modules/ModParser.lua scan, parseMod (line:lower, line:sub) @ 868135ae

use std::ops::Range;

use tc_core::RequestBudget;
use tc_core::budget::BudgetExceeded;

/// A mod line as `parseMod` holds it: the original bytes, which matches are cut out of, and
/// their LuaJIT `string.lower` (ASCII only), which patterns are matched against.
///
/// Lowering is per byte, so an offset into one copy is the same offset into the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LineBuf {
    original: Vec<u8>,
    lowered: Vec<u8>,
}

impl LineBuf {
    /// Copies `line` twice, reserving room for the space `parseMod` appends.
    pub(crate) fn new(line: &str, budget: &mut RequestBudget) -> Result<Self, BudgetExceeded> {
        let capacity = line.len().saturating_add(1);
        budget.reserve_bytes(capacity.saturating_mul(2))?;
        let mut original = Vec::with_capacity(capacity);
        original.extend_from_slice(line.as_bytes());
        let mut lowered = Vec::with_capacity(capacity);
        lowered.extend(line.bytes().map(|byte| byte.to_ascii_lowercase()));
        Ok(Self { original, lowered })
    }

    /// The line with every cut applied, in its original case.
    pub(crate) fn original(&self) -> &[u8] {
        &self.original
    }

    /// [`original`](Self::original), ASCII-lowered.
    pub(crate) fn lowered(&self) -> &[u8] {
        &self.lowered
    }

    /// Appends a space, as `parseMod` does to the line before its modifier scans.
    pub(crate) fn push_space(&mut self) {
        self.original.push(b' ');
        self.lowered.push(b' ');
    }

    /// Empties both copies, as `line = ""`.
    pub(crate) fn clear(&mut self) {
        self.original.clear();
        self.lowered.clear();
    }

    /// Removes `range` from both copies, as `line:sub(1, start - 1) .. line:sub(end + 1)`.
    /// A range outside the line leaves it unchanged.
    pub(crate) fn cut(&mut self, range: Range<usize>) {
        if self.lowered.get(range.clone()).is_some() {
            self.original.drain(range.clone());
            self.lowered.drain(range);
        }
    }
}

#[cfg(test)]
mod tests {
    use tc_core::budget::{BudgetLimits, Counter};

    use super::*;

    fn line(text: &str) -> LineBuf {
        LineBuf::new(text, &mut RequestBudget::default()).unwrap()
    }

    #[test]
    fn new_lowers_ascii_only_and_keeps_the_original() {
        let buf = line("Adds 3 FIRE Damage É");
        assert_eq!(buf.original(), "Adds 3 FIRE Damage É".as_bytes());
        assert_eq!(buf.lowered(), "adds 3 fire damage É".as_bytes());
    }

    #[test]
    fn new_reserves_both_copies_and_the_appended_space() {
        let mut budget = RequestBudget::default();
        LineBuf::new("Abc", &mut budget).unwrap();
        assert_eq!(budget.used(Counter::Memory), 8);
    }

    #[test]
    fn new_over_the_memory_limit_fails() {
        let mut budget = RequestBudget::new(BudgetLimits::default().with(Counter::Memory, 7));
        let exceeded = LineBuf::new("Abc", &mut budget).unwrap_err();
        assert_eq!(exceeded.counter, Counter::Memory);
    }

    #[test]
    fn push_space_appends_to_both_copies() {
        let mut buf = line("Ab");
        buf.push_space();
        assert_eq!((buf.original(), buf.lowered()), (&b"Ab "[..], &b"ab "[..]));
    }

    #[test]
    fn cut_removes_the_range_from_both_copies() {
        let mut buf = line("Adds 3 Fire");
        buf.cut(4..6);
        assert_eq!(
            (buf.original(), buf.lowered()),
            (&b"Adds Fire"[..], &b"adds fire"[..])
        );
        buf.cut(9..9);
        assert_eq!(buf.original(), b"Adds Fire");
    }

    #[test]
    fn cut_inside_a_multibyte_character_keeps_the_bytes_without_panicking() {
        let mut buf = line("aÉb");
        buf.cut(1..2);
        assert_eq!(buf.original(), b"a\x89b");
        assert_eq!(buf.lowered(), b"a\x89b");
    }

    #[test]
    fn cut_outside_the_line_leaves_it_unchanged() {
        let mut buf = line("Ab");
        buf.cut(1..3);
        buf.cut(3..4);
        assert_eq!(buf.original(), b"Ab");
    }
}
