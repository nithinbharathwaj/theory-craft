//! Base and mod lines: which a line is, its flags, range and section.

use std::collections::BTreeSet;

use tc_core::budget::Counter;
use tc_core::{ParseResult, RequestBudget};
use tc_data::AffixType;

use super::select::allows;
use super::{Mode, Reader, Stage};
use crate::ItemError;
use crate::affixes;
use crate::catalog::{without_parenthesis, without_suffix};
use crate::model::{
    Affix, AffixRange, ItemDiagnostic, LineFlag, LineSelection, ModLine, Rarity, Section,
};
use crate::modline::{self, Marked};
use crate::range::Scalars;
use crate::text;

impl<'k, 'c> Reader<'k, 'c> {
    /// Reads a line that is a base or a mod; `true` when it took in the next line.
    pub(super) fn read_mod_line(
        &mut self,
        line: &str,
        base_implicit: bool,
        budget: &mut RequestBudget,
    ) -> Result<bool, ItemError> {
        let tagged = self.tagged.get(self.at).and_then(Option::as_ref);
        let Marked {
            text,
            mut flags,
            tags,
            selection,
            range: tagged_range,
            corrupted_range,
        } = modline::mark(line, tagged);
        if flags.contains(&LineFlag::Rune) {
            flags.insert(LineFlag::Enchant);
        }
        if flags.contains(&LineFlag::Enchant) || base_implicit || self.in_granted_skills {
            flags.insert(LineFlag::Implicit);
        }
        self.note_states(&flags);
        if self.read_base_line(&text, &selection, budget)? {
            return Ok(false);
        }
        if flags.contains(&LineFlag::Implicit) {
            self.found_implicit = true;
            self.stage = Stage::Implicit;
        }
        if flags.contains(&LineFlag::Rune)
            && !flags.contains(&LineFlag::Disabled)
            && is_bonded(&text)
        {
            self.implicit_like += 1;
            return Ok(false);
        }
        self.advanced_copy |= tagged_range.is_some();
        let text = without_unscalable(text, &mut flags);
        let (text, rolled, order) = self.read_rolls(&text, &flags, budget)?;
        let scalars = Scalars {
            value: self.catalyst_scalar(&flags, &tags),
            base: corrupted_range,
        };
        let parsed = self.parse_mods(text, scalars, budget)?;
        let section = self.section_of(&flags, &parsed.text);
        if !flags.contains(&LineFlag::Disabled) && self.includes(&selection) {
            self.augment_overrides.read(&parsed.text, self.base);
        }
        if !flags.contains(&LineFlag::Rune) && !flags.contains(&LineFlag::Disabled) {
            self.change_affix_limit(&parsed.text);
        }
        let range = rolled.or(tagged_range);
        let line = (parsed.text.as_str(), &flags, &selection);
        self.note_magnitude(line, range.unwrap_or(DEFAULT_RANGE), scalars, budget)?;
        let (mods, extra, range, has_mods) = match parsed.answer {
            Some(ParseResult {
                mods: Some(mods),
                extra,
            }) => (mods, extra, range.or(Some(DEFAULT_RANGE)), true),
            _ if self.keeps_unparsed(&parsed.text) => {
                let extra = Some(parsed.text.as_str().into());
                (Vec::new(), extra, range, false)
            }
            _ => return Ok(parsed.combined),
        };
        self.keep_line(ModLine {
            section,
            text: parsed.text.into(),
            range,
            flags,
            tags,
            selection,
            corrupted_range,
            active: false,
            copies: 0,
            mods,
            extra,
            value_scalar: scalars.value,
            order,
            augment: None,
            rune_effect: None,
        });
        if has_mods {
            self.after_mod_line();
        }
        Ok(parsed.combined)
    }

    /// Marks the item desecrated, mutated or fractured when a line of its `flags` is.
    fn note_states(&mut self, flags: &BTreeSet<LineFlag>) {
        self.state.desecrated |= flags.contains(&LineFlag::Desecrated);
        self.state.mutated |= flags.contains(&LineFlag::Mutated);
        self.state.fractured |= flags.contains(&LineFlag::Fractured);
    }

    /// A mod line's text with its advanced copy rolls read: the line, the range they sit at
    /// and, for the first line after an affix header, the stat order of its affix.
    fn read_rolls(
        &mut self,
        text: &str,
        flags: &BTreeSet<LineFlag>,
        budget: &mut RequestBudget,
    ) -> Result<(String, Option<f64>, Option<f64>), ItemError> {
        let text = modline::drop_base_values(text).replace("(...)", "");
        self.advanced_copy |= modline::has_roll(&text);
        Ok(match self.take_affix(&text, flags, budget)? {
            Some((text, order)) => (text, None, order),
            None => {
                let text = modline::drop_enum_ranges(&text);
                self.extend_open_affix(&text, budget)?;
                let (text, rolled) = modline::resolve_rolls(&text);
                (text, rolled, None)
            }
        })
    }

    fn extend_open_affix(
        &mut self,
        text: &str,
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
        let Some(open) = &mut self.open_affix else {
            return Ok(());
        };
        let rolls = modline::roll_spans(text);
        let Some(last) = rolls.last() else {
            return Ok(());
        };
        let list = match open.kind {
            AffixType::Prefix => &mut self.prefixes,
            AffixType::Suffix => &mut self.suffixes,
        };
        let Some(affix) = list.get_mut(open.index) else {
            return Ok(());
        };
        let grown = open.ranges.len().saturating_add(rolls.len());
        budget.reserve_bytes(grown.saturating_mul(2 * size_of::<f64>()))?;
        open.ranges
            .extend(rolls.iter().map(modline::RollSpan::position));
        affix.range = Some(if open.ranges.len() > 1 {
            AffixRange::PerRoll(open.ranges.clone())
        } else {
            AffixRange::All(last.position())
        });
        Ok(())
    }

    /// Resolves `text`, the first mod line after an affix header that named affixes, to one of
    /// them: the affix joins the item's prefixes or suffixes, and the line is returned with its
    /// rolls as their values and with the affix's stat order. `None` when no header is pending.
    fn take_affix(
        &mut self,
        text: &str,
        flags: &BTreeSet<LineFlag>,
        budget: &mut RequestBudget,
    ) -> Result<Option<(String, Option<f64>)>, ItemError> {
        if self.pending.is_empty() {
            return Ok(None);
        }
        let candidates = std::mem::take(&mut self.pending);
        let lines: usize = candidates.iter().map(|c| c.item_mod.lines.len()).sum();
        budget.charge_iter(
            Counter::Iterations,
            lines.saturating_add(1).saturating_mul(text.len()),
        )?;
        let Some(resolved) = affixes::resolve(text, &candidates) else {
            return Ok(None);
        };
        if !resolved.tied.is_empty() {
            self.diagnostics.push(ItemDiagnostic::AffixTie {
                affix: resolved.candidate.item_mod.affix.clone(),
                ids: resolved.tied.iter().map(|&id| Box::from(id)).collect(),
            });
        }
        let affix = Affix {
            mod_id: resolved.candidate.item_mod.id.clone(),
            range: Some(resolved.range),
            flags: BTreeSet::from_iter(flags.get(&LineFlag::Fractured).copied()),
        };
        let kind = resolved.candidate.kind;
        let list = match kind {
            AffixType::Prefix => &mut self.prefixes,
            AffixType::Suffix => &mut self.suffixes,
        };
        self.open_affix = Some(OpenAffix {
            kind,
            index: list.len(),
            ranges: resolved.rolls,
        });
        list.push(affix);
        Ok(Some((resolved.text, resolved.order)))
    }

    /// Keeps a mod line in its section.
    fn keep_line(&mut self, line: ModLine) {
        if matches!(
            line.section,
            Section::Rune | Section::Enchant | Section::Implicit
        ) {
            self.implicit_like += 1;
        }
        self.lines_read.push(line);
    }

    fn section_of(&self, flags: &BTreeSet<LineFlag>, text: &str) -> Section {
        let implicits = u32::try_from(self.implicit_like).map_or(f64::MAX, f64::from);
        if flags.contains(&LineFlag::Rune) {
            Section::Rune
        } else if flags.contains(&LineFlag::Enchant) {
            Section::Enchant
        } else if text.contains("Requires Class") {
            Section::ClassRequirement
        } else if flags.contains(&LineFlag::Implicit) || implicits < self.implicit_count {
            Section::Implicit
        } else {
            Section::Explicit
        }
    }

    /// The part-by-part state after a mod line is kept.
    fn after_mod_line(&mut self) {
        if self.mode == Mode::Wiki {
            self.found_explicit = true;
            return;
        }
        match self.stage {
            Stage::FindImplicit => self.stage = Stage::Implicit,
            Stage::FindExplicit => {
                self.found_explicit = true;
                self.stage = Stage::Explicit;
            }
            Stage::Explicit => self.found_explicit = true,
            Stage::Implicit | Stage::Done => {}
        }
    }

    /// Reads `text` as a base line if it names a base; `true` when it does.
    fn read_base_line(
        &mut self,
        text: &str,
        selection: &LineSelection,
        budget: &mut RequestBudget,
    ) -> Result<bool, ItemError> {
        let mut from_name = None;
        if self.base.is_none() && matches!(self.rarity, Rarity::Normal | Rarity::Magic) {
            from_name = self.base_from_name(budget)?;
        }
        let mut name =
            from_name.unwrap_or_else(|| text.strip_prefix("Superior ").unwrap_or(text).to_owned());
        if self.bases.named(&name).is_none()
            && let Some(short) = without_suffix(&name)
        {
            name = short.to_owned();
        }
        let Some(candidates) = self.bases.named(&name) else {
            return Ok(false);
        };
        let Some(&preferred) = candidates.first() else {
            return Ok(false);
        };
        let matches = if self.uses_versions_or_groups() {
            self.includes(selection)
        } else {
            let variant = self.variants.selected;
            let base = self.variants.selected_base;
            allows(selection.variants.as_ref(), variant) && allows(selection.bases.as_ref(), base)
        };
        if matches {
            self.base_name = Some(preferred.name.to_string());
            if !matches!(self.rarity, Rarity::Normal | Rarity::Magic) {
                self.title = Some(self.name.clone());
            }
            self.candidates = (candidates.len() > 1).then_some(candidates);
            self.base = Some(preferred);
            let buffs = |usable: Option<&'c tc_data::Usable>| {
                usable.map(|usable| usable.buff.iter().map(|line| &**line).collect())
            };
            if self.flask_buffs.is_none() {
                self.flask_buffs = buffs(preferred.flask.as_ref());
            }
            if self.charm_buffs.is_none() {
                self.charm_buffs = buffs(preferred.charm.as_ref());
            }
        }
        Ok(true)
    }

    /// The base a normal or magic item's name holds: the whole name, else the longest base
    /// name inside it, whose surroundings become the name's prefix and suffix.
    fn base_from_name(&mut self, budget: &mut RequestBudget) -> Result<Option<String>, ItemError> {
        if self.name.contains("Energy Blade")
            && let Some(class) = self.item_class
        {
            let hands = if class.contains("One Hand") {
                "One Handed"
            } else {
                "Two Handed"
            };
            self.name = format!("Energy Blade {hands}");
        }
        let found = if self.bases.named(&self.name).is_some() {
            Some(self.name.clone())
        } else {
            self.longest_base_in_name(budget)?
        };
        self.name = without_parenthesis(&self.name);
        Ok(found)
    }
}

impl Reader<'_, '_> {
    /// The longest base name inside the item's name, setting the name's prefix and suffix
    /// around it. PoB searches again on every line while the item has no base; the search is
    /// kept for the name it ran on, so it runs again only when the name changed.
    fn longest_base_in_name(
        &mut self,
        budget: &mut RequestBudget,
    ) -> Result<Option<String>, ItemError> {
        let cached = self
            .name_match
            .as_ref()
            .filter(|(name, _)| *name == self.name)
            .map(|(_, found)| found.clone());
        let found = match cached {
            Some(found) => found,
            None => {
                let work = self.bases.len().saturating_mul(self.name.len().max(1));
                budget.charge_iter(Counter::Iterations, work)?;
                budget.reserve_bytes(self.name.len().saturating_mul(4))?;
                let found = self.bases.longest_within(&self.name).map(|(base, start)| {
                    let end = start + base.len();
                    NameMatch {
                        base: base.to_owned(),
                        prefix: self.name.get(..start).unwrap_or_default().to_owned(),
                        suffix: self.name.get(end..).unwrap_or_default().to_owned(),
                    }
                });
                self.name_match = Some((self.name.clone(), found.clone()));
                found
            }
        };
        Ok(found.map(|found| {
            self.name_prefix = found.prefix;
            self.name_suffix = found.suffix;
            found.base
        }))
    }
}

#[derive(Debug)]
pub(super) struct OpenAffix {
    kind: AffixType,
    index: usize,
    ranges: Vec<f64>,
}

/// A base name found inside an item's name, with the name's text before and after it.
#[derive(Clone, Debug)]
pub(super) struct NameMatch {
    base: String,
    prefix: String,
    suffix: String,
}

/// The range a line gets when its text gives none.
/// `text` without its ` - Unscalable Value` (or em dash) suffix, flagged unscalable when it had
/// one.
fn without_unscalable(text: String, flags: &mut BTreeSet<LineFlag>) -> String {
    let scalable = text
        .strip_suffix(" - Unscalable Value")
        .or_else(|| text.strip_suffix(" \u{2014} Unscalable Value"));
    match scalable {
        Some(scalable) => {
            flags.insert(LineFlag::Unscalable);
            scalable.to_owned()
        }
        None => text,
    }
}

pub(super) const DEFAULT_RANGE: f64 = 0.5;

/// A rune line's bonded text: `^Bonded:%s+`.
fn is_bonded(text: &str) -> bool {
    text.strip_prefix("Bonded:")
        .is_some_and(|rest| rest.starts_with(text::is_space))
}
