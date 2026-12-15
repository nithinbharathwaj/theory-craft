//! Base and mod lines: which a line is, its flags, range and section.

use std::collections::BTreeSet;

use tc_core::RequestBudget;
use tc_core::budget::Counter;

use super::select::allows;
use super::{Mode, Reader, Stage};
use crate::ItemError;
use crate::catalog::{without_parenthesis, without_suffix};
use crate::model::{LineFlag, LineSelection, ModLine, Rarity, Section};
use crate::modline::{self, Marked};
use crate::text;

impl<'k, 'c> Reader<'k, 'c> {
    /// Reads a line that is a base or a mod.
    pub(super) fn read_mod_line(
        &mut self,
        line: &str,
        base_implicit: bool,
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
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
        if flags.contains(&LineFlag::Enchant) || base_implicit {
            flags.insert(LineFlag::Implicit);
        }
        self.state.desecrated |= flags.contains(&LineFlag::Desecrated);
        self.state.mutated |= flags.contains(&LineFlag::Mutated);
        self.state.fractured |= flags.contains(&LineFlag::Fractured);
        if self.read_base_line(&text, &selection, budget)? {
            return Ok(());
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
            return Ok(());
        }
        let text = match text.strip_suffix(" - Unscalable Value") {
            Some(scalable) => {
                flags.insert(LineFlag::Unscalable);
                scalable.to_owned()
            }
            None => text,
        };
        let text = modline::drop_enum_ranges(&modline::drop_base_values(&text));
        let (text, rolled) = modline::resolve_rolls(&text);
        let section = self.section_of(&flags, &text);
        if matches!(
            section,
            Section::Rune | Section::Enchant | Section::Implicit
        ) {
            self.implicit_like += 1;
        }
        if !flags.contains(&LineFlag::Rune) && !flags.contains(&LineFlag::Disabled) {
            self.change_affix_limit(&text);
        }
        self.lines_read.push(ModLine {
            section,
            text: text.into(),
            range: rolled.or(tagged_range).or(Some(DEFAULT_RANGE)),
            flags,
            tags,
            selection,
            corrupted_range,
            active: false,
        });
        self.after_mod_line();
        Ok(())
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

/// A base name found inside an item's name, with the name's text before and after it.
#[derive(Clone, Debug)]
pub(super) struct NameMatch {
    base: String,
    prefix: String,
    suffix: String,
}

/// The range a line gets when its text gives none.
pub(super) const DEFAULT_RANGE: f64 = 0.5;

/// A rune line's bonded text: `^Bonded:%s+`.
fn is_bonded(text: &str) -> bool {
    text.strip_prefix("Bonded:")
        .is_some_and(|rest| rest.starts_with(text::is_space))
}
