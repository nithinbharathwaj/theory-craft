//! Stat sets: the stats, levels and stat map of one part of a skill.

// Behaviour reference: CalcTools.lua buildSkillInstanceStats (lines 161-231),
// CalcActiveSkill.lua mergeSkillInstanceMods (lines 116-140) @ 868135ae

use tc_core::canon::CanonKey;
use tc_core::model::Modifier;

use crate::error::RecordProblem;
use crate::read::{At, Problem};
use crate::skill::level::{Levels, StatSetLevel};
use crate::stat_map::StatMap;

/// A stat set of a skill.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct StatSet {
    /// The stat set's label, such as `Projectile`.
    pub label: Box<str>,
    /// PoB's `baseEffectiveness`, if given.
    pub base_effectiveness: Option<f64>,
    /// PoB's `incrementalEffectiveness`, if given.
    pub incremental_effectiveness: Option<f64>,
    /// PoB's `damageIncrementalEffectiveness`, if given.
    pub damage_incremental_effectiveness: Option<f64>,
    /// The skill flags the stat set sets, ascending, such as `spell`.
    pub base_flags: Box<[Box<str>]>,
    /// The skill flags the stat set sets to `false`, ascending, such as `hit`.
    pub false_base_flags: Box<[Box<str>]>,
    /// Mods the stat set always adds.
    pub base_mods: Box<[Modifier]>,
    /// The stats whose values its levels give, in order.
    pub stats: Box<[Box<str>]>,
    /// Stats with a value at every level.
    pub constant_stats: Box<[StatValue]>,
    /// PoB's `notMinionStat`: stats whose mods a support or buff does not give minions.
    pub not_minion_stats: Box<[Box<str>]>,
    /// The stat set's levels.
    pub levels: Levels<StatSetLevel>,
    /// The stat set's own stat map; other stats map through the skill stat map.
    pub stat_map: StatMap,
}

/// A stat and a number: a constant stat's value, or a quality stat's value per quality.
#[derive(Clone, Debug, PartialEq)]
pub struct StatValue {
    /// The stat.
    pub stat: Box<str>,
    /// The number; PoB counts an absent one as 0.
    pub value: f64,
}

impl StatValue {
    /// Reads `{ stat, value, … }`; items after the second are not read.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        let items = at.items()?;
        let mut items = items.iter();
        let Some(stat) = items.next() else {
            return at.fail(RecordProblem::MissingField);
        };
        Ok(Self {
            stat: stat.text()?,
            value: items.next().map_or(Ok(0.0), At::number)?,
        })
    }
}

type Names = Box<[Box<str>]>;

/// The names of the `baseFlags` table set to `true` and those set to `false`, each ascending.
fn flag_table(at: &At<'_>) -> Result<(Names, Names), Problem> {
    let (mut set, mut unset) = (Vec::new(), Vec::new());
    if let Some(flags) = at.opt_field("baseFlags")? {
        for (key, member) in flags.entries()? {
            let CanonKey::Str(name) = key else {
                return member.fail(RecordProblem::WrongType);
            };
            let names = if member.bool()? { &mut set } else { &mut unset };
            names.push(name.as_str().into());
        }
    }
    Ok((set.into(), unset.into()))
}

/// The fields of a stat set this crate reads.
const READ: [&str; 13] = [
    "label",
    "baseEffectiveness",
    "incrementalEffectiveness",
    "damageIncrementalEffectiveness",
    "baseFlags",
    "baseMods",
    "stats",
    "constantStats",
    "notMinionStat",
    "levels",
    "statMap",
    "statDescriptionScope",
    "infoMessage",
];

impl StatSet {
    /// Reads a stat set; a field it does not know is an error. `statDescriptionScope` and
    /// `infoMessage`, for display only, are not read.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        let number = |name| at.opt_field(name)?.map(|n| n.number()).transpose();
        let names = |name| {
            at.opt_field(name)?
                .map_or(Ok(Box::default()), |list| list.list(At::text))
        };
        let (base_flags, false_base_flags) = flag_table(at)?;
        let set = Self {
            label: at.field("label")?.text()?,
            base_effectiveness: number("baseEffectiveness")?,
            incremental_effectiveness: number("incrementalEffectiveness")?,
            damage_incremental_effectiveness: number("damageIncrementalEffectiveness")?,
            base_flags,
            false_base_flags,
            base_mods: at
                .opt_field("baseMods")?
                .map_or(Ok(Box::default()), |mods| mods.list(At::modifier))?,
            stats: names("stats")?,
            constant_stats: at
                .opt_field("constantStats")?
                .map_or(Ok(Box::default()), |stats| stats.list(StatValue::read))?,
            not_minion_stats: names("notMinionStat")?,
            levels: Levels::read(&at.field("levels")?, StatSetLevel::read)?,
            stat_map: StatMap::read(&at.field("statMap")?)?,
        };
        at.only_fields(&[&READ])?;
        Ok(set)
    }
}
