//! A skill's damage conversion table, built in PoB's step order, a pass's gain table, and the
//! base damage they give each type (design note 0010 §1, §5).
//!
//! PoB converts skill conversions first, then applies global conversions to the unconverted part
//! and to each skill-converted destination, adds the results "simultaneously", and stores each
//! destination as a whole percent. The steps, their order and the rounding are part of the
//! result, so the matrix is one block. The gain table is rebuilt in every hand pass, after the
//! pass's own mods, so it is a separate input.

// Behaviour reference: Modules/CalcOffence.lua processDamageConversion (lines 74-107),
// calcConvertedDamage (lines 145-160), calcGainedDamage (lines 162-180), calcs.offence
// § conversion table (lines 2583-2664), § gain table (lines 4272-4295), § base hit damage
// (lines 4330-4340) @ 868135ae

use super::damage::{DamageType, DamageTypeMap};
use super::pob_math::{helpers, lua};
use crate::model::ModName;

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

impl ConversionSums {
    /// The sums `sum` gives for each source and destination's mod names, in PoB's name order:
    /// every skill conversion, then every global conversion, by source then destination.
    ///
    /// # Errors
    ///
    /// The first error of `sum`.
    pub fn query<E>(mut sum: impl FnMut(&[ModName]) -> Result<f64, E>) -> Result<Self, E> {
        Ok(Self {
            skill: sums(&mut sum, skill_names)?,
            global: sums(&mut sum, global_names)?,
        })
    }
}

fn sums<E>(
    sum: &mut impl FnMut(&[ModName]) -> Result<f64, E>,
    names: fn(DamageType, DamageType) -> Vec<ModName>,
) -> Result<DamageTypeMap<DamageTypeMap<f64>>, E> {
    let mut sums = DamageTypeMap::<DamageTypeMap<f64>>::default();
    for from in DamageType::ALL {
        for to in DamageType::ALL {
            sums[from][to] = sum(&names(from, to))?;
        }
    }
    Ok(sums)
}

fn skill_names(from: DamageType, to: DamageType) -> Vec<ModName> {
    vec![
        ModName::from_pob(&format!("SkillDamageConvertTo{to}")),
        ModName::from_pob(&format!("Skill{from}DamageConvertTo{to}")),
    ]
}

fn global_names(from: DamageType, to: DamageType) -> Vec<ModName> {
    let mut names = vec![
        ModName::from_pob(&format!("DamageConvertTo{to}")),
        ModName::from_pob(&format!("{from}DamageConvertTo{to}")),
    ];
    if from.is_elemental() {
        names.push(ModName::from_pob(&format!("ElementalDamageConvertTo{to}")));
    }
    if from != DamageType::Chaos {
        names.push(ModName::from_pob(&format!("NonChaosDamageConvertTo{to}")));
    }
    names
}

/// A skill's conversion table: per source type, the share converted to each type and the
/// multiplier of what stays.
///
/// ```
/// use tc_core::calc::conversion::{ConversionMatrix, ConversionSums, GainTable};
/// use tc_core::calc::damage::{DamageType, DamageTypeMap};
///
/// let mut sums = ConversionSums::default();
/// sums.global[DamageType::Physical][DamageType::Cold] = 25.0;
/// let matrix = ConversionMatrix::new(&sums);
/// assert_eq!(matrix.share(DamageType::Physical, DamageType::Cold), 0.25);
///
/// let mut bases = DamageTypeMap::default();
/// bases[DamageType::Physical] = 2.0;
/// let gains = GainTable::default();
/// assert_eq!(matrix.summed(&bases, &gains, DamageType::Physical), 1.5);
/// assert_eq!(matrix.summed(&bases, &gains, DamageType::Cold), 0.5);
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

    /// The damage `to` gains from every type with `gains`, the pass's gain table: PoB's
    /// `calcGainedDamage`, which gains from what each type keeps and what converts into it.
    #[must_use]
    pub fn gained(&self, bases: &DamageTypeMap<f64>, gains: &GainTable, to: DamageType) -> f64 {
        DamageType::ALL.into_iter().fold(0.0, |gained, from| {
            let gain = gains.gain(from, to);
            if gain > 0.0 {
                gained + (bases[from] * self.mult(from) + self.converted(bases, from)) * gain
            } else {
                gained
            }
        })
    }

    /// `to`'s base damage after conversion and gain: what stays of its own base, plus what
    /// converts into it, plus what it gains with `gains`, added in that order (PoB's
    /// `<type>SummedMinBase` and `<type>SummedMaxBase`).
    #[must_use]
    pub fn summed(&self, bases: &DamageTypeMap<f64>, gains: &GainTable, to: DamageType) -> f64 {
        bases[to] * self.mult(to) + self.converted(bases, to) + self.gained(bases, gains, to)
    }
}

/// The ModDb sums of one pass's gains, queried with the skill cfg, before PoB clamps them.
///
/// `global[from][to]` is the `BASE` sum of `DamageAs<to>`, `DamageGainAs<to>`,
/// `<from>DamageAs<to>`, `<from>DamageGainAs<to>`, their `ElementalDamage…` forms when `from` is
/// elemental and their `NonChaosDamage…` forms when it is not chaos; `skill[from][to]` is that of
/// `SkillDamageGainAs<to>`, `Skill<from>DamageGainAs<to>`, `SkillElementalDamageGainAs<to>` when
/// `from` is elemental and `SkillNonChaosDamageGainAs<to>` when it is not chaos. Each is a
/// percentage.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GainSums {
    /// The global gain sums, by source then destination.
    pub global: DamageTypeMap<DamageTypeMap<f64>>,
    /// The skill gain sums, by source then destination.
    pub skill: DamageTypeMap<DamageTypeMap<f64>>,
}

impl GainSums {
    /// The sums `sum` gives for each source and destination's mod names, in PoB's order: by
    /// source then destination, the global gains, then the skill gains.
    ///
    /// # Errors
    ///
    /// The first error of `sum`.
    pub fn query<E>(mut sum: impl FnMut(&[ModName]) -> Result<f64, E>) -> Result<Self, E> {
        let mut sums = Self::default();
        for from in DamageType::ALL {
            for to in DamageType::ALL {
                sums.global[from][to] = sum(&global_gain_names(from, to))?;
                sums.skill[from][to] = sum(&skill_gain_names(from, to))?;
            }
        }
        Ok(sums)
    }
}

fn global_gain_names(from: DamageType, to: DamageType) -> Vec<ModName> {
    let mut names = vec![
        ModName::from_pob(&format!("DamageAs{to}")),
        ModName::from_pob(&format!("DamageGainAs{to}")),
        ModName::from_pob(&format!("{from}DamageAs{to}")),
        ModName::from_pob(&format!("{from}DamageGainAs{to}")),
    ];
    if from.is_elemental() {
        names.push(ModName::from_pob(&format!("ElementalDamageAs{to}")));
        names.push(ModName::from_pob(&format!("ElementalDamageGainAs{to}")));
    }
    if from != DamageType::Chaos {
        names.push(ModName::from_pob(&format!("NonChaosDamageAs{to}")));
        names.push(ModName::from_pob(&format!("NonChaosDamageGainAs{to}")));
    }
    names
}

fn skill_gain_names(from: DamageType, to: DamageType) -> Vec<ModName> {
    let mut names = vec![
        ModName::from_pob(&format!("SkillDamageGainAs{to}")),
        ModName::from_pob(&format!("Skill{from}DamageGainAs{to}")),
    ];
    if from.is_elemental() {
        names.push(ModName::from_pob(&format!(
            "SkillElementalDamageGainAs{to}"
        )));
    }
    if from != DamageType::Chaos {
        names.push(ModName::from_pob(&format!("SkillNonChaosDamageGainAs{to}")));
    }
    names
}

/// Where a pass's gains go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GainDestination {
    /// Each gain goes to the type it names.
    #[default]
    AsListed,
    /// Every gain goes to Cold (`DamageGainIsOnlyCold`).
    OnlyCold,
}

/// A hand pass's gain table: per source type, the share of its damage each type gains as extra.
///
/// ```
/// use tc_core::calc::conversion::{GainDestination, GainSums, GainTable};
/// use tc_core::calc::damage::DamageType;
///
/// let mut sums = GainSums::default();
/// sums.global[DamageType::Physical][DamageType::Fire] = 36.0;
/// let gains = GainTable::new(&sums, GainDestination::AsListed);
/// assert_eq!(gains.gain(DamageType::Physical, DamageType::Fire), 0.36);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GainTable {
    gains: DamageTypeMap<DamageTypeMap<f64>>,
}

impl GainTable {
    /// The table PoB builds from `sums`: each sum clamped at 0, the global and skill gains of a
    /// pair added and divided by 100, unrounded; to `destination`'s type, in list order.
    #[must_use]
    pub fn new(sums: &GainSums, destination: GainDestination) -> Self {
        Self {
            gains: DamageTypeMap::from_fn(|from| {
                let mut row = DamageTypeMap::<f64>::default();
                for to in DamageType::ALL {
                    let global = lua::max(sums.global[from][to], 0.0);
                    let skill = lua::max(sums.skill[from][to], 0.0);
                    let into = match destination {
                        GainDestination::AsListed => to,
                        GainDestination::OnlyCold => DamageType::Cold,
                    };
                    row[into] += (global + skill) / 100.0;
                }
                row
            }),
        }
    }

    /// The share of `from`'s damage that `to` gains as extra.
    #[must_use]
    pub fn gain(&self, from: DamageType, to: DamageType) -> f64 {
        self.gains[from][to]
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
        assert_eq!(
            bits(matrix.summed(&bases(7.0, 3.0), &GainTable::default(), Physical)),
            bits(7.0)
        );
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
            bits(matrix.summed(&bases, &GainTable::default(), Physical)),
            bits(1.000_000_000_000_000_9)
        );
        assert_eq!(
            bits(matrix.summed(&bases, &GainTable::default(), Cold)),
            bits(33.0)
        );
        assert_eq!(
            bits(matrix.summed(&bases, &GainTable::default(), Lightning)),
            bits(33.0)
        );
        assert_eq!(
            bits(matrix.summed(&bases, &GainTable::default(), Fire)),
            bits(299.0)
        );
    }

    #[test]
    fn converted_base_stays_fractional_until_the_destination() {
        // TestOffence "keeps converted damage fractional until destination calculation", and
        // port-offence-conversion-fractional-sorceress-l50's golden.
        let mut sums = ConversionSums::default();
        sums.global[Physical][Cold] = 25.0;
        let matrix = ConversionMatrix::new(&sums);
        let bases = bases(2.0, 266.0);
        assert_eq!(
            bits(matrix.summed(&bases, &GainTable::default(), Physical)),
            bits(1.5)
        );
        assert_eq!(
            bits(matrix.summed(&bases, &GainTable::default(), Cold)),
            bits(0.5)
        );
        assert_eq!(
            bits(matrix.summed(&bases, &GainTable::default(), Fire)),
            bits(266.0)
        );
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
    fn gained_damage_adds_into_the_summed_base_unrounded() {
        // port-itemparse-rune-effect-sorceress-l50: 12% and 24% DamageGainAsFire from the rune,
        // on 2 to 5 physical; its golden's FireSummedMinBase and FireSummedMaxBase.
        let mut sums = GainSums::default();
        for from in DamageType::ALL {
            sums.global[from][Fire] = 12.0 + 24.0;
        }
        let gains = GainTable::new(&sums, GainDestination::AsListed);
        let matrix = ConversionMatrix::default();
        assert_eq!(bits(gains.gain(Physical, Fire)), bits(0.36));
        assert_eq!(
            bits(matrix.summed(&bases(2.0, 0.0), &gains, Fire)),
            bits(0.72)
        );
        assert_eq!(
            bits(matrix.summed(&bases(5.0, 0.0), &gains, Fire)),
            bits(1.799_999_999_999_999_8)
        );
        assert_eq!(
            bits(matrix.summed(&bases(2.0, 0.0), &gains, Physical)),
            bits(2.0)
        );
    }

    #[test]
    fn a_skill_conversion_converts_again_and_gains_from_every_kept_and_converted_part() {
        // offence-conversion-skill-global-ranger-l50: Electrocuting Arrow's 80% Physical to
        // Lightning skill conversion and 20% DamageGainAsLightning, with 50% of Lightning
        // converted to Cold; its golden's MainHand summed bases on 36 to 60 physical.
        let mut sums = ConversionSums::default();
        sums.skill[Physical][Lightning] = 80.0;
        sums.global[Lightning][Cold] = 50.0;
        let matrix = ConversionMatrix::new(&sums);
        let mut gain_sums = GainSums::default();
        for from in DamageType::ALL {
            gain_sums.global[from][Lightning] = 20.0;
        }
        let gains = GainTable::new(&gain_sums, GainDestination::AsListed);
        assert_eq!(bits(matrix.share(Physical, Lightning)), bits(0.4));
        assert_eq!(bits(matrix.share(Physical, Cold)), bits(0.4));
        assert_eq!(bits(matrix.mult(Physical)), bits(0.199_999_999_999_999_96));
        assert_eq!(bits(matrix.mult(Lightning)), bits(0.5));
        let cases = [
            (36.0, Physical, 7.199_999_999_999_998),
            (36.0, Lightning, 21.6),
            (36.0, Cold, 14.4),
            (60.0, Physical, 11.999_999_999_999_996),
            (60.0, Lightning, 36.0),
            (60.0, Cold, 24.0),
        ];
        for (physical, to, want) in cases {
            let got = matrix.summed(&bases(physical, 0.0), &gains, to);
            assert_eq!(bits(got), bits(want), "{to:?} from {physical} physical");
        }
    }

    #[test]
    fn only_cold_adds_every_gain_into_cold_in_list_order() {
        let mut sums = GainSums::default();
        sums.global[Physical][Lightning] = 10.0;
        sums.skill[Physical][Cold] = 20.0;
        sums.global[Physical][Fire] = 30.0;
        sums.skill[Physical][Fire] = -50.0;
        let gains = GainTable::new(&sums, GainDestination::OnlyCold);
        assert_eq!(bits(gains.gain(Physical, Cold)), bits(0.1 + 0.2 + 0.3));
        for to in [Physical, Lightning, Fire, Chaos] {
            assert_eq!(bits(gains.gain(Physical, to)), bits(0.0));
        }
        let listed = GainTable::new(&sums, GainDestination::AsListed);
        assert_eq!(bits(listed.gain(Physical, Fire)), bits(0.3));
    }

    /// The sums of a mod store holding `mods`, each `(name, value)` once, as `sum` reads them,
    /// and every name list it was asked for, in order.
    fn queried(mods: &[(&str, f64)]) -> (ConversionSums, Vec<Vec<String>>) {
        let mut asked = Vec::new();
        let sums = ConversionSums::query(|names| {
            asked.push(names.iter().map(ModName::to_pob).collect::<Vec<_>>());
            let total = mods
                .iter()
                .filter(|(name, _)| names.contains(&ModName::from_pob(name)))
                .map(|&(_, value)| value)
                .sum();
            Ok::<_, ()>(total)
        })
        .unwrap();
        (sums, asked)
    }

    #[test]
    fn query_asks_for_pobs_names_skill_then_global_by_source_then_destination() {
        let (_, asked) = queried(&[]);
        assert_eq!(asked.len(), 50);
        let names = |index: usize| asked[index].join(" ");
        assert_eq!(
            names(0),
            "SkillDamageConvertToPhysical SkillPhysicalDamageConvertToPhysical"
        );
        assert_eq!(
            names(5 * 3 + 1),
            "SkillDamageConvertToLightning SkillFireDamageConvertToLightning"
        );
        assert_eq!(
            names(25 + 2),
            "DamageConvertToCold PhysicalDamageConvertToCold NonChaosDamageConvertToCold"
        );
        assert_eq!(
            names(25 + 5 * 3 + 1),
            "DamageConvertToLightning FireDamageConvertToLightning \
             ElementalDamageConvertToLightning NonChaosDamageConvertToLightning"
        );
        assert_eq!(
            names(25 + 5 * 4 + 3),
            "DamageConvertToFire ChaosDamageConvertToFire"
        );
    }

    #[test]
    fn query_returns_the_first_error_of_the_sum_and_asks_no_more() {
        let mut calls = 0;
        let got = ConversionSums::query(|_| {
            calls += 1;
            if calls == 3 { Err("budget") } else { Ok(0.0) }
        });
        assert_eq!(got, Err("budget"));
        assert_eq!(calls, 3);
    }

    #[test]
    fn gain_query_asks_global_then_skill_names_by_source_then_destination() {
        let mut asked = Vec::new();
        let sums = GainSums::query(|names| {
            asked.push(
                names
                    .iter()
                    .map(ModName::to_pob)
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            Ok::<_, ()>(if asked.len() % 2 == 0 { 2.0 } else { 1.0 })
        })
        .unwrap();
        assert_eq!(asked.len(), 50);
        assert_eq!(
            asked[0],
            "DamageAsPhysical DamageGainAsPhysical PhysicalDamageAsPhysical \
             PhysicalDamageGainAsPhysical NonChaosDamageAsPhysical NonChaosDamageGainAsPhysical"
        );
        assert_eq!(
            asked[1],
            "SkillDamageGainAsPhysical SkillPhysicalDamageGainAsPhysical \
             SkillNonChaosDamageGainAsPhysical"
        );
        assert_eq!(
            asked[2 * (5 * 3 + 2)],
            "DamageAsCold DamageGainAsCold FireDamageAsCold FireDamageGainAsCold \
             ElementalDamageAsCold ElementalDamageGainAsCold NonChaosDamageAsCold \
             NonChaosDamageGainAsCold"
        );
        assert_eq!(
            asked[2 * (5 * 3 + 2) + 1],
            "SkillDamageGainAsCold SkillFireDamageGainAsCold SkillElementalDamageGainAsCold \
             SkillNonChaosDamageGainAsCold"
        );
        assert_eq!(
            asked[49],
            "SkillDamageGainAsChaos SkillChaosDamageGainAsChaos"
        );
        assert_eq!(bits(sums.global[Fire][Cold]), bits(1.0));
        assert_eq!(bits(sums.skill[Fire][Cold]), bits(2.0));
        let mut calls = 0;
        let failed = GainSums::query(|_| {
            calls += 1;
            if calls == 2 { Err("budget") } else { Ok(0.0) }
        });
        assert_eq!((failed, calls), (Err("budget"), 2));
    }

    #[test]
    fn queried_sums_give_the_skill_global_ranger_golden() {
        // offence-conversion-skill-global-ranger-l50: the skill conversion and the global
        // conversion out of its destination, as the store holds them; its golden's MainHand
        // summed bases on 36 physical, with no gain.
        let (sums, _) = queried(&[
            ("SkillPhysicalDamageConvertToLightning", 80.0),
            ("LightningDamageConvertToCold", 50.0),
            ("ElementalDamageConvertToChaos", 0.0),
        ]);
        let mut want = ConversionSums::default();
        want.skill[Physical][Lightning] = 80.0;
        want.global[Lightning][Cold] = 50.0;
        assert_eq!(sums, want);
        let matrix = ConversionMatrix::new(&sums);
        assert_eq!(bits(matrix.mult(Physical)), bits(0.199_999_999_999_999_96));
        assert_eq!(bits(matrix.share(Physical, Cold)), bits(0.4));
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
