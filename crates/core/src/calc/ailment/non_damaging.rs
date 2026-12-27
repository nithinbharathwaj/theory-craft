//! The blocks of the non-damaging ailments, the buildups against the enemy's poise and a hit's
//! stun (design note 0024 §8).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § poise-related debuffs (lines
// 5921-5963), non-damaging ailments (lines 6033-6168), enemy stun modifiers (lines 6181-6217)
// @ 868135ae

use std::fmt;

use super::SourceDamage;
use crate::calc::pob_math::lua;

/// An ailment whose effect scales with damage and deals none, in the order of PoB's
/// `data.nonDamagingAilmentTypeList`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NonDamagingAilment {
    /// `Chill`.
    Chill,
    /// `Freeze`.
    Freeze,
    /// `Shock`.
    Shock,
}

impl NonDamagingAilment {
    /// Every non-damaging ailment, in PoB's order.
    pub const ALL: [Self; 3] = [Self::Chill, Self::Freeze, Self::Shock];

    /// The ailment's name in PoB's stat and mod names.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Chill => "Chill",
            Self::Freeze => "Freeze",
            Self::Shock => "Shock",
        }
    }
}

impl fmt::Display for NonDamagingAilment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A debuff a hit builds up against the enemy's poise, in the order PoB calculates them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Buildup {
    /// `Freeze`.
    Freeze,
    /// `Electrocute`.
    Electrocute,
    /// `HeavyStun`.
    HeavyStun,
    /// `Pin`.
    Pin,
}

impl Buildup {
    /// Every buildup, in PoB's order.
    pub const ALL: [Self; 4] = [Self::Freeze, Self::Electrocute, Self::HeavyStun, Self::Pin];

    /// The buildup's name in PoB's stat, mod and data names.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Freeze => "Freeze",
            Self::Electrocute => "Electrocute",
            Self::HeavyStun => "HeavyStun",
            Self::Pin => "Pin",
        }
    }
}

impl fmt::Display for Buildup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl SourceDamage {
    /// Non-crit and crit damage weighted by `crit_chance` percent of hits critting.
    #[must_use]
    pub fn crit_weighted(self, crit_chance: f64) -> f64 {
        self.hit * (1.0 - crit_chance / 100.0) + self.crit * crit_chance / 100.0
    }
}

/// What a point of hit damage builds up, in percent of the enemy's poise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuildupRate {
    /// The game's damage scale of the buildup (`<Buildup>DamageScale`).
    pub scale: f64,
    /// The enemy's poise threshold.
    pub threshold: f64,
    /// The increase, in percent.
    pub increased: f64,
    /// The product of the more multipliers, the enemy's included.
    pub more: f64,
}

impl BuildupRate {
    /// The buildup in percent per point of damage.
    #[must_use]
    pub fn per_damage(self) -> f64 {
        self.scale / self.threshold * (1.0 + self.increased / 100.0) * self.more * 100.0
    }
}

/// A non-damaging ailment's duration: `base` seconds with `increased` percent, `more` and the
/// debuff expiry multiplier `debuff`.
#[must_use]
pub fn ailment_duration(base: f64, increased: f64, more: f64, debuff: f64) -> f64 {
    base * (1.0 + increased / 100.0) * more * debuff
}

/// The chill a chilling area inflicts: `default` percent scaled by `effect` and floored, at most
/// `max`.
#[must_use]
pub fn chill_source_effect(default: f64, effect: f64, max: f64) -> f64 {
    lua::min(max, lua::floor(default * effect))
}

/// The multiplier of the enemy's stun threshold that `reduction` percent of reduced threshold
/// leaves; a reduction above 75% has diminishing returns.
#[must_use]
pub fn stun_threshold_mod(reduction: f64) -> f64 {
    if reduction > 75.0 {
        1.0 - (75.0 + (reduction - 75.0) * 25.0 / (reduction - 50.0)) / 100.0
    } else {
        1.0 - reduction / 100.0
    }
}

/// What the average duration of the stun a hit inflicts is computed from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StunDuration {
    /// The base duration in seconds.
    pub base: f64,
    /// The increase, in percent.
    pub increased: f64,
    /// The further increase on a crit, in percent.
    pub increased_on_crit: f64,
    /// The product of the more multipliers.
    pub more: f64,
    /// The chance to double the duration, in percent, before its cap of 100.
    pub double_chance: f64,
    /// The enemy's increased stun recovery, in percent.
    pub recovery: f64,
}

impl StunDuration {
    /// The average duration with `crit_chance` percent of hits critting.
    #[must_use]
    #[expect(
        clippy::float_cmp,
        reason = "PoB compares the crit chance with 100 exactly"
    )]
    pub fn average(self, crit_chance: f64) -> f64 {
        let minimum = self.base * self.more / (1.0 + self.recovery / 100.0);
        let mut average = if self.increased_on_crit != 0.0 && crit_chance != 0.0 {
            if crit_chance == 100.0 {
                minimum * (1.0 + (self.increased + self.increased_on_crit) / 100.0)
            } else {
                minimum
                    * (1.0
                        + (self.increased + self.increased_on_crit * crit_chance / 100.0) / 100.0)
            }
        } else {
            minimum * (1.0 + self.increased / 100.0)
        };
        let double = lua::min(self.double_chance, 100.0);
        if double != 0.0 {
            average *= 1.0 + double / 100.0;
        }
        average
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_damaging_ailments_and_buildups_are_named_in_pobs_order() {
        let names = NonDamagingAilment::ALL.map(NonDamagingAilment::name);
        assert_eq!(names, ["Chill", "Freeze", "Shock"]);
        let names = Buildup::ALL.map(Buildup::name);
        assert_eq!(names, ["Freeze", "Electrocute", "HeavyStun", "Pin"]);
        assert_eq!(Buildup::HeavyStun.to_string(), "HeavyStun");
        assert_eq!(NonDamagingAilment::Shock.to_string(), "Shock");
    }

    #[test]
    fn crit_weighted_mixes_non_crit_and_crit_damage_by_the_crit_chance() {
        let source = SourceDamage {
            hit: 100.0,
            crit: 300.0,
        };
        assert_eq!(source.crit_weighted(25.0), 150.0);
        assert_eq!(source.crit_weighted(0.0), 100.0);
        assert_eq!(source.crit_weighted(100.0), 300.0);
    }

    #[test]
    fn buildup_per_damage_divides_the_scale_by_the_poise_threshold_in_percent() {
        let rate = BuildupRate {
            scale: 0.58,
            threshold: 200.0,
            increased: 50.0,
            more: 2.0,
        };
        let want: f64 = 0.58 / 200.0 * 1.5 * 2.0 * 100.0;
        assert_eq!(rate.per_damage().to_bits(), want.to_bits());
    }

    #[test]
    fn ailment_duration_scales_the_base_by_increase_more_and_debuff() {
        assert_eq!(ailment_duration(2.0, 50.0, 2.0, 0.5), 3.0);
    }

    #[test]
    fn chill_source_effect_floors_the_scaled_default_and_caps_it() {
        assert_eq!(chill_source_effect(30.0, 1.25, 50.0), 37.0);
        assert_eq!(chill_source_effect(30.0, 2.0, 50.0), 50.0);
    }

    #[test]
    fn stun_threshold_mod_has_diminishing_returns_only_above_75() {
        assert_eq!(stun_threshold_mod(0.0), 1.0);
        assert_eq!(stun_threshold_mod(-50.0), 1.5);
        assert_eq!(stun_threshold_mod(75.0), 0.25);
        assert_eq!(stun_threshold_mod(100.0), 0.125);
    }

    fn stun(increased_on_crit: f64, double_chance: f64) -> StunDuration {
        StunDuration {
            base: 0.5,
            increased: 50.0,
            increased_on_crit,
            more: 2.0,
            double_chance,
            recovery: 100.0,
        }
    }

    #[test]
    fn stun_duration_weights_the_crit_increase_by_the_crit_chance() {
        assert_eq!(stun(0.0, 0.0).average(50.0), 0.75);
        assert_eq!(stun(100.0, 0.0).average(0.0), 0.75);
        assert_eq!(stun(100.0, 0.0).average(50.0), 1.0);
        assert_eq!(stun(100.0, 0.0).average(100.0), 1.25);
    }

    #[test]
    fn stun_duration_doubles_by_a_chance_capped_at_100() {
        assert_eq!(stun(0.0, 50.0).average(0.0), 1.125);
        assert_eq!(stun(0.0, 150.0).average(0.0), 1.5);
    }
}
