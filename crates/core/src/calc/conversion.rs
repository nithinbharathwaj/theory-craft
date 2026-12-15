//! A skill's damage conversion table, built in PoB's step order, and the converted base damage
//! it gives each type (design note 0010 §1, §5).
//!
//! PoB converts skill conversions first, then applies global conversions to the unconverted part
//! and to each skill-converted destination, adds the results "simultaneously", and stores each
//! destination as a whole percent. The steps, their order and the rounding are part of the
//! result, so the matrix is one block.

// Behaviour reference: Modules/CalcOffence.lua processDamageConversion (lines 74-107),
// calcConvertedDamage (lines 145-160), calcs.offence § conversion table (lines 2583-2664),
// § base hit damage (lines 4330-4340) @ 868135ae

use super::damage::{DamageType, DamageTypeMap};
use super::pob_math::{helpers, lua};

/// The ModDb sums of one skill's conversions, before PoB clamps or scales them.
///
/// `skill[from][to]` is the `BASE` sum of `SkillDamageConvertTo<to>` and
/// `Skill<from>DamageConvertTo<to>`; `global[from][to]` is that of `DamageConvertTo<to>`,
/// `<from>DamageConvertTo<to>`, `ElementalDamageConvertTo<to>` when `from` is elemental and
/// `NonChaosDamageConvertTo<to>` when it is not chaos. Each is a percentage.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConversionSums {
    /// The skill conversion sums, by source then destination.
    pub skill: DamageTypeMap<DamageTypeMap<f64>>,
    /// The global conversion sums, by source then destination.
    pub global: DamageTypeMap<DamageTypeMap<f64>>,
}

/// A skill's conversion table: per source type, the share converted to each type and the
/// multiplier of what stays.
///
/// ```
/// use tc_core::calc::conversion::{ConversionMatrix, ConversionSums};
/// use tc_core::calc::damage::{DamageType, DamageTypeMap};
///
/// let mut sums = ConversionSums::default();
/// sums.global[DamageType::Physical][DamageType::Cold] = 25.0;
/// let matrix = ConversionMatrix::new(&sums);
/// assert_eq!(matrix.share(DamageType::Physical, DamageType::Cold), 0.25);
///
/// let mut bases = DamageTypeMap::default();
/// bases[DamageType::Physical] = 2.0;
/// assert_eq!(matrix.summed(&bases, DamageType::Physical), 1.5);
/// assert_eq!(matrix.summed(&bases, DamageType::Cold), 0.5);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConversionMatrix {
    rows: DamageTypeMap<Row>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Row {
    shares: DamageTypeMap<f64>,
    mult: f64,
    order_dependent: bool,
}

/// A global conversion PoB applies to one source's row in the "simultaneous" step: of the
/// unconverted part when `base` is `None`, else of a skill-converted destination, whose share
/// becomes `base`.
#[derive(Clone, Copy, Debug)]
struct Entry {
    base: Option<f64>,
    adds: DamageTypeMap<f64>,
}

impl ConversionMatrix {
    /// The table PoB builds from `sums`.
    ///
    /// PoB applies a source's global conversions in `pairs` order, which changes between
    /// processes; the matrix applies them in every order and, when the rounded shares differ,
    /// keeps PoB's list order and reports the source in
    /// [`order_dependent`](Self::order_dependent).
    #[must_use]
    pub fn new(sums: &ConversionSums) -> Self {
        Self {
            rows: DamageTypeMap::from_fn(|source| row(source, sums)),
        }
    }

    /// The multiplier of `from`'s damage that stays `from`.
    #[must_use]
    pub fn mult(&self, from: DamageType) -> f64 {
        self.rows[from].mult
    }

    /// The share of `from`'s damage converted to `to`, a whole percent over 100.
    #[must_use]
    pub fn share(&self, from: DamageType, to: DamageType) -> f64 {
        self.rows[from].shares[to]
    }

    /// The sources whose shares depend on the order PoB applies their global conversions in.
    pub fn order_dependent(&self) -> impl Iterator<Item = DamageType> + '_ {
        self.rows
            .iter()
            .filter(|(_, row)| row.order_dependent)
            .map(|(source, _)| source)
    }

    /// The base damage converted into `to` from every type, `bases` being each type's base
    /// before conversion: PoB's `calcConvertedDamage`.
    #[must_use]
    pub fn converted(&self, bases: &DamageTypeMap<f64>, to: DamageType) -> f64 {
        self.rows.iter().fold(0.0, |converted, (from, row)| {
            let share = row.shares[to];
            if share > 0.0 {
                converted + bases[from] * share
            } else {
                converted
            }
        })
    }

    /// `to`'s base damage after conversion: what stays of its own base plus what converts into
    /// it (PoB's `<type>SummedMinBase` and `<type>SummedMaxBase`).
    ///
    /// PoB also adds the damage gained from other types, from a gain table it never fills
    /// (`CalcOffence.lua:2585`), so that term is always 0 and left out.
    #[must_use]
    pub fn summed(&self, bases: &DamageTypeMap<f64>, to: DamageType) -> f64 {
        bases[to] * self.mult(to) + self.converted(bases, to)
    }
}

impl Default for ConversionMatrix {
    /// The table of a skill with no conversion.
    fn default() -> Self {
        Self::new(&ConversionSums::default())
    }
}

/// `processDamageConversion`: each sum clamped at 0 as a share, scaled down to 100% in total,
/// and the total percentage.
fn scaled(sums: &DamageTypeMap<f64>) -> (DamageTypeMap<f64>, f64) {
    let mut total = 0.0;
    let shares = sums.map(|_, &sum| {
        let percent = lua::max(sum, 0.0);
        total += percent;
        percent / 100.0
    });
    if total > 100.0 {
        let factor = 100.0 / total;
        (shares.map(|_, &share| share * factor), 100.0)
    } else {
        (shares, total)
    }
}

/// The multiplier of what stays after `percent` converts.
fn kept(percent: f64) -> f64 {
    1.0 - lua::min(percent / 100.0, 1.0)
}

fn row(source: DamageType, sums: &ConversionSums) -> Row {
    let (skill, skill_total) = scaled(&sums.skill[source]);
    let unconverted = kept(skill_total);
    let mut entries: DamageTypeMap<Option<Entry>> = DamageTypeMap::default();
    if unconverted > 0.0 {
        let (global, total) = scaled(&sums.global[source]);
        if total > 0.0 {
            entries[source] = Some(Entry {
                base: None,
                adds: global.map(|_, &share| unconverted * share),
            });
        }
    }
    for (to, &amount) in skill.iter() {
        if amount > 0.0 {
            let (global, total) = scaled(&sums.global[to]);
            if total > 0.0 {
                entries[to] = Some(Entry {
                    base: (to != source).then(|| amount * kept(total)),
                    adds: global.map(|_, &share| amount * share),
                });
            }
        }
    }
    let mut order: Vec<DamageType> = entries
        .iter()
        .filter_map(|(kind, entry)| entry.map(|_| kind))
        .collect();
    let (shares, total) = rounded(skill, &entries, &order);
    let mut order_dependent = false;
    each_order(&mut order, 0, &mut |order| {
        let (other, _) = rounded(skill, &entries, order);
        order_dependent = other
            .iter()
            .any(|(kind, share)| share.to_bits() != shares[kind].to_bits());
        order_dependent
    });
    Row {
        shares,
        mult: kept(total),
        order_dependent,
    }
}

/// The skill shares with `entries` applied in `order`, each rounded to a whole percent, and the
/// total of the whole percents.
fn rounded(
    skill: DamageTypeMap<f64>,
    entries: &DamageTypeMap<Option<Entry>>,
    order: &[DamageType],
) -> (DamageTypeMap<f64>, f64) {
    let mut shares = skill;
    for &kind in order {
        let Some(Entry { base, adds }) = entries[kind] else {
            continue;
        };
        if let Some(base) = base {
            shares[kind] = base;
        }
        shares = shares.map(|to, &share| share + adds[to]);
    }
    let mut total = 0.0;
    let shares = shares.map(|_, &share| {
        let percent = helpers::round(share * 100.0);
        total += percent;
        percent / 100.0
    });
    (shares, total)
}

/// Calls `visit` with each order of `items` whose first `fixed` items stay put, until it
/// returns true; returns whether it did.
fn each_order(
    items: &mut [DamageType],
    fixed: usize,
    visit: &mut dyn FnMut(&[DamageType]) -> bool,
) -> bool {
    if fixed >= items.len() {
        return visit(items);
    }
    for next in fixed..items.len() {
        items.swap(fixed, next);
        let found = each_order(items, fixed + 1, visit);
        items.swap(fixed, next);
        if found {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use DamageType::{Chaos, Cold, Fire, Lightning, Physical};

    fn bases(physical: f64, fire: f64) -> DamageTypeMap<f64> {
        let mut bases = DamageTypeMap::default();
        bases[Physical] = physical;
        bases[Fire] = fire;
        bases
    }

    fn bits(value: f64) -> u64 {
        value.to_bits()
    }

    #[test]
    fn no_conversion_keeps_every_type_whole() {
        let matrix = ConversionMatrix::default();
        for from in DamageType::ALL {
            assert_eq!(bits(matrix.mult(from)), bits(1.0));
            for to in DamageType::ALL {
                assert_eq!(bits(matrix.share(from, to)), bits(0.0));
            }
        }
        assert_eq!(bits(matrix.summed(&bases(7.0, 3.0), Physical)), bits(7.0));
        assert_eq!(matrix.order_dependent().count(), 0);
    }

    #[test]
    fn global_conversions_over_100_scale_down_and_round_to_whole_percents() {
        // TestOffence "rounds each scaled damage conversion to a whole percent", and the
        // intermediate totals of port-offence-conversion-rounding-sorceress-l50's golden.
        let mut sums = ConversionSums::default();
        for to in [Lightning, Cold, Fire] {
            sums.global[Physical][to] = 40.0;
        }
        let matrix = ConversionMatrix::new(&sums);
        for to in [Lightning, Cold, Fire] {
            assert_eq!(bits(matrix.share(Physical, to)), bits(0.33));
        }
        assert_eq!(bits(matrix.mult(Physical)), bits(1.0 - 0.99));
        let bases = bases(100.0, 266.0);
        assert_eq!(
            bits(matrix.summed(&bases, Physical)),
            bits(1.000_000_000_000_000_9)
        );
        assert_eq!(bits(matrix.summed(&bases, Cold)), bits(33.0));
        assert_eq!(bits(matrix.summed(&bases, Lightning)), bits(33.0));
        assert_eq!(bits(matrix.summed(&bases, Fire)), bits(299.0));
    }

    #[test]
    fn converted_base_stays_fractional_until_the_destination() {
        // TestOffence "keeps converted damage fractional until destination calculation", and
        // port-offence-conversion-fractional-sorceress-l50's golden.
        let mut sums = ConversionSums::default();
        sums.global[Physical][Cold] = 25.0;
        let matrix = ConversionMatrix::new(&sums);
        let bases = bases(2.0, 266.0);
        assert_eq!(bits(matrix.summed(&bases, Physical)), bits(1.5));
        assert_eq!(bits(matrix.summed(&bases, Cold)), bits(0.5));
        assert_eq!(bits(matrix.summed(&bases, Fire)), bits(266.0));
    }

    #[test]
    fn skill_conversions_over_100_scale_down_and_leave_nothing() {
        let mut sums = ConversionSums::default();
        sums.skill[Physical][Fire] = 90.0;
        sums.skill[Physical][Chaos] = 90.0;
        sums.global[Physical][Cold] = 50.0;
        let matrix = ConversionMatrix::new(&sums);
        assert_eq!(bits(matrix.share(Physical, Fire)), bits(0.5));
        assert_eq!(bits(matrix.share(Physical, Chaos)), bits(0.5));
        assert_eq!(
            bits(matrix.share(Physical, Cold)),
            bits(0.0),
            "nothing is left to convert"
        );
        assert_eq!(bits(matrix.mult(Physical)), bits(0.0));
    }

    #[test]
    fn global_conversion_applies_to_skill_converted_damage() {
        let mut sums = ConversionSums::default();
        sums.skill[Physical][Fire] = 50.0;
        sums.global[Fire][Cold] = 50.0;
        let matrix = ConversionMatrix::new(&sums);
        assert_eq!(bits(matrix.share(Physical, Fire)), bits(0.25));
        assert_eq!(bits(matrix.share(Physical, Cold)), bits(0.25));
        assert_eq!(bits(matrix.mult(Physical)), bits(0.5));
        assert_eq!(
            bits(matrix.share(Fire, Cold)),
            bits(0.5),
            "Fire's own row converts too"
        );
        assert_eq!(matrix.order_dependent().count(), 0);
    }

    #[test]
    fn negative_sums_count_as_no_conversion() {
        let mut sums = ConversionSums::default();
        sums.skill[Physical][Fire] = -20.0;
        sums.global[Physical][Fire] = 30.0;
        sums.global[Physical][Cold] = -30.0;
        let matrix = ConversionMatrix::new(&sums);
        assert_eq!(bits(matrix.share(Physical, Fire)), bits(0.3));
        assert_eq!(bits(matrix.share(Physical, Cold)), bits(0.0));
        assert_eq!(bits(matrix.mult(Physical)), bits(1.0 - 0.3));
    }

    #[test]
    fn a_global_conversion_into_a_converted_destination_depends_on_order() {
        // The unconverted Physical adds 25% to Fire; Fire's own entry sets Fire to 25%. In list
        // order the addition comes first and is overwritten; the other order keeps it (50%).
        let mut sums = ConversionSums::default();
        sums.skill[Physical][Fire] = 50.0;
        sums.global[Physical][Fire] = 50.0;
        sums.global[Fire][Cold] = 50.0;
        let matrix = ConversionMatrix::new(&sums);
        assert_eq!(matrix.order_dependent().collect::<Vec<_>>(), [Physical]);
        assert_eq!(bits(matrix.share(Physical, Fire)), bits(0.25));
        assert_eq!(bits(matrix.share(Physical, Cold)), bits(0.25));
        assert_eq!(bits(matrix.mult(Physical)), bits(0.5));
    }

    #[test]
    fn each_order_visits_every_permutation_once() {
        let mut items = [Physical, Cold, Fire];
        let mut seen = Vec::new();
        let found = each_order(&mut items, 0, &mut |order| {
            seen.push(order.to_vec());
            false
        });
        assert!(!found);
        assert_eq!(seen.len(), 6);
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 6);
        assert_eq!(items, [Physical, Cold, Fire], "the items are restored");
    }
}
