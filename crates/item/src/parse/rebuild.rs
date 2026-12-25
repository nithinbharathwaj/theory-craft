//! Rebuilding the lines of the item's runes from the rune data, as PoB does when every named
//! rune is known, or once it has inferred the runes of an item that names none.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:ParseRaw § rune rebuild (lines 1455-1494, 1685-1690),
//! ItemClass:UpdateRunes (lines 2299-2371) @ 868135ae

use std::collections::{BTreeMap, BTreeSet};

use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_data::ItemBase;

use super::Reader;
use crate::ItemError;
use crate::model::{ItemDiagnostic, LineFlag, LineSelection, ModLine, Section};
use crate::runes::{self, AugmentTypes, RuneLine};

impl Reader<'_, '_> {
    /// Drops the sockets and runes of a base that takes none; else rebuilds the lines of named
    /// runes, and infers the runes of an item that names none from its rune lines.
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
        if !socketable {
            self.sockets = 0;
            self.runes.clear();
            return Ok(());
        }
        let types = AugmentTypes::of(base, &self.augment_overrides);
        let unnamed = self.runes.is_empty();
        if !unnamed && self.rune_catalog.knows_all(&self.runes) {
            let mut disabled: BTreeMap<String, usize> = BTreeMap::new();
            for line in self.lines_read.iter().filter(|line| is_rune(line)) {
                if line.flags.contains(&LineFlag::Disabled) {
                    *disabled.entry(runes::stripped(&line.text)).or_default() += 1;
                }
            }
            self.update_runes(&types, disabled, budget)?;
        }
        self.infer_runes(&types, unnamed, budget)?;
        if unnamed && !self.runes.is_empty() {
            self.update_runes(&types, BTreeMap::new(), budget)?;
        }
        Ok(())
    }

    /// PoB's `UpdateRunes`: replaces the rune lines with those the runes grant for `types`,
    /// the first of each stripped text in `disabled` disabled, as many as it counts.
    fn update_runes(
        &mut self,
        types: &AugmentTypes,
        mut disabled: BTreeMap<String, usize>,
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
        let sockets = usize::try_from(self.sockets).unwrap_or(usize::MAX);
        budget.charge_iter(Counter::Iterations, self.runes.len())?;
        if types.soul_core_count() > 1 {
            budget.charge_iter(Counter::Iterations, self.runes.len().saturating_mul(24))?;
            let shows =
                runes::soul_core_order_shows(self.rune_catalog, &self.runes, sockets, types);
            let diagnostic = ItemDiagnostic::SoulCoreOrder {
                types: types.soul_core_types().map(Box::from).collect(),
            };
            if shows && !self.diagnostics.contains(&diagnostic) {
                self.diagnostics.push(diagnostic);
            }
        }
        let lines = runes::rune_lines(self.rune_catalog, &self.runes, sockets, types)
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
            copies: 1,
            mods,
            extra,
            value_scalar: 1.0,
            order: Some(line.order),
            augment: Some(line.kind),
            rune_effect: None,
        })
    }
}

/// Whether `line` is one of PoB's `runeModLines`.
pub(super) fn is_rune(line: &ModLine) -> bool {
    line.flags.contains(&LineFlag::Rune)
}
