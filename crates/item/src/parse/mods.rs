//! Parsing a mod line into mods while the item is read: at its highest rolls, joined with the
//! next line when only the two parse together, and kept or dropped when it does not parse.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:ParseRaw § mod parsing, line combining,
//! getCatalystScalar; getRangedModList, ItemClass:BuildModList processModLine @ 868135ae

use std::collections::BTreeSet;

use tc_core::model::Modifier;
use tc_core::{ParseResult, RequestBudget};

use super::grammar::without_braces;
use super::{Mode, Reader, Stage};
use crate::ItemError;
use crate::model::{LineFlag, ModLine};
use crate::range::{Scalars, has_range, is_zero_value};

/// A mod line's parse: its text, joined with the next line's when they parse together, and the
/// mod source's answer.
pub(super) struct Parsed {
    pub text: String,
    pub answer: Option<ParseResult>,
    /// Whether the next line was joined in.
    pub combined: bool,
}

/// Whether PoB leaves an answer without a full parse: no mods, or a part it could not read.
fn unparsed(answer: Option<&ParseResult>) -> bool {
    answer.is_none_or(|a| a.mods.is_none() || a.extra.is_some())
}

/// `line` without its ` (word)` markers of lowercase letters, the space optional
/// (`gsub(" ?%(%l+%)", "")`).
fn without_word_markers(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('(') {
        let after = rest.get(open + 1..).unwrap_or_default();
        let len = after
            .find(|c: char| !c.is_ascii_lowercase())
            .unwrap_or(after.len());
        let head = rest.get(..open).unwrap_or_default();
        if len > 0 && after.get(len..).is_some_and(|t| t.starts_with(')')) {
            out.push_str(head.strip_suffix(' ').unwrap_or(head));
            rest = after.get(len + 1..).unwrap_or_default();
        } else {
            out.push_str(head);
            out.push('(');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

impl Reader<'_, '_> {
    /// The scalar a catalyst gives a line: its quality (20 when unknown) as a fraction above 1
    /// when one of the line's tags is the catalyst's, else 1.
    pub(super) fn catalyst_scalar(&self, flags: &BTreeSet<LineFlag>, tags: &[Box<str>]) -> f64 {
        let Some(catalyst) = self.catalyst else {
            return 1.0;
        };
        if flags.contains(&LineFlag::Unscalable) || tags.is_empty() {
            return 1.0;
        }
        let matches = catalyst.tags().iter().any(|&wanted| {
            tags.iter().any(|tag| &**tag == wanted)
                || (wanted == "prefix" && flags.contains(&LineFlag::Prefix))
                || (wanted == "suffix" && flags.contains(&LineFlag::Suffix))
        });
        if matches {
            (100.0 + self.catalyst_quality.unwrap_or(20.0)) / 100.0
        } else {
            1.0
        }
    }

    /// Parses `text` at its highest rolls; when that leaves it unparsed, tries it joined with the
    /// next line, whose answer stands either way.
    pub(super) fn parse_mods(
        &mut self,
        text: String,
        scalars: Scalars,
        budget: &mut RequestBudget,
    ) -> Result<Parsed, ItemError> {
        let ranged = self.rolls.apply(&text, 1.0, scalars, budget)?;
        let answer = self.ask(&ranged, budget)?;
        let next = self.line(self.at + 1);
        let Some(next) = next.filter(|_| unparsed(answer.as_ref())) else {
            return Ok(Parsed {
                text,
                answer,
                combined: false,
            });
        };
        let next = without_word_markers(&without_braces(next));
        let joined = format!("{text} {next}");
        let ranged = self.rolls.apply(&joined, 1.0, scalars, budget)?;
        let answer = self.ask(&ranged, budget)?;
        let combined = !unparsed(answer.as_ref());
        let text = if combined {
            format!("{text}\n{next}")
        } else {
            text
        };
        Ok(Parsed {
            text,
            answer,
            combined,
        })
    }

    /// Parses each line the selections include again at its range, as `BuildModList` does: a
    /// line whose rolls come to zero has no mods, and a parse with a part it could not read
    /// leaves the line's mods as they were.
    pub(super) fn parse_at_ranges(
        &mut self,
        lines: &mut [ModLine],
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
        let rolled = lines.iter_mut().filter(|line| {
            line.active && line.extra.is_none() && !line.flags.contains(&LineFlag::Disabled)
        });
        for line in rolled {
            if let Some(mods) = self.ranged_mods(line, budget)? {
                line.mods = mods;
            }
        }
        Ok(())
    }

    /// PoB's `getRangedModList`: the mods of `line` parsed at its range, none when its rolls
    /// come to zero; `None` when it has no range or the parse has a part it could not read.
    pub(super) fn ranged_mods(
        &mut self,
        line: &ModLine,
        budget: &mut RequestBudget,
    ) -> Result<Option<Vec<Modifier>>, ItemError> {
        let Some(range) = line.range.filter(|_| has_range(&line.text)) else {
            return Ok(None);
        };
        let scalars = Scalars {
            value: line.value_scalar,
            base: line.corrupted_range,
        };
        let text = line.text.replace('\n', " ");
        let ranged = self.rolls.apply(&text, range, scalars, budget)?;
        let answer = self.ask(&ranged, budget)?;
        if is_zero_value(&ranged) {
            return Ok(Some(Vec::new()));
        }
        Ok(match answer {
            Some(ParseResult {
                mods: Some(mods),
                extra: None,
            }) => Some(mods),
            _ => None,
        })
    }

    /// The mod source's answer for `line`, recording a line it has no answer for.
    pub(super) fn ask(
        &mut self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, ItemError> {
        let answer = self
            .rolls
            .source
            .parse(line, budget)
            .map_err(ItemError::Parse)?;
        if answer.is_none() {
            budget.reserve_bytes(line.len())?;
            self.unanswered.push(line.into());
        }
        Ok(answer)
    }

    /// Whether a line that does not parse is kept, with no mods; in a pasted item's search for
    /// its explicits, it ends the search instead.
    pub(super) fn keeps_unparsed(&mut self, text: &str) -> bool {
        if self.mode == Mode::Wiki {
            return self.found_explicit || self.stage == Stage::Explicit || self.base.is_some();
        }
        match self.stage {
            Stage::Implicit | Stage::Explicit => true,
            Stage::FindImplicit => !self.names_base_or_item(text),
            Stage::FindExplicit => {
                self.stage = Stage::Done;
                false
            }
            Stage::Done => false,
        }
    }

    /// Whether `text` is a base's name, the item's name, a `Two-Toned` line, or the base's type.
    fn names_base_or_item(&self, text: &str) -> bool {
        let of_base = self.base.is_some_and(|base| {
            *text == *base.kind
                || base
                    .sub_type
                    .as_deref()
                    .is_some_and(|sub| text == format!("{sub} {}", base.kind))
        });
        self.bases.named(text).is_some()
            || self.name == text
            || text.contains("Two-Toned")
            || of_base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_markers_go_with_the_space_before_them() {
        assert_eq!(without_word_markers("Life (implicit) x(crafted)"), "Life x");
        assert_eq!(without_word_markers("a (B) (1)"), "a (B) (1)");
    }
}
