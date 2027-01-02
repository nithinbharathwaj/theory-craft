//! Settling the item once every line is read.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:ParseRaw, ResolveBaseCandidate (lines
//! 1922-1976), NormaliseQuality @ 868135ae; ItemClass:BuildModList (lines 3075-3080)
//! @ 60e8e7c4

use std::collections::BTreeSet;

use tc_core::RequestBudget;
use tc_data::ItemBase;

use super::grammar::without_braces;
use super::{Input, Reader, ReportedWeapon, parse_on};
use crate::ItemError;
use crate::catalog::without_parenthesis;
use crate::display::hide_implicit_display;
use crate::local::{WeaponData, augment_effects, local_data};
use crate::model::{Affix, Item, ItemDiagnostic, LineFlag, ModLine, Rarity, Section};
use crate::order::sort_explicit;

impl<'c> Reader<'_, 'c> {
    /// Marks which of `lines` the selections include, and how many times each adds its mods.
    fn select(&self, lines: &mut [ModLine]) {
        for line in lines {
            line.active = self.includes(&line.selection);
            line.copies = self.copies(&line.selection, line.active);
        }
    }

    /// Settles the variant selections: a legacy item without a selection takes its last
    /// variant, and a selection of a list the item lacks is dropped.
    fn settle_variants(&mut self) {
        let legacy = !self.uses_versions_or_groups();
        let len = u32::try_from(self.variants.names.len()).unwrap_or(u32::MAX);
        let last = |selected: Option<u32>| Some(selected.unwrap_or(len).min(len));
        if legacy && len > 0 {
            self.variants.selected = last(self.variants.selected);
        }
        for (alt, on) in self
            .variants
            .alternates
            .iter_mut()
            .zip(self.alternates_enabled)
        {
            *alt = match (on, legacy && len > 0) {
                (false, _) => None,
                (true, true) => last(*alt),
                (true, false) => *alt,
            };
        }
        if len == 0 {
            self.variants.selected = None;
        }
        if self.variants.versions.is_empty() {
            self.variants.selected_version = None;
        }
        if self.variants.bases.is_empty() {
            self.variants.selected_base = None;
        }
        if self.groups.is_empty() {
            self.variants.groups.clear();
        }
    }

    /// Settles the selections, base, name, sockets, affixes and quality once every line is
    /// read, and parses the selected lines at their ranges.
    pub(super) fn finish(
        mut self,
        input: &Input<'_, '_>,
        budget: &mut RequestBudget,
    ) -> Result<Item, ItemError> {
        self.settle_variants();
        let crafted = self.state.crafted;
        if self.candidates.is_some() {
            let best = self.resolve_base();
            if best.len() > 1
                && best.first().is_some_and(|base| base.weapon.is_some())
                && self.reported_weapon != ReportedWeapon::default()
            {
                return self.break_weapon_tie(&best, input, budget);
            }
            self.base = best.first().copied().or(self.base);
        }
        let (Some(base), Some(base_name)) = (self.base, self.base_name.take()) else {
            return Err(ItemError::NoBase);
        };
        let name = match &self.title {
            Some(title) => format!("{title}, {}", without_parenthesis(&base_name)),
            None => std::mem::take(&mut self.name),
        };
        self.settle_runes(base, budget)?;
        let runes: Vec<String> = self
            .lines_read
            .iter()
            .filter(|line| {
                line.flags.contains(&LineFlag::Rune)
                    && !line.flags.contains(&LineFlag::Disabled)
                    && !line.flags.contains(&LineFlag::Bonded)
                    && self.includes(&line.selection)
            })
            .map(|line| line.text.to_string())
            .collect();
        for rune in &runes {
            self.change_affix_limit(rune);
        }
        self.limit_affixes(base);
        let quality = self.quality.or(base.quality.map(|_| 0.0));
        let mut lines = std::mem::take(&mut self.lines_read);
        self.select(&mut lines);
        hide_implicit_display(&mut lines, input.data.displays, &base.kind);
        lines.sort_by_key(|line| line.section);
        if self.advanced_copy {
            let unique = matches!(self.rarity, Rarity::Unique | Rarity::Relic)
                && !self.uses_versions_or_groups();
            sort_explicit(&mut lines, self.orders, unique);
        }
        self.apply_magnitudes(&mut lines, crafted, budget)?;
        self.parse_at_ranges(&mut lines, budget)?;
        set_rune_effects(&mut lines);
        let precision = self.rolls.precision.scaling();
        let (weapon, armour) = local_data(base, &name, quality.unwrap_or(0.0), &lines, precision)?;
        Ok(Item {
            rarity: self.rarity,
            name: name.into(),
            title: self.title.map(Into::into),
            base: base.id.clone(),
            base_name: base_name.into(),
            name_prefix: self.name_prefix.into(),
            name_suffix: self.name_suffix.into(),
            quality,
            item_level: self.item_level,
            state: self.state,
            sockets: self.sockets,
            jewel_sockets: self.jewel_sockets,
            runes: self.runes,
            variants: self.variants,
            prefixes: self.prefixes,
            suffixes: self.suffixes,
            league: self.league.map(Into::into),
            limit: self.limit,
            jewel_radius_label: self.radius_label.map(Into::into),
            class_restriction: self.class_restriction.map(Into::into),
            catalyst: self.catalyst,
            catalyst_quality: self.catalyst_quality,
            lines,
            unanswered: self.unanswered,
            weapon,
            armour,
            diagnostics: self.diagnostics,
        })
    }

    /// The base among same-named candidates that the saved id names, else those that best fit
    /// the implicits and requirements, in candidate order.
    fn resolve_base(&self) -> Vec<&'c ItemBase> {
        let Some(candidates) = self.candidates else {
            return Vec::new();
        };
        let saved = self.saved_base_id.as_deref().or_else(|| {
            let selected = self.variants.selected_base?;
            self.base_type_ids.get(&selected).map(String::as_str)
        });
        if let Some(found) = candidates.iter().find(|base| Some(&*base.id) == saved) {
            return vec![found];
        }
        let implicits: BTreeSet<String> = self
            .lines_read
            .iter()
            .filter(|line| line.section == Section::Implicit && self.includes(&line.selection))
            .map(|line| implicit_key(&line.text))
            .collect();
        let level = self.level_requirement.or(self.imported_level);
        let mut best: Option<i64> = None;
        let mut tied = Vec::new();
        for &base in candidates {
            let score = self.base_score(base, &implicits, level);
            if best.is_none_or(|top| score > top) {
                best = Some(score);
                tied.clear();
            }
            if best == Some(score) {
                tied.push(base);
            }
        }
        tied
    }

    /// The item as read on whichever of the tied weapon bases `tied` gives the weapon stats
    /// nearest those the text reports: each a copy of the item read on that base, the first of
    /// the best taken.
    fn break_weapon_tie(
        &self,
        tied: &[&ItemBase],
        input: &Input<'_, '_>,
        budget: &mut RequestBudget,
    ) -> Result<Item, ItemError> {
        let mut best: Option<(i64, Item)> = None;
        for base in tied {
            let copy = parse_on(input, Some(&base.id), budget)?;
            let score = self.reported_weapon.score(copy.weapon.as_ref());
            if best.as_ref().is_none_or(|(top, _)| score > *top) {
                best = Some((score, copy));
            }
        }
        best.map(|(_, item)| item).ok_or(ItemError::NoBase)
    }

    #[expect(
        clippy::float_cmp,
        reason = "requirements are whole numbers, compared exactly as PoB's `==` does"
    )]
    fn base_score(&self, base: &ItemBase, implicits: &BTreeSet<String>, level: Option<f64>) -> i64 {
        let point = |hit: bool| if hit { 1 } else { -1 };
        let mut score: i64 = base
            .implicit_lines
            .iter()
            .map(|line| point(implicits.contains(&implicit_key(line))))
            .sum();
        if let Some(level) = level {
            let own = f64::from(base.req.level.unwrap_or(1));
            if own == level {
                score += 1;
            } else if own > level {
                score -= 1;
            }
        }
        for (attribute, &value) in &self.attribute_requirements {
            let own = match attribute.as_str() {
                "str" => base.req.str,
                "dex" => base.req.dex,
                "int" => base.req.int,
                _ => None,
            };
            score += point(f64::from(own.unwrap_or(0)) == value);
        }
        score
    }

    /// Trims and pads a crafted item's affix lists to what its rarity allows; only magic and
    /// rare items stay crafted.
    fn limit_affixes(&mut self, base: &ItemBase) {
        if !self.state.crafted {
            return;
        }
        let (total, ceiling, each) = match self.rarity {
            Rarity::Magic => (2, 2, 1),
            Rarity::Rare => {
                let abyss = base.sub_type.as_deref() == Some("Abyss");
                let total = if &*base.kind == "Jewel" && !(abyss && self.state.corrupted) {
                    4
                } else {
                    6
                };
                (total, total, total / 2)
            }
            Rarity::Normal | Rarity::Unique | Rarity::Relic => {
                self.state.crafted = false;
                return;
            }
        };
        // A change to either list sets both, each from its own change, clamped to the rarity's
        // ceiling.
        let changed = self.prefix_limit.is_some() || self.suffix_limit.is_some();
        let limit = |change: Option<i64>| {
            let limit = change.unwrap_or(0).saturating_add(each).clamp(0, ceiling);
            usize::try_from(limit).unwrap_or_default()
        };
        let limits = if changed {
            [limit(self.prefix_limit), limit(self.suffix_limit)]
        } else {
            [total / 2; 2].map(|n| usize::try_from(n).unwrap_or_default())
        };
        let affixes = self.affixes;
        for (list, limit) in [&mut self.prefixes, &mut self.suffixes]
            .into_iter()
            .zip(limits)
        {
            list.truncate(limit);
            list.resize_with(limit, || Affix {
                mod_id: "None".into(),
                range: None,
                flags: BTreeSet::new(),
            });
            for affix in list.iter_mut().filter(|affix| &*affix.mod_id != "None") {
                let tied = affixes.tied_names(base, &affix.mod_id);
                if !tied.is_empty() {
                    self.diagnostics.push(ItemDiagnostic::AffixTie {
                        affix: affix.mod_id.clone(),
                        ids: tied.into_iter().map(Box::from).collect(),
                    });
                }
                let id = affixes.resolve_id(base, &affix.mod_id).unwrap_or("None");
                if id != &*affix.mod_id {
                    affix.mod_id = id.into();
                }
            }
        }
    }
}

impl ReportedWeapon {
    /// One point for each reported stat `weapon` has within 0.01, one off for each other; a
    /// stat the weapon lacks is 0.
    fn score(self, weapon: Option<&WeaponData>) -> i64 {
        let physical = weapon.and_then(|w| w.damage.first());
        let stats = [
            (self.attack_rate, weapon.and_then(|w| w.attack_rate)),
            (self.crit_chance, weapon.and_then(|w| w.crit_chance)),
            (
                self.physical.map(|(min, _)| min),
                physical.and_then(|d| d.min),
            ),
            (
                self.physical.map(|(_, max)| max),
                physical.and_then(|d| d.max),
            ),
        ];
        stats
            .into_iter()
            .filter_map(|(reported, got)| reported.map(|value| (value, got.unwrap_or(0.0))))
            .map(|(value, got)| if (got - value).abs() < 0.01 { 1 } else { -1 })
            .sum()
    }
}

/// Sets each rune line's effect modifier from the effects the item's mods give augments
/// (`ApplySocketedRuneDisplayScalars`).
fn set_rune_effects(lines: &mut [ModLine]) {
    let effects = augment_effects(lines);
    for line in lines
        .iter_mut()
        .filter(|line| line.flags.contains(&LineFlag::Rune))
    {
        let effect = effects.of(line.augment.as_deref());
        line.rune_effect = (effect != 0.0).then_some(effect);
    }
}

/// A mod line's text as same-named bases are told apart by their implicits: braces removed,
/// numbers and `(#-#)` ranges as `#`, lowercased, newlines as spaces.
fn implicit_key(line: &str) -> String {
    let text = without_braces(line);
    let mut numbered = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if !c.is_ascii_digit() {
            numbered.push(c);
            continue;
        }
        let rest = text.get(at..).unwrap_or_default();
        let int = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let after = rest.get(int..).unwrap_or_default();
        let frac = after.strip_prefix('.').map_or(0, |f| {
            1 + f.find(|c: char| !c.is_ascii_digit()).unwrap_or(f.len())
        });
        numbered.push('#');
        while chars.next_if(|&(next, _)| next < at + int + frac).is_some() {}
    }
    numbered
        .replace("(-#-#)", "#")
        .replace("(#-#)", "#")
        .to_ascii_lowercase()
        .replace('\n', " ")
}
