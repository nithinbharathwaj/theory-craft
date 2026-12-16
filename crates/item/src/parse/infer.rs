//! Inferring the runes behind an item's rune lines: the augment kind of each line and, for an
//! item that names no runes, its runes.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:ParseRaw § rune inference (lines 1569-1684)
//! @ 868135ae

use std::collections::BTreeMap;

use tc_core::RequestBudget;
use tc_core::model::{ModKind, ModValue};

use super::rebuild::is_rune;
use super::{Mode, Reader};
use crate::ItemError;
use crate::model::{ItemDiagnostic, LineFlag, Section};
use crate::runes::AugmentTypes;
use crate::runes::infer::{self, Candidate, Effects, Groups};

impl Reader<'_, '_> {
    /// Finds the runes each rune line's values come from, sets the line's augment kind and,
    /// when the item names no runes (`unnamed`), takes the runes found as its runes. Lines of
    /// pasted game text are matched against runes at the effect the item gives them.
    pub(super) fn infer_runes(
        &mut self,
        types: &AugmentTypes,
        unnamed: bool,
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
        let rune_lines: Vec<usize> = (0..self.lines_read.len())
            .filter(|&at| self.lines_read.get(at).is_some_and(is_rune))
            .collect();
        if rune_lines.is_empty() {
            return Ok(());
        }
        let effects = if self.mode == Mode::Game && unnamed {
            self.augment_effects(budget)?
        } else {
            Effects::default()
        };
        let groups = Groups::new(self.rune_catalog, types, effects, &self.rolls, budget)?;
        let sockets = usize::try_from(self.sockets).unwrap_or(usize::MAX);
        let mut remaining = sockets;
        let mut inferred: BTreeMap<&str, usize> = BTreeMap::new();
        let mut found_runes: Vec<Box<str>> = Vec::new();
        for &at in &rune_lines {
            let Some(line) = self.lines_read.get(at) else {
                continue;
            };
            let (stripped, target) = infer::parts(&line.text);
            let Some(group) = groups.get(&stripped).filter(|_| !is_bonded(line)) else {
                continue;
            };
            let Some(found) = infer::find(group, &target, sockets, None, budget)? else {
                continue;
            };
            let added: usize = group
                .iter()
                .zip(&found.counts)
                .map(|(rune, &count)| count.saturating_sub(count_of(&inferred, rune.name)))
                .sum();
            if added > remaining {
                continue;
            }
            remaining -= added;
            let text = line.text.clone();
            let mut augment = None;
            for (index, (rune, &count)) in group.iter().zip(&found.counts).enumerate() {
                if count == 0 {
                    continue;
                }
                augment = Some(rune.kind);
                let tied = infer::tied(group, index);
                if unnamed || !one_kind(tied) {
                    self.report_tie(&text, tied);
                }
                let before = count_of(&inferred, rune.name);
                if unnamed {
                    found_runes.extend((before..count).map(|_| Box::from(rune.name)));
                }
                inferred.insert(rune.name, before.max(count));
            }
            self.set_augment(at, augment);
        }
        // The bonded pass's kinds are seen only when no rebuild follows to replace its lines.
        let seen = !(unnamed && !found_runes.is_empty());
        self.infer_bonded(&rune_lines, &groups, &inferred, seen, budget)?;
        if unnamed {
            self.runes = found_runes;
        }
        Ok(())
    }

    /// Sets the augment kind of each bonded rune line from the runes found for the other lines,
    /// reporting a tie when the kind PoB takes is `seen` and runes of equal values it may take
    /// differ in kind.
    fn infer_bonded(
        &mut self,
        rune_lines: &[usize],
        groups: &Groups<'_>,
        inferred: &BTreeMap<&str, usize>,
        seen: bool,
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
        let sockets = usize::try_from(self.sockets).unwrap_or(usize::MAX);
        for &at in rune_lines {
            let Some(line) = self.lines_read.get(at).filter(|line| is_bonded(line)) else {
                continue;
            };
            let (stripped, target) = infer::parts(&line.text);
            let Some(group) = groups.get(&stripped) else {
                continue;
            };
            let Some(found) = infer::find(group, &target, sockets, Some(inferred), budget)? else {
                continue;
            };
            let text = line.text.clone();
            if seen {
                for tied in infer::capped_ties(group, inferred) {
                    if !one_kind(&tied) {
                        self.report_tie(&text, &tied);
                    }
                }
            }
            let last = group
                .iter()
                .zip(&found.counts)
                .rev()
                .find(|&(_, &count)| count > 0);
            if let Some((rune, _)) = last {
                self.set_augment(at, Some(rune.kind));
            }
        }
        Ok(())
    }

    /// The effect of augments the item's enchant, implicit and explicit lines raise, each line
    /// read at its range when it raises one, as PoB reads pasted game text.
    fn augment_effects(&mut self, budget: &mut RequestBudget) -> Result<Effects, ItemError> {
        let mut effects = Effects::default();
        for section in [Section::Enchant, Section::Implicit, Section::Explicit] {
            for at in 0..self.lines_read.len() {
                let Some(line) = self.lines_read.get(at).filter(|l| l.section == section) else {
                    continue;
                };
                let raises = |mods: &[tc_core::model::Modifier]| {
                    mods.iter()
                        .any(|m| effect_slot(&mut Effects::default(), m).is_some())
                };
                let mut mods = line.mods.clone();
                if raises(&mods) {
                    let line = line.clone();
                    if let Some(ranged) = self.ranged_mods(&line, budget)? {
                        mods = ranged;
                    }
                }
                for modifier in &mods {
                    if let (Some(slot), ModValue::Number(value)) =
                        (effect_slot(&mut effects, modifier), &modifier.value)
                    {
                        *slot += value / 100.0;
                    }
                }
            }
        }
        Ok(effects)
    }

    fn set_augment(&mut self, at: usize, kind: Option<&str>) {
        if let (Some(line), Some(kind)) = (self.lines_read.get_mut(at), kind) {
            line.augment = Some(kind.into());
        }
    }

    /// Reports the runes `tied` for `line`, once, when there are several.
    fn report_tie(&mut self, line: &str, tied: &[Candidate<'_>]) {
        if tied.len() < 2 {
            return;
        }
        let tie = ItemDiagnostic::RuneTie {
            line: line.into(),
            runes: tied.iter().map(|rune| rune.name.into()).collect(),
        };
        if !self.diagnostics.contains(&tie) {
            self.diagnostics.push(tie);
        }
    }
}

/// The share of `effects` an increased-effect mod adds to, if `modifier` is one.
fn effect_slot<'e>(
    effects: &'e mut Effects,
    modifier: &tc_core::model::Modifier,
) -> Option<&'e mut f64> {
    if modifier.kind != ModKind::Inc {
        return None;
    }
    match &*modifier.name.to_pob() {
        "SocketedAugmentItemEffect" => Some(&mut effects.augment),
        "SocketedRuneEffect" => Some(&mut effects.rune),
        "SocketedSoulCoreEffect" => Some(&mut effects.soul_core),
        _ => None,
    }
}

fn is_bonded(line: &crate::model::ModLine) -> bool {
    line.flags.contains(&LineFlag::Bonded)
}

fn count_of(counts: &BTreeMap<&str, usize>, name: &str) -> usize {
    counts.get(name).copied().unwrap_or(0)
}

/// Whether every rune of `runes` is of one augment kind.
fn one_kind(runes: &[Candidate<'_>]) -> bool {
    runes
        .windows(2)
        .all(|pair| matches!(pair, [a, b] if a.kind == b.kind))
}
