//! Skill and stat set levels.

// Behaviour reference: CalcTools.lua validateGemLevel (lines 60-77) and
// buildSkillInstanceStats (lines 177-224), CalcActiveSkill.lua support levels (lines 756-800)
// @ 868135ae

use tc_core::canon::{CanonKey, CanonValue};

use crate::error::RecordProblem;
use crate::read::{At, Problem};

/// The levels of a skill or stat set, ascending. Most start at 1 with no gap, but some skills
/// have a single level, such as 8 or 20.
#[derive(Clone, Debug, PartialEq)]
pub struct Levels<T> {
    levels: Box<[(u32, T)]>,
}

impl<T> Levels<T> {
    /// Level `level`, if there is one.
    #[must_use]
    pub fn get(&self, level: u32) -> Option<&T> {
        let index = self
            .levels
            .binary_search_by_key(&level, |(at, _)| *at)
            .ok()?;
        self.levels.get(index).map(|(_, data)| data)
    }

    /// Every level and its data, ascending.
    pub fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.levels.iter().map(|(level, data)| (*level, data))
    }

    /// The number of levels.
    #[must_use]
    pub fn len(&self) -> usize {
        self.levels.len()
    }

    /// Whether there are no levels.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.levels.is_empty()
    }

    /// Reads a levels table, a sequence or a table keyed by level, each level with `read`.
    pub(crate) fn read(
        at: &At<'_>,
        read: impl Fn(&At<'_>) -> Result<T, Problem>,
    ) -> Result<Self, Problem> {
        let levels = match at.entries() {
            Ok(entries) => entries
                .into_iter()
                .map(|(key, level)| match key {
                    CanonKey::Int(index) => match u32::try_from(index.get()) {
                        Ok(number) if number > 0 => Ok((number, read(&level)?)),
                        _ => level.fail(RecordProblem::UnexpectedField),
                    },
                    CanonKey::Str(_) => level.fail(RecordProblem::UnexpectedField),
                })
                .collect::<Result<_, _>>()?,
            Err(_) => (1..)
                .zip(at.items()?)
                .map(|(number, level)| Ok((number, read(&level)?)))
                .collect::<Result<_, _>>()?,
        };
        Ok(Self { levels })
    }
}

/// A level of a skill: PoB's `levels[n]`.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct SkillLevel {
    /// The character level the skill level requires.
    pub level_requirement: Option<f64>,
    /// The cost of a use, by resource (such as `Mana` or `ManaPerMinute`), ascending.
    pub cost: Box<[(Box<str>, f64)]>,
    /// The base critical hit chance, in percent.
    pub crit_chance: Option<f64>,
    /// The attack damage multiplier, in percent.
    pub base_multiplier: Option<f64>,
    /// PoB's `attackSpeedMultiplier`, in percent.
    pub attack_speed_multiplier: Option<f64>,
    /// PoB's `attackTime`, in milliseconds.
    pub attack_time: Option<f64>,
    /// PoB's `additionalAttackTime`, in milliseconds.
    pub additional_attack_time: Option<f64>,
    /// The cooldown, in seconds.
    pub cooldown: Option<f64>,
    /// PoB's `storedUses`.
    pub stored_uses: Option<f64>,
    /// A support's cost multiplier, in percent.
    pub mana_multiplier: Option<f64>,
    /// A support's reservation multiplier, in percent.
    pub reservation_multiplier: Option<f64>,
    /// The spirit the skill reserves.
    pub spirit_reservation_flat: Option<f64>,
    /// PoB's `damageEffectiveness`.
    pub damage_effectiveness: Option<f64>,
    /// PoB's `PvPDamageMultiplier`, in percent.
    pub pvp_damage_multiplier: Option<f64>,
}

impl SkillLevel {
    /// Reads a skill level; a field it does not know is an error.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        let mut level = Self::default();
        for (key, field) in at.entries()? {
            let CanonKey::Str(name) = key else {
                return field.fail(RecordProblem::UnexpectedField);
            };
            if name == "cost" {
                level.cost = field
                    .entries()?
                    .into_iter()
                    .map(|(resource, amount)| match resource {
                        CanonKey::Str(resource) => Ok((resource.as_str().into(), amount.number()?)),
                        CanonKey::Int(_) => amount.fail(RecordProblem::UnexpectedField),
                    })
                    .collect::<Result<_, _>>()?;
                continue;
            }
            let slot = match name.as_str() {
                "levelRequirement" => &mut level.level_requirement,
                "critChance" => &mut level.crit_chance,
                "baseMultiplier" => &mut level.base_multiplier,
                "attackSpeedMultiplier" => &mut level.attack_speed_multiplier,
                "attackTime" => &mut level.attack_time,
                "additionalAttackTime" => &mut level.additional_attack_time,
                "cooldown" => &mut level.cooldown,
                "storedUses" => &mut level.stored_uses,
                "manaMultiplier" => &mut level.mana_multiplier,
                "reservationMultiplier" => &mut level.reservation_multiplier,
                "spiritReservationFlat" => &mut level.spirit_reservation_flat,
                "damageEffectiveness" => &mut level.damage_effectiveness,
                "PvPDamageMultiplier" => &mut level.pvp_damage_multiplier,
                _ => return field.fail(RecordProblem::UnexpectedField),
            };
            *slot = Some(field.number()?);
        }
        Ok(level)
    }
}

/// How a stat's value at a level is found: PoB's `statInterpolation` code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Interpolation {
    /// The level's value as it is (PoB's code 1, or any code but 2 and 3).
    #[default]
    Fixed,
    /// Interpolated between levels by level requirement (code 2).
    Linear,
    /// The level's value times the stat set's damage effectiveness (code 3).
    Effectiveness,
}

/// A level of a stat set: the values of its stats, and the fields it overrides of its skill's
/// level.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct StatSetLevel {
    /// The value of each stat of the stat set's `stats`, in order; a stat past the end has 1.
    pub values: Box<[f64]>,
    /// How each value is found, in order; a stat past the end is [`Interpolation::Fixed`].
    pub interpolation: Box<[Interpolation]>,
    /// The level the effectiveness interpolation uses.
    pub actor_level: Option<f64>,
    /// The attack damage multiplier, in percent, in place of the skill level's.
    pub base_multiplier: Option<f64>,
    /// The base critical hit chance, in place of the skill level's.
    pub crit_chance: Option<f64>,
}

impl StatSetLevel {
    /// Reads a stat set level; a field it does not know is an error.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        let mut level = Self::default();
        let mut values = Vec::new();
        for (key, field) in at.entries()? {
            match key {
                CanonKey::Int(index) if usize::try_from(index.get()) == Ok(values.len() + 1) => {
                    values.push(field.number()?);
                }
                CanonKey::Int(_) => return field.fail(RecordProblem::UnexpectedField),
                CanonKey::Str(name) => match name.as_str() {
                    "statInterpolation" => level.interpolation = field.list(interpolation)?,
                    "actorLevel" => level.actor_level = Some(field.number()?),
                    "baseMultiplier" => level.base_multiplier = Some(field.number()?),
                    "critChance" => level.crit_chance = Some(field.number()?),
                    _ => return field.fail(RecordProblem::UnexpectedField),
                },
            }
        }
        level.values = values.into_boxed_slice();
        Ok(level)
    }
}

#[expect(clippy::float_cmp, reason = "PoB compares the code with == exactly")]
fn interpolation(at: &At<'_>) -> Result<Interpolation, Problem> {
    match at.value() {
        CanonValue::Number(code) if *code == 2.0 => Ok(Interpolation::Linear),
        CanonValue::Number(code) if *code == 3.0 => Ok(Interpolation::Effectiveness),
        CanonValue::Number(_) => Ok(Interpolation::Fixed),
        _ => at.fail(RecordProblem::WrongType),
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn decode(json: &str) -> CanonValue {
        canon::decode(json.as_bytes()).unwrap()
    }

    fn problem<T: std::fmt::Debug>(read: Result<T, Problem>) -> String {
        let Problem { path, problem } = read.unwrap_err();
        format!("{path} {problem}")
    }

    #[test]
    fn levels_read_a_sequence_from_1_or_a_table_keyed_by_level() {
        let value = decode(r#"[{"critChance":9},{"critChance":10}]"#);
        let levels = Levels::read(&At::root(&value), SkillLevel::read).unwrap();
        let got: Vec<_> = levels.iter().map(|(n, l)| (n, l.crit_chance)).collect();
        assert_eq!(got, [(1, Some(9.0)), (2, Some(10.0))]);
        let value = decode(r##"{"#8":{"levelRequirement":0}}"##);
        let levels = Levels::read(&At::root(&value), SkillLevel::read).unwrap();
        assert_eq!(levels.get(8).map(|l| l.level_requirement), Some(Some(0.0)));
        assert!(levels.get(1).is_none());
        let value = decode(r##"{"#0":{"levelRequirement":0}}"##);
        let err = Levels::read(&At::root(&value), SkillLevel::read);
        assert_eq!(problem(err), "/#0 unexpected field");
    }

    #[test]
    fn skill_level_reads_cost_by_resource_and_rejects_unknown_fields() {
        let value = decode(r#"{"cost":{"Mana":8,"Ward":2},"levelRequirement":3}"#);
        let level = SkillLevel::read(&At::root(&value)).unwrap();
        let cost: Vec<_> = level.cost.iter().map(|(r, n)| (&**r, *n)).collect();
        assert_eq!(cost, [("Mana", 8.0), ("Ward", 2.0)]);
        assert_eq!(level.level_requirement, Some(3.0));
        let value = decode(r#"{"additionalAttackTime":250}"#);
        let level = SkillLevel::read(&At::root(&value)).unwrap();
        assert_eq!(level.additional_attack_time, Some(250.0));
        let value = decode(r#"{"manaReservationPercent":3}"#);
        let err = SkillLevel::read(&At::root(&value));
        assert_eq!(problem(err), "/manaReservationPercent unexpected field");
        let value = decode(r#"{"cost":{"Mana":"x"}}"#);
        let err = SkillLevel::read(&At::root(&value));
        assert_eq!(problem(err), "/cost/Mana wrong value type");
    }

    #[test]
    fn stat_set_level_reads_values_and_interpolation_codes() {
        let value =
            decode(r##"{"#1":1,"#2":20,"#3":5,"actorLevel":3.5,"statInterpolation":[1,2,3,0]}"##);
        let level = StatSetLevel::read(&At::root(&value)).unwrap();
        assert_eq!(&*level.values, [1.0, 20.0, 5.0]);
        assert_eq!(
            &*level.interpolation,
            [
                Interpolation::Fixed,
                Interpolation::Linear,
                Interpolation::Effectiveness,
                Interpolation::Fixed
            ]
        );
        assert_eq!(level.actor_level, Some(3.5));
        let empty = StatSetLevel::read(&At::root(&decode(r#"{"$t":"empty"}"#))).unwrap();
        assert_eq!(empty, StatSetLevel::default());
        let gapped = decode(r##"{"#1":1,"#3":5}"##);
        assert_eq!(
            problem(StatSetLevel::read(&At::root(&gapped))),
            "/#3 unexpected field"
        );
        let unknown = decode(r#"{"cost":1}"#);
        assert_eq!(
            problem(StatSetLevel::read(&At::root(&unknown))),
            "/cost unexpected field"
        );
    }
}
