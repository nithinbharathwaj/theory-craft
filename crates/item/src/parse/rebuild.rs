//! Rebuilding the lines of the item's named runes from the rune data, as PoB does when every
//! named rune is known.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:ParseRaw § rune rebuild (lines 1455-1494),
//! ItemClass:UpdateRunes (lines 2299-2371) @ 868135ae

use std::collections::{BTreeMap, BTreeSet};

use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_data::ItemBase;

use super::Reader;
use crate::ItemError;
use crate::model::{LineFlag, LineSelection, ModLine, Section};
use crate::runes::{self, AugmentTypes, RuneLine};

impl Reader<'_, '_> {
    /// Drops the sockets and runes of a base that takes none, else rebuilds the rune lines.
    pub(super) fn settle_runes(
        &mut self,
        base: &ItemBase,
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
        let socketable = base.weapon.is_some()
            || base.armour.is_some()
            || ["wand", "staff", "sceptre"]
                .iter()
                .any(|tag| base.has_tag(tag))
            || self.sockets > 0;
        if socketable {
            self.rebuild_runes(base, budget)?;
        } else {
            self.sockets = 0;
            self.runes.clear();
        }
        Ok(())
    }

    /// Replaces the rune lines read with those the named runes grant on `base`, keeping as
    /// many lines disabled per stripped text as were.
    fn rebuild_runes(
        &mut self,
        base: &ItemBase,
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
        if self.runes.is_empty() || !self.rune_catalog.knows_all(&self.runes) {
            return Ok(());
        }
        let mut disabled: BTreeMap<String, usize> = BTreeMap::new();
        for line in self.lines_read.iter().filter(|line| is_rune(line)) {
            if line.flags.contains(&LineFlag::Disabled) {
                *disabled.entry(runes::stripped(&line.text)).or_default() += 1;
            }
        }
        let active: Vec<&str> = self
            .lines_read
            .iter()
            .filter(|line| self.includes(&line.selection))
            .map(|line| &*line.text)
            .collect();
        let types = AugmentTypes::of(base, active);
        let sockets = usize::try_from(self.sockets).unwrap_or(usize::MAX);
        budget.charge_iter(Counter::Iterations, self.runes.len())?;
        let lines = runes::rune_lines(self.rune_catalog, &self.runes, sockets, &types)
            .map_err(|_| ItemError::UnevenRuneValues)?;
        self.lines_read.retain(|line| !is_rune(line));
        for line in lines {
            let mut rebuilt = self.rune_line(line, budget)?;
            let key = runes::stripped(&rebuilt.text);
            if let Some(count) = disabled.get_mut(&key).filter(|count| **count > 0) {
                *count -= 1;
                rebuilt.flags.insert(LineFlag::Disabled);
            }
            self.lines_read.push(rebuilt);
        }
        Ok(())
    }

    /// The mod line of a rune line, its text parsed without `Bonded: `.
    fn rune_line(
        &mut self,
        line: RuneLine,
        budget: &mut RequestBudget,
    ) -> Result<ModLine, ItemError> {
        let (mods, extra) = match self.ask(line.parse_text(), budget)? {
            Some(answer) => (answer.mods.unwrap_or_default(), answer.extra),
            None => (Vec::new(), Some(line.parse_text().into())),
        };
        let mut flags = BTreeSet::from([LineFlag::Rune, LineFlag::Enchant]);
        if line.bonded {
            flags.insert(LineFlag::Bonded);
        }
        Ok(ModLine {
            section: Section::Rune,
            text: line.display.into(),
            range: None,
            flags,
            tags: Vec::new(),
            selection: LineSelection::default(),
            corrupted_range: None,
            active: true,
            mods,
            extra,
            value_scalar: 1.0,
            order: Some(line.order),
        })
    }
}

/// Whether `line` is one of PoB's `runeModLines`.
fn is_rune(line: &ModLine) -> bool {
    line.flags.contains(&LineFlag::Rune)
}
