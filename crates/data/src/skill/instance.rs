//! The stats of a skill instance at its level and quality.

// Behaviour reference: src/Modules/CalcTools.lua calcLib.buildSkillInstanceStats (lines 160-231)
// @ 868135ae.

use std::collections::BTreeMap;

use tc_core::calc::pob_math::helpers::round;
use tc_core::calc::pob_math::lua::{modf, pow};

use super::{Interpolation, Skill, StatSet};

/// Whether an instance's quality also gives the skill's alternative quality stats, as PoB's
/// `env.useAltGemQualityStats` (the `GemlingQuality` flag) decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AltQuality {
    /// Only the quality stats.
    Without,
    /// The quality stats and the alternative quality stats.
    With,
}

/// What a skill instance's stats depend on besides its skill and stat set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    /// The instance's level.
    pub level: f64,
    /// The instance's quality; NaN when PoB holds it as nil.
    pub quality: f64,
    /// The instance's actor level, which PoB sets only for a minion's skills.
    pub actor_level: Option<f64>,
    /// Whether the quality gives the alternative quality stats.
    pub alt_quality: AltQuality,
    /// PoB's `data.gameConstants.SkillDamageBaseEffectiveness`.
    pub base_effectiveness: f64,
}

/// A skill instance whose stats PoB cannot build: Lua raises an error.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InstanceError {
    /// The instance has no quality to compare with 0.
    #[error("skill instance has no quality")]
    NoQuality,
    /// A stat interpolated by effectiveness has no actor level to scale by.
    #[error("stat {stat} has no actor level for its effectiveness")]
    NoActorLevel {
        /// The stat.
        stat: Box<str>,
    },
    /// A stat interpolated by effectiveness has no value at the level.
    #[error("stat {stat} has no value to scale by effectiveness")]
    NoValue {
        /// The stat.
        stat: Box<str>,
    },
    /// A stat interpolated linearly, which reads values the data has no field for.
    #[error("stat {stat} is interpolated linearly")]
    LinearInterpolation {
        /// The stat.
        stat: Box<str>,
    },
}

impl Skill {
    /// `buildSkillInstanceStats`: the stats of `instance` of this skill with the stat set
    /// `stat_set`, by stat. The quality stats come first, each adding the integer part of its
    /// value times the quality; then each stat of the stat set at the instance's level (else its
    /// first), scaled by damage effectiveness where its interpolation says so; then the constant
    /// stats.
    ///
    /// # Errors
    ///
    /// [`InstanceError`] where PoB raises a Lua error.
    pub fn instance_stats<'s>(
        &'s self,
        stat_set: &'s StatSet,
        instance: Instance,
    ) -> Result<BTreeMap<&'s str, f64>, InstanceError> {
        let mut stats: BTreeMap<&str, f64> = BTreeMap::new();
        let mut add = |stat: &'s str, value: f64| *stats.entry(stat).or_insert(0.0) += value;
        if instance.quality.is_nan() {
            return Err(InstanceError::NoQuality);
        }
        if instance.quality > 0.0 {
            let alt: &[_] = match instance.alt_quality {
                AltQuality::Without => &[],
                AltQuality::With => &self.alt_quality_stats,
            };
            for stat in self.quality_stats.iter().chain(alt) {
                add(&stat.stat, modf(stat.value * instance.quality).0);
            }
        }
        let level = level_index(instance.level);
        let set_level = level
            .and_then(|level| stat_set.levels.get(level))
            .or_else(|| stat_set.levels.get(1));
        let mut effectiveness = None;
        for (index, stat) in stat_set.stats.iter().enumerate() {
            let value = set_level.and_then(|level| level.values.get(index)).copied();
            let interpolation = set_level
                .and_then(|level| level.interpolation.get(index))
                .copied()
                .unwrap_or_default();
            let value = match (interpolation, value) {
                (Interpolation::Fixed, value) => value.unwrap_or(1.0),
                (Interpolation::Effectiveness, value) => {
                    let scale = match effectiveness {
                        Some(scale) => scale,
                        None => {
                            let actor_level = actor_level(stat_set, set_level, instance)
                                .ok_or_else(|| InstanceError::NoActorLevel {
                                    stat: stat.clone(),
                                })?;
                            let scale = scale(stat_set, actor_level, instance.base_effectiveness);
                            *effectiveness.insert(scale)
                        }
                    };
                    let value =
                        value.ok_or_else(|| InstanceError::NoValue { stat: stat.clone() })?;
                    round(scale * value)
                }
                (Interpolation::Linear, _) => {
                    return Err(InstanceError::LinearInterpolation { stat: stat.clone() });
                }
            };
            add(stat, value);
        }
        for stat in &stat_set.constant_stats {
            add(&stat.stat, stat.value);
        }
        Ok(stats)
    }
}

/// The level `levels[level]` reads: an integer level, which a table of levels can hold.
fn level_index(level: f64) -> Option<u32> {
    if level.fract() != 0.0 || !(1.0..=f64::from(u32::MAX)).contains(&level) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "level is an integer in [1, u32::MAX], checked above, so the cast is exact"
    )]
    Some(level as u32)
}

/// `#statSet.levels < 5 and skillInstance.actorLevel or statSetLevel.actorLevel`.
fn actor_level(
    stat_set: &StatSet,
    set_level: Option<&super::StatSetLevel>,
    instance: Instance,
) -> Option<f64> {
    let border = (1..)
        .take_while(|&level| stat_set.levels.get(level).is_some())
        .count();
    match instance.actor_level {
        Some(level) if border < 5 => Some(level),
        _ => set_level.and_then(|level| level.actor_level),
    }
}

/// The damage effectiveness of `stat_set` at `actor_level`, multiplied in PoB's order.
fn scale(stat_set: &StatSet, actor_level: f64, base: f64) -> f64 {
    let incremental = stat_set.incremental_effectiveness.unwrap_or(0.0);
    let damage = stat_set.damage_incremental_effectiveness.unwrap_or(0.0);
    base * stat_set.base_effectiveness.unwrap_or(1.0)
        * (1.0 + incremental * (actor_level - 1.0))
        * pow(1.0 + damage, actor_level - 1.0)
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;
    use crate::read::At;
    use crate::stat_map::StatMap;

    const LEVEL: &str = r#""actorLevel":3,"statInterpolation":[1,3]"#;

    fn skill(levels: &str) -> Skill {
        let json = format!(
            r#"{{"altQualityStats":[["a",1]],"id":"T","levels":[{{"levelRequirement":0}},{{"levelRequirement":0}}],"name":"T","qualityStats":[["a",0.75],["d",-0.5]],"statMap":{{"$t":"empty"}},"statSets":[{{"baseEffectiveness":2,"constantStats":[["c",5]],"damageIncrementalEffectiveness":1,"incrementalEffectiveness":0.5,"label":"T","levels":{levels},"statDescriptionScope":"s","statMap":{{"$t":"empty"}},"stats":["a","b","c"]}}]}}"#
        );
        let value = canon::decode(json.as_bytes()).unwrap();
        Skill::read(&At::root(&value), &StatMap::default()).unwrap()
    }

    fn instance(level: f64, quality: f64) -> Instance {
        Instance {
            level,
            quality,
            actor_level: None,
            alt_quality: AltQuality::Without,
            base_effectiveness: 1.5,
        }
    }

    fn stats(skill: &Skill, instance: Instance) -> Result<Vec<(&str, f64)>, InstanceError> {
        let stats = skill.instance_stats(&skill.stat_sets[0], instance)?;
        Ok(stats.into_iter().collect())
    }

    fn two_levels() -> Skill {
        skill(&format!(
            r##"[{{"#1":2,"#2":10,{LEVEL}}},{{"#1":4,"#2":10,{LEVEL}}}]"##
        ))
    }

    #[test]
    fn instance_stats_add_quality_level_and_constant_stats() {
        let skill = two_levels();
        // b: round(1.5 * 2 * (1 + 0.5 * 2) * 2 ^ 2 * 10); c: 1 past the level's values, plus 5.
        let want = [("a", 6.0), ("b", 240.0), ("c", 6.0), ("d", -1.0)];
        assert_eq!(stats(&skill, instance(2.0, 3.0)).unwrap(), want);
    }

    #[test]
    fn instance_stats_at_a_missing_level_read_the_first_and_without_quality_skip_its_stats() {
        let skill = two_levels();
        for level in [9.0, 1.5] {
            let want = [("a", 2.0), ("b", 240.0), ("c", 6.0)];
            assert_eq!(
                stats(&skill, instance(level, 0.0)).unwrap(),
                want,
                "{level}"
            );
        }
    }

    #[test]
    fn instance_stats_alt_quality_and_actor_level_follow_the_instance() {
        let skill = two_levels();
        let with = Instance {
            alt_quality: AltQuality::With,
            actor_level: Some(2.0),
            ..instance(1.0, 3.0)
        };
        // b: round(1.5 * 2 * (1 + 0.5) * 2 * 10), at the instance's actor level as there are
        // fewer than 5 levels.
        let want = [("a", 7.0), ("b", 90.0), ("c", 6.0), ("d", -1.0)];
        assert_eq!(stats(&skill, with).unwrap(), want);
    }

    #[test]
    fn instance_stats_pob_cannot_build_are_errors() {
        let skill = two_levels();
        let nil = stats(&skill, instance(1.0, f64::NAN));
        assert_eq!(nil, Err(InstanceError::NoQuality));
        let no_actor = skill_err(r##"[{"#1":2,"#2":10,"statInterpolation":[1,3]}]"##);
        assert!(matches!(no_actor, InstanceError::NoActorLevel { ref stat } if &**stat == "b"));
        let no_value = skill_err(r##"[{"#1":2,"actorLevel":3,"statInterpolation":[1,3]}]"##);
        assert!(matches!(no_value, InstanceError::NoValue { ref stat } if &**stat == "b"));
        let linear = skill_err(r##"[{"#1":2,"#2":10,"statInterpolation":[2]}]"##);
        assert!(
            matches!(linear, InstanceError::LinearInterpolation { ref stat } if &**stat == "a")
        );
    }

    fn skill_err(levels: &str) -> InstanceError {
        stats(&skill(levels), instance(1.0, 0.0)).unwrap_err()
    }
}
