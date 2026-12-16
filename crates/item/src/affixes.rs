//! The affixes a base can roll, PoB's `self.affixes`: what an advanced copy's affix header names
//! and what a crafted affix's mod id resolves to.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:SetBase, ItemClass:GetModSpawnWeight,
//! ItemClass:ParseRaw § advanced copy/paste format, § crafted affix limits @ 868135ae

use std::collections::BTreeMap;

use tc_data::{AffixType, ItemBase, ItemMod};

use crate::model::AffixRange;
use crate::modline;

/// The item mods of each of PoB's `data.itemMods` sets, by id and by affix name.
#[derive(Clone, Debug, Default)]
pub struct AffixCatalog<'a> {
    sets: BTreeMap<&'a str, AffixSet<'a>>,
}

/// One set's mods, ascending by id.
#[derive(Clone, Debug, Default)]
struct AffixSet<'a> {
    by_id: BTreeMap<&'a str, &'a ItemMod>,
    by_affix: BTreeMap<&'a str, Vec<&'a ItemMod>>,
}

/// An item mod an affix header may name, and the list it joins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Candidate<'a> {
    pub item_mod: &'a ItemMod,
    pub kind: AffixType,
}

/// What the first line after an affix header resolves to.
#[derive(Debug, PartialEq)]
pub(crate) struct Resolved<'a> {
    /// The line, its rolls replaced by their values.
    pub text: String,
    /// The affix the line rolls.
    pub candidate: Candidate<'a>,
    /// Where the line's rolls sit.
    pub range: AffixRange,
    /// The stat order of the affix's first line.
    pub order: Option<f64>,
}

impl<'a> AffixCatalog<'a> {
    /// Indexes `mods` by set.
    #[must_use]
    pub fn new(mods: &'a [ItemMod]) -> Self {
        let mut sets: BTreeMap<&'a str, AffixSet<'a>> = BTreeMap::new();
        for item_mod in mods {
            let set = sets.entry(&item_mod.set).or_default();
            set.by_id.insert(&item_mod.id, item_mod);
        }
        for set in sets.values_mut() {
            for item_mod in set.by_id.values() {
                set.by_affix
                    .entry(&item_mod.affix)
                    .or_default()
                    .push(item_mod);
            }
        }
        Self { sets }
    }

    /// The set a base rolls from: its type and sub-type's, else its type's, else `Item`.
    fn of(&self, base: &ItemBase) -> Option<&AffixSet<'a>> {
        let typed = base
            .sub_type
            .as_deref()
            .and_then(|sub| self.sets.get(format!("{}{sub}", base.kind).as_str()));
        typed
            .or_else(|| self.sets.get(&*base.kind))
            .or_else(|| self.sets.get("Item"))
    }

    /// The prefixes and suffixes of `base` named `affix`, for the item named `item_name`: those
    /// that spawn on the base, else those that do not (conqueror mods, say). Mods for hand wraps
    /// are skipped but on Fists of Stone.
    pub(crate) fn candidates(
        &self,
        base: &ItemBase,
        item_name: &str,
        affix: &str,
    ) -> Vec<Candidate<'a>> {
        let named = self
            .of(base)
            .and_then(|set| set.by_affix.get(affix))
            .map_or(&[][..], Vec::as_slice);
        let (mut spawning, mut backup) = (Vec::new(), Vec::new());
        for &item_mod in named {
            if item_mod.id.starts_with("HandWraps") && !item_name.contains("Fists of Stone") {
                continue;
            }
            let Some(kind) = item_mod.affix_type else {
                continue;
            };
            let list = if spawn_weight(item_mod, base) > 0.0 {
                &mut spawning
            } else {
                &mut backup
            };
            list.push(Candidate { item_mod, kind });
        }
        if spawning.is_empty() {
            backup
        } else {
            spawning
        }
    }

    /// The id a crafted affix's `id` stands for on `base`: the id itself when the base rolls
    /// it, else the first of the base's mods with `id` as its affix name, else `None`. A
    /// catalog without the base's set leaves every id as it is.
    pub(crate) fn resolve_id<'i>(&self, base: &ItemBase, id: &'i str) -> Option<&'i str>
    where
        'a: 'i,
    {
        let Some(set) = self.of(base) else {
            return Some(id);
        };
        if set.by_id.contains_key(id) {
            return Some(id);
        }
        let by_affix = set.by_affix.get(id)?.first()?;
        Some(&by_affix.id)
    }
}

/// PoB's `GetModSpawnWeight`: the weight of the first of the mod's tags the base has, else 0.
fn spawn_weight(item_mod: &ItemMod, base: &ItemBase) -> f64 {
    item_mod
        .weights
        .iter()
        .find(|(key, _)| base.tags.get(key).copied().unwrap_or(false))
        .map_or(0.0, |&(_, weight)| weight)
}

/// Resolves the line after an affix header against the header's `candidates`: the one with a
/// line equal to it, its values or its rolls' values dropped, else the first with a line equal
/// to it with numbers as `#`, else the first. The line's rolls become their values.
pub(crate) fn resolve<'a>(line: &str, candidates: &[Candidate<'a>]) -> Option<Resolved<'a>> {
    let first = *candidates.first()?;
    let candidate = if candidates.len() > 1 {
        let ranged = modline::drop_values_before_ranges(line);
        let stripped = hash_numbers(&ranged);
        let lines = || {
            candidates
                .iter()
                .flat_map(|c| c.item_mod.lines.iter().map(move |l| (*c, &**l)))
        };
        lines()
            .find(|&(_, l)| l == line || l == ranged)
            .or_else(|| lines().find(|&(_, l)| hash_numbers(l) == stripped))
            .map_or(first, |(c, _)| c)
    } else {
        first
    };
    let rolls = modline::roll_spans(line);
    let range = if rolls.len() > 1 {
        AffixRange::PerRoll(rolls.iter().map(modline::RollSpan::position).collect())
    } else {
        let best = rolls
            .iter()
            .fold(None, |best: Option<&modline::RollSpan>, roll| match best {
                Some(best) if roll.delta() <= best.delta() => Some(best),
                _ => Some(roll),
            });
        let best = best.filter(|best| best.delta() > 0.0);
        AffixRange::All(best.map_or(0.5, |best| round3(best.offset() / best.delta())))
    };
    Some(Resolved {
        text: modline::roll_values(line),
        candidate,
        range,
        order: candidate.item_mod.stat_order.first().copied(),
    })
}

/// PoB's `round(x, 3)`.
fn round3(x: f64) -> f64 {
    ((x * 1e3) + 0.5).floor() / 1e3
}

/// `line` with every number (`%-?%d+%.?%d*`) as `#`.
fn hash_numbers(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        match modline::number_len(rest) {
            Some(len) => {
                out.push('#');
                rest = rest.get(len..).unwrap_or_default();
            }
            None => {
                out.push(c);
                rest = rest.get(c.len_utf8()..).unwrap_or_default();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_become_hashes_and_values_before_ranges_drop() {
        assert_eq!(
            hash_numbers("Adds (7-8) to 1.5 Cold"),
            "Adds (##) to # Cold"
        );
        assert_eq!(
            modline::drop_values_before_ranges("Adds 8(7-8) to 13(12-14) and 5 x(1-2)"),
            "Adds (7-8) to (12-14) and 5 x(1-2)"
        );
        assert_eq!(round3(2.0 / 7.0).to_bits(), 0.286_f64.to_bits());
    }

    #[test]
    fn a_single_roll_sits_at_three_places_and_an_empty_range_at_the_middle() {
        let item_mod: ItemMod =
            serde_json::from_str(r##"{"id":"A","mod":{"#1":"x","statOrder":[4]},"set":"Item"}"##)
                .unwrap();
        let candidates = [Candidate {
            item_mod: &item_mod,
            kind: AffixType::Prefix,
        }];
        let got = resolve("+32(30-37)% to x", &candidates).unwrap();
        assert_eq!(
            (got.text.as_str(), &got.range, got.order),
            ("+32% to x", &AffixRange::All(0.286), Some(4.0))
        );
        let flat = resolve("+5(5-5) to x", &candidates).unwrap();
        assert_eq!(flat.range, AffixRange::All(0.5));
        assert!(resolve("x", &[]).is_none());
    }
}
