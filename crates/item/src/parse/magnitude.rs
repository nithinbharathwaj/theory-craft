//! Lines that raise other lines' modifier magnitudes, such as `70% increased implicit Modifier
//! magnitudes`: read while the item is read, and applied to the lines they match once every line
//! is read.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:ParseRaw § modMagnitudePattern and § apply mod
//! magnitude boost to matching mods @ 868135ae

use std::collections::BTreeSet;

use tc_core::budget::Counter;
use tc_core::model::ModName;
use tc_core::{ParseResult, RequestBudget};

use super::{Reader, SCANS_PER_BYTE};
use crate::ItemError;
use crate::model::{LineFlag, LineSelection, ModLine, Section};
use crate::range::Scalars;

/// How a magnitude line changes the value scalar of the lines it matches.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    /// Adds the fraction, such as 0.7 for `70% increased`.
    Add(f64),
    /// Multiplies by the factor, 2 for `are doubled`.
    Times(f64),
}

/// A magnitude line: the lines it matches and how it changes them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Magnitude {
    /// Tags a line must all have.
    tags: Vec<Box<str>>,
    /// Tags a line must have one of, when any.
    any_tags: Option<[&'static str; 2]>,
    /// The section whose lines it matches; every implicit, explicit and enchant line when none.
    section: Option<Section>,
    change: Change,
    /// The magnitude line's own selection, which must include it on versioned items.
    selection: LineSelection,
}

/// Whether `c` is in Lua's `[%a%s]` in the C locale.
fn is_word_char(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

/// `([%a%s]*)<needle>` anchored at the start of `s`: the greedy capture before the last
/// `needle` the run of word characters reaches.
fn words_before<'a>(s: &'a str, needle: &str) -> Option<&'a str> {
    let run = s.find(|c| !is_word_char(c)).unwrap_or(s.len());
    (0..=run)
        .rev()
        .filter(|&at| s.is_char_boundary(at))
        .find(|&at| s.get(at..).is_some_and(|rest| rest.starts_with(needle)))
        .and_then(|at| s.get(..at))
}

/// `([ir][ne][cd][ru][ec][ae][sd]e?d?)` anchored at the start of `s`: the word and the rest.
fn change_word(s: &str) -> Option<(&str, &str)> {
    const CLASSES: [&[u8; 2]; 7] = [b"ir", b"ne", b"cd", b"ru", b"ec", b"ae", b"sd"];
    let bytes = s.as_bytes();
    let fits = CLASSES
        .iter()
        .enumerate()
        .all(|(at, class)| bytes.get(at).is_some_and(|b| class.contains(b)));
    if !fits {
        return None;
    }
    let mut len = CLASSES.len();
    for optional in *b"ed" {
        if bytes.get(len) == Some(&optional) {
            len += 1;
        }
    }
    Some((s.get(..len)?, s.get(len..)?))
}

/// The starts of each run of digits in `s`, each with its digits and the text after them.
fn digit_runs(s: &str) -> impl Iterator<Item = (&str, &str)> {
    s.char_indices()
        .filter(move |&(at, c)| {
            c.is_ascii_digit()
                && !s
                    .get(..at)
                    .and_then(|head| head.chars().next_back())
                    .is_some_and(|prev| prev.is_ascii_digit())
        })
        .filter_map(move |(at, _)| {
            let tail = s.get(at..)?;
            let len = tail
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(tail.len());
            Some((tail.get(..len)?, tail.get(len..)?))
        })
}

/// `(%d+)%% (<change word>)<then>`, first match: the amount, the word and what `then` read.
fn amount_change<'a>(
    s: &'a str,
    then: impl Fn(&'a str) -> Option<&'a str>,
) -> Option<(&'a str, &'a str, &'a str)> {
    digit_runs(s).find_map(|(digits, rest)| {
        let (word, rest) = change_word(rest.strip_prefix("% ")?)?;
        Some((digits, word, then(rest)?))
    })
}

/// `<amount>% increased <tags> modifier magnitudes`, with the space before the tags optional.
fn magnitudes(rest: &str) -> Option<&str> {
    const NEEDLE: &str = " modifier magnitudes";
    rest.strip_prefix(' ')
        .and_then(|after| words_before(after, NEEDLE))
        .or_else(|| words_before(rest, NEEDLE))
}

/// `<amount>% increased effect of prefixes`: `prefix` or `suffix`, as `[sp][ur][fe]fix` reads.
fn effect_of(rest: &str) -> Option<&str> {
    let kind = rest.strip_prefix(" effect of ")?;
    let bytes = kind.as_bytes();
    let fits = [b"sp", b"ur", b"fe"]
        .iter()
        .enumerate()
        .all(|(at, class)| bytes.get(at).is_some_and(|b| class.contains(b)));
    (fits && kind.get(3..).is_some_and(|t| t.starts_with("fixes"))).then(|| kind.get(..6))?
}

/// `([%a%s]*) modifier magnitudes are doubled`, first match: the tag words.
fn doubled(lower: &str) -> Option<&str> {
    const NEEDLE: &str = " modifier magnitudes are doubled";
    let first = lower.find(NEEDLE)?;
    let head = lower.get(..first)?;
    let start = head
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_word_char(c))
        .last()
        .map_or(first, |(at, _)| at);
    words_before(lower.get(start..)?, NEEDLE)
}

/// What a lowercased line says about magnitudes: the signed amount in percent, the tag words,
/// and whether the magnitudes are doubled. Patterns are tried in PoB's order; one whose word is
/// not `increased` or `reduced` gives way to the next.
fn read(lower: &str) -> Option<(f64, &str, bool)> {
    fn signed<'a>((digits, word, tags): (&str, &str, &'a str)) -> Option<(f64, &'a str, bool)> {
        let amount: f64 = digits.parse().ok()?;
        match word {
            "increased" => Some((amount, tags, false)),
            "reduced" => Some((-amount, tags, false)),
            _ => None,
        }
    }
    amount_change(lower, magnitudes)
        .and_then(signed)
        .or_else(|| amount_change(lower, effect_of).and_then(signed))
        .or_else(|| doubled(lower).map(|tags| (100.0, tags, true)))
}

impl Magnitude {
    /// The magnitude line `text`, at its rolls, selected by `selection`; none when the line
    /// changes no magnitude.
    fn of(text: &str, selection: &LineSelection) -> Option<Self> {
        let lower = text.to_lowercase();
        let (amount, words, is_doubled) = read(&lower)?;
        let change = if is_doubled {
            Change::Times(2.0)
        } else {
            Change::Add(amount / 100.0)
        };
        let (mut tags, mut any_tags, mut section) = (Vec::new(), None, None);
        if words == "explicit physical and chaos damage" {
            tags.push("damage".into());
            any_tags = Some(["physical", "chaos"]);
            section = Some(Section::Explicit);
        } else {
            for word in words.split_ascii_whitespace() {
                match word {
                    "implicit" => section = Some(Section::Implicit),
                    "explicit" => section = Some(Section::Explicit),
                    "enchant" | "enchantment" => section = Some(Section::Enchant),
                    "defence" => tags.push("defences".into()),
                    _ => tags.push(word.into()),
                }
            }
        }
        Some(Self {
            tags,
            any_tags,
            section,
            change,
            selection: selection.clone(),
        })
    }

    /// Whether the magnitude changes `line`, as its tags and the desecrated, prefix and suffix
    /// flags tell.
    fn matches(&self, line: &ModLine) -> bool {
        let flag_tags = [
            (LineFlag::Desecrated, "desecrated"),
            (LineFlag::Prefix, "prefix"),
            (LineFlag::Suffix, "suffix"),
        ];
        let tags: BTreeSet<&str> = line
            .tags
            .iter()
            .map(|tag| &**tag)
            .chain(
                flag_tags
                    .iter()
                    .filter(|(flag, _)| line.flags.contains(flag))
                    .map(|&(_, tag)| tag),
            )
            .collect();
        self.tags.iter().all(|tag| tags.contains(&**tag))
            && self
                .any_tags
                .is_none_or(|any| any.iter().any(|tag| tags.contains(tag)))
    }
}

/// Whether `line` grants a skill, which no magnitude changes.
fn grants_skill(line: &ModLine) -> bool {
    let extra_skill = ModName::from_pob("ExtraSkill");
    line.mods.iter().any(|m| m.name == extra_skill)
        || (line.extra.is_some() && line.text.to_lowercase().starts_with("grants skill:"))
}

impl Reader<'_, '_> {
    /// Notes the magnitude line `text`, at `range` (the default when none) of its rolls, unless
    /// it is disabled.
    pub(super) fn note_magnitude(
        &mut self,
        line: (&str, &BTreeSet<LineFlag>, &LineSelection),
        range: f64,
        scalars: Scalars,
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
        let (text, flags, selection) = line;
        let lower = text.to_lowercase();
        if flags.contains(&LineFlag::Disabled)
            || !(lower.contains("modifier magnitudes") || lower.contains("effect of"))
        {
            return Ok(());
        }
        let ranged = self.rolls.apply(text, range, scalars, budget)?;
        self.magnitudes.extend(Magnitude::of(&ranged, selection));
        Ok(())
    }

    /// Applies the noted magnitudes to the lines they match, on an advanced copy or a crafted
    /// item, and parses each selected line whose value scalar is not 1 again at its range.
    pub(super) fn apply_magnitudes(
        &mut self,
        lines: &mut [ModLine],
        crafted: bool,
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
        if !(self.advanced_copy || crafted) {
            return Ok(());
        }
        let magnitudes = std::mem::take(&mut self.magnitudes);
        for magnitude in &magnitudes {
            if self.uses_versions_or_groups() && !self.includes(&magnitude.selection) {
                continue;
            }
            let sections: &[Section] = match &magnitude.section {
                Some(section) => std::slice::from_ref(section),
                None => &[Section::Implicit, Section::Explicit, Section::Enchant],
            };
            for &section in sections {
                for line in lines.iter_mut().filter(|line| line.section == section) {
                    self.apply_magnitude(magnitude, line, budget)?;
                }
            }
        }
        Ok(())
    }

    /// Applies `magnitude` to `line` if it matches, and parses the line again when its value
    /// scalar is not 1. Each pair of a magnitude and a line is charged, and each new parse by
    /// the length of the line, whatever the mod source charges.
    fn apply_magnitude(
        &mut self,
        magnitude: &Magnitude,
        line: &mut ModLine,
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
        budget.charge_iter(Counter::Iterations, 1)?;
        if !self.includes(&line.selection) || line.flags.contains(&LineFlag::Unscalable) {
            return Ok(());
        }
        if magnitude.matches(line) && !grants_skill(line) {
            line.value_scalar = match magnitude.change {
                Change::Add(fraction) => line.value_scalar + fraction,
                Change::Times(factor) => line.value_scalar * factor,
            };
        }
        if line.value_scalar.total_cmp(&1.0).is_ne() {
            budget.charge_iter(
                Counter::Iterations,
                line.text.len().saturating_mul(SCANS_PER_BYTE),
            )?;
            let scalars = Scalars {
                value: line.value_scalar,
                base: Some(1.0),
            };
            let ranged =
                self.rolls
                    .apply(&line.text, line.range.unwrap_or(1.0), scalars, budget)?;
            if let Some(ParseResult {
                mods: Some(mods),
                extra,
            }) = self.ask(&ranged, budget)?
            {
                line.mods = mods;
                line.extra = extra;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_line(line: &str) -> Option<(f64, String, bool)> {
        read(line).map(|(amount, tags, doubled)| (amount, tags.to_owned(), doubled))
    }

    #[test]
    fn magnitude_lines_read_their_amount_and_tags_as_lua_patterns_do() {
        let got = read_line("70% increased implicit modifier magnitudes");
        assert_eq!(got, Some((70.0, "implicit".into(), false)));
        let got = read_line("+10% reduced modifier magnitudes");
        assert_eq!(got, Some((-10.0, String::new(), false)));
        let got = read_line("25% increased effect of suffixes");
        assert_eq!(got, Some((25.0, "suffix".into(), false)));
        let got = read_line("implicit modifier magnitudes are doubled");
        assert_eq!(got, Some((100.0, "implicit".into(), true)));
        assert_eq!(read_line("10% decreased modifier magnitudes"), None);
        assert_eq!(read_line("+(10-20) to strength"), None);
    }

    #[test]
    fn a_magnitude_matches_lines_with_all_its_tags_and_flags() {
        let selection = LineSelection::default();
        let both = Magnitude::of(
            "50% increased explicit Defence suffix modifier magnitudes",
            &selection,
        )
        .unwrap();
        assert_eq!(both.section, Some(Section::Explicit));
        let mut line = ModLine {
            section: Section::Explicit,
            text: "x".into(),
            range: None,
            flags: BTreeSet::from([LineFlag::Suffix]),
            tags: vec!["defences".into()],
            selection: selection.clone(),
            corrupted_range: None,
            active: true,
            copies: 1,
            mods: Vec::new(),
            extra: None,
            value_scalar: 1.0,
            order: None,
            augment: None,
            rune_effect: None,
        };
        assert!(both.matches(&line));
        line.flags.clear();
        assert!(!both.matches(&line));
        let mixed = Magnitude::of(
            "20% increased explicit physical and chaos damage modifier magnitudes",
            &selection,
        )
        .unwrap();
        line.tags = vec!["damage".into(), "chaos".into()];
        assert!(mixed.matches(&line));
        line.tags = vec!["damage".into(), "fire".into()];
        assert!(!mixed.matches(&line));
    }
}
