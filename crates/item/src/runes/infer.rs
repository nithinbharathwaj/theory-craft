//! Which runes a pasted item's rune lines come from: the runes and soul cores whose lines for
//! the item's augment types sum to each line's values, fewest first.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:ParseRaw § rune inference: getRuneLineParts,
//! compareRuneValueSets, runeValueSetsEqual, runeValueSetExceeds, findRuneCombination,
//! statGroupedRunes (lines 1465-1625) @ 868135ae

use std::cmp::Ordering;
use std::collections::BTreeMap;

use tc_core::RequestBudget;
use tc_core::budget::Counter;

use super::{AugmentTypes, RuneCatalog, numbers};
use crate::ItemError;
use crate::range::{Rolls, Scalars};

/// How much the item raises the effect of what is socketed in it: PoB's
/// `gameSocketedAugmentEffectModifiers`, each a fraction such as 0.5 for 50% increased.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Effects {
    /// `SocketedAugmentItemEffect`: of every augment.
    pub augment: f64,
    /// `SocketedRuneEffect`: of runes.
    pub rune: f64,
    /// `SocketedSoulCoreEffect`: of soul cores.
    pub soul_core: f64,
}

impl Effects {
    /// The effect on an augment of `kind`, such as `Rune`, or of an unknown kind.
    pub(crate) fn of(self, kind: Option<&str>) -> f64 {
        let own = match kind {
            Some("Rune") => self.rune,
            Some("SoulCore") => self.soul_core,
            _ => 0.0,
        };
        self.augment + own
    }
}

/// A rune that grants a line of one stripped text, with the values it grants.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Candidate<'a> {
    pub name: &'a str,
    /// The kind of augment, such as `Rune` or `SoulCore`.
    pub kind: &'a str,
    values: Vec<f64>,
}

/// `line` with its numbers as `#`, and the numbers, `[1]` when it has none.
pub(crate) fn parts(line: &str) -> (String, Vec<f64>) {
    let mut values: Vec<f64> = numbers(line)
        .map(|(_, text)| super::lua_number(text))
        .collect();
    if values.is_empty() {
        values.push(1.0);
    }
    (super::stripped(line), values)
}

/// The value at `at` of a value set, 0 past its end.
fn value(set: &[f64], at: usize) -> f64 {
    set.get(at).copied().unwrap_or(0.0)
}

/// Each position of the longer of `a` and `b`, as PoB's `1, math.max(#a, #b)` loops.
fn positions(a: &[f64], b: &[f64]) -> std::ops::Range<usize> {
    0..a.len().max(b.len())
}

/// `compareRuneValueSets` as an ordering: higher values at the first difference first.
fn by_values(a: &[f64], b: &[f64]) -> Ordering {
    positions(a, b)
        .map(|at| value(b, at).total_cmp(&value(a, at)))
        .find(|order| order.is_ne())
        .unwrap_or(Ordering::Equal)
}

fn sum(a: &[f64], b: &[f64]) -> Vec<f64> {
    positions(a, b)
        .map(|at| value(a, at) + value(b, at))
        .collect()
}

fn equal(a: &[f64], b: &[f64]) -> bool {
    positions(a, b).all(|at| (value(a, at) - value(b, at)).abs() <= 1e-9)
}

fn exceeds(set: &[f64], target: &[f64]) -> bool {
    positions(set, target).any(|at| value(set, at) > value(target, at) + 1e-9)
}

/// The runes granting each stripped line on an item, PoB's `statGroupedRunes`.
#[derive(Debug, Default)]
pub(crate) struct Groups<'a> {
    by_line: BTreeMap<String, Vec<Candidate<'a>>>,
}

impl<'a> Groups<'a> {
    /// Every rune's lines for `types`, scaled by `effects`: the values of a rune's lines of one
    /// stripped text summed, each text's runes sorted by values, highest first. PoB's sort leaves
    /// runes of equal values in hash order; here they are in name order.
    pub(crate) fn new(
        catalog: &RuneCatalog<'a>,
        types: &AugmentTypes,
        effects: Effects,
        rolls: &Rolls<'_>,
        budget: &mut RequestBudget,
    ) -> Result<Self, ItemError> {
        let mut by_line: BTreeMap<String, Vec<Candidate<'a>>> = BTreeMap::new();
        for (&name, rune) in &catalog.by_name {
            for (slot_type, slot) in &rune.slots {
                if !types.takes(slot_type, &slot.kind) {
                    continue;
                }
                let effect = effects.of(Some(&slot.kind));
                let scalar = (effect != 0.0).then_some(1.0 + effect);
                let bonded = slot.bonded.iter().flat_map(|lines| lines.lines.iter());
                let lines = slot.lines.lines.iter().map(|line| (line, ""));
                for (line, prefix) in lines.chain(bonded.map(|line| (line, "Bonded: "))) {
                    budget.charge_iter(Counter::Iterations, 1)?;
                    let line = match scalar {
                        Some(value) => {
                            let scalars = Scalars { value, base: None };
                            format!("{prefix}{}", rolls.apply(line, 1.0, scalars, budget)?)
                        }
                        None => format!("{prefix}{line}"),
                    };
                    let (stripped, values) = parts(&line);
                    let group = by_line.entry(stripped).or_default();
                    match group.iter_mut().find(|candidate| candidate.name == name) {
                        Some(candidate) => candidate.values = sum(&candidate.values, &values),
                        None => group.push(Candidate {
                            name,
                            kind: &slot.kind,
                            values,
                        }),
                    }
                }
            }
        }
        for group in by_line.values_mut() {
            group.sort_by(|a, b| by_values(&a.values, &b.values));
        }
        Ok(Self { by_line })
    }

    /// The runes granting `stripped`, in PoB's order.
    pub(crate) fn get(&self, stripped: &str) -> Option<&[Candidate<'a>]> {
        self.by_line.get(stripped).map(Vec::as_slice)
    }
}

/// The runes of `group` with the values of the one at `at`, itself among them: PoB orders them
/// by hash. Being sorted, the group holds them together.
pub(crate) fn tied<'g, 'a>(group: &'g [Candidate<'a>], at: usize) -> &'g [Candidate<'a>] {
    let Some(own) = group.get(at) else {
        return &[];
    };
    let same = |other: &Candidate<'_>| by_values(&other.values, &own.values).is_eq();
    let start = group.iter().position(same).unwrap_or(at);
    let len = group.iter().skip(start).take_while(|c| same(c)).count();
    group.get(start..start + len).unwrap_or_default()
}

/// The runs of runes of equal values that PoB may order either way among the runes of `group`
/// that `caps` lets a combination take, each of two runes or more.
pub(crate) fn capped_ties<'a>(
    group: &[Candidate<'a>],
    caps: &BTreeMap<&str, usize>,
) -> Vec<Vec<Candidate<'a>>> {
    let allowed: Vec<Candidate<'a>> = group
        .iter()
        .filter(|rune| caps.get(rune.name).is_some_and(|&cap| cap > 0))
        .cloned()
        .collect();
    allowed
        .chunk_by(|a, b| by_values(&a.values, &b.values).is_eq())
        .filter(|run| run.len() > 1)
        .map(<[Candidate<'a>]>::to_vec)
        .collect()
}

/// How many of each rune of a group make a line's values: `counts[i]` of the group's `i`th.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Combination {
    pub counts: Vec<usize>,
    /// The runes in all.
    pub total: usize,
}

/// PoB's `findRuneCombination`: the fewest runes of `group`, at most `max_runes` and, with
/// `caps`, at most each rune's cap, whose values sum to `target`. Of the combinations of that
/// size, the first in PoB's search order: runes taken in group order, each as often as it fits.
pub(crate) fn find(
    group: &[Candidate<'_>],
    target: &[f64],
    max_runes: usize,
    caps: Option<&BTreeMap<&str, usize>>,
    budget: &mut RequestBudget,
) -> Result<Option<Combination>, ItemError> {
    let fits = |at: usize, counts: &[usize]| {
        caps.is_none_or(|caps| {
            let name = group.get(at).map_or("", |rune| rune.name);
            value_count(counts, at) < caps.get(name).copied().unwrap_or(0)
        })
    };
    let mut counts = vec![0; group.len()];
    let mut best: Option<Combination> = None;
    // Each frame: the next rune to try, the sum so far, and the rune its parent added.
    let mut frames: Vec<(usize, Vec<f64>, Option<usize>)> = Vec::new();
    let mut entering = Some((0, Vec::new(), None));
    loop {
        if let Some((start, total, added)) = entering.take() {
            budget.charge_iter(Counter::Iterations, 1)?;
            let count = frames.len();
            let found = equal(&total, target);
            if found && best.as_ref().is_none_or(|best| count < best.total) {
                best = Some(Combination {
                    counts: counts.clone(),
                    total: count,
                });
            }
            let pruned = count >= max_runes || best.as_ref().is_some_and(|b| count >= b.total);
            if found || pruned {
                undo(&mut counts, added);
            } else {
                frames.push((start, total, added));
            }
        }
        let Some((next, total, _)) = frames.last_mut() else {
            break;
        };
        let child = (*next..group.len()).find_map(|at| {
            let rune = group.get(at)?;
            let total = sum(total, &rune.values);
            (fits(at, &counts) && !exceeds(&total, target)).then_some((at, total))
        });
        match child {
            Some((at, total)) => {
                *next = at + 1;
                if let Some(count) = counts.get_mut(at) {
                    *count += 1;
                }
                entering = Some((at, total, Some(at)));
            }
            None => {
                let added = frames.pop().and_then(|(_, _, added)| added);
                undo(&mut counts, added);
            }
        }
    }
    Ok(best)
}

fn value_count(counts: &[usize], at: usize) -> usize {
    counts.get(at).copied().unwrap_or(0)
}

/// Takes back the rune a search step added.
fn undo(counts: &mut [usize], added: Option<usize>) {
    if let Some(count) = added.and_then(|at| counts.get_mut(at)) {
        *count = count.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(values: &[(&'static str, f64)]) -> Vec<Candidate<'static>> {
        values
            .iter()
            .map(|&(name, value)| Candidate {
                name,
                kind: "Rune",
                values: vec![value],
            })
            .collect()
    }

    fn counts(
        group: &[Candidate<'_>],
        target: f64,
        max: usize,
        caps: Option<&BTreeMap<&str, usize>>,
    ) -> Option<Vec<usize>> {
        let budget = &mut RequestBudget::default();
        find(group, &[target], max, caps, budget)
            .unwrap()
            .map(|found| found.counts)
    }

    #[test]
    fn find_takes_the_fewest_runes_first_in_group_order() {
        let runes = group(&[("Greater", 20.0), ("Lesser", 10.0), ("Least", 5.0)]);
        assert_eq!(counts(&runes, 30.0, 6, None), Some(vec![1, 1, 0]));
        assert_eq!(counts(&runes, 15.0, 6, None), Some(vec![0, 1, 1]));
        assert_eq!(counts(&runes, 40.0, 6, None), Some(vec![2, 0, 0]));
        assert_eq!(counts(&runes, 30.0, 1, None), None, "over the sockets");
        assert_eq!(counts(&runes, 7.0, 6, None), None, "no sum fits");
        let runes = group(&[("A", 20.0), ("B", 15.0), ("C", 10.0), ("D", 5.0)]);
        assert_eq!(counts(&runes, 25.0, 6, None), Some(vec![1, 0, 0, 1]));
    }

    #[test]
    fn find_with_caps_takes_each_rune_at_most_its_cap() {
        let runes = group(&[("Greater", 20.0), ("Lesser", 10.0)]);
        let caps = BTreeMap::from([("Greater", 1), ("Lesser", 2)]);
        assert_eq!(counts(&runes, 40.0, 6, Some(&caps)), Some(vec![1, 2]));
        assert_eq!(counts(&runes, 60.0, 6, Some(&caps)), None);
    }

    #[test]
    fn parts_of_a_line_without_numbers_are_one() {
        assert_eq!(parts("Bonded: x"), ("Bonded: x".to_owned(), vec![1.0]));
        assert_eq!(
            parts("-1 to x per 2"),
            ("-# to x per #".to_owned(), vec![1.0, 2.0])
        );
    }

    #[test]
    fn tied_runes_are_those_of_equal_values() {
        let runes = group(&[("A", 9.0), ("B", 5.0), ("C", 5.0), ("D", 1.0)]);
        let names = |at| tied(&runes, at).iter().map(|c| c.name).collect::<Vec<_>>();
        assert_eq!(names(2), ["B", "C"]);
        assert_eq!(names(0), ["A"]);
    }

    #[test]
    fn capped_ties_are_runs_of_equal_values_among_the_runes_the_caps_allow() {
        let runes = group(&[("A", 9.0), ("B", 5.0), ("C", 5.0), ("D", 5.0), ("E", 1.0)]);
        let names = |caps: &BTreeMap<&str, usize>| {
            capped_ties(&runes, caps)
                .iter()
                .map(|run| run.iter().map(|c| c.name).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        let all = BTreeMap::from([("A", 1), ("B", 1), ("C", 1), ("D", 1), ("E", 1)]);
        assert_eq!(names(&all), [vec!["B", "C", "D"]]);
        let one_tied = BTreeMap::from([("A", 1), ("B", 1), ("C", 0), ("E", 1)]);
        assert!(names(&one_tied).is_empty());
    }

    #[test]
    fn find_replaces_a_combination_found_first_by_one_of_fewer_runes() {
        let runes = group(&[("Ten", 10.0), ("Nine", 9.0), ("One", 1.0)]);
        assert_eq!(counts(&runes, 18.0, 9, None), Some(vec![0, 2, 0]));
    }
}
