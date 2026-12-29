//! Skill durations and cooldowns, rounded up to the server tick as the game applies them
//! (design note 0010 §1, `offence.skill_data`).

// Behaviour reference: Modules/CalcOffence.lua calcSkillCooldown (lines 414-438), calcs.offence
// § Skill duration (lines 2145-2294) @ 868135ae

use super::pob_math::lua;

/// The cooldown floor PoB applies to a skill with its own cooldown when Temporalis changes it.
const TEMPORALIS_FLOOR: f64 = 0.1;

/// `seconds` rounded up to a whole number of server ticks at `tick_rate` ticks per second:
/// `ceil(seconds × tick_rate) / tick_rate`.
///
/// ```
/// use tc_core::calc::skill_time::round_up_to_tick;
///
/// assert_eq!(round_up_to_tick(6.0, 1.0 / 0.033), 6.006);
/// ```
#[must_use]
pub fn round_up_to_tick(seconds: f64, tick_rate: f64) -> f64 {
    lua::ceil(seconds * tick_rate) / tick_rate
}

/// A duration before rounding: its base, its modifier and, for a debuff, how much slower or
/// faster it expires on the enemy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Duration {
    /// The base duration in seconds.
    pub base: f64,
    /// The duration modifier, `calcLib.mod` of the duration mods; negative counts as 0.
    pub modifier: f64,
    /// The debuff expiration multiplier, for a duration that is a debuff on the enemy.
    pub debuff: Option<f64>,
}

impl Duration {
    /// The duration in seconds, `base × max(modifier, 0) × debuff`, multiplied left to right and
    /// rounded up to the server tick.
    #[must_use]
    pub fn ticks(self, tick_rate: f64) -> f64 {
        round_up_to_tick(self.seconds(), tick_rate)
    }

    /// The duration in seconds before rounding, `base × max(modifier, 0) × debuff`, multiplied
    /// left to right: `calcSkillDuration`.
    #[must_use]
    pub fn seconds(self) -> f64 {
        let mut seconds = self.base * lua::max(self.modifier, 0.0);
        if let Some(debuff) = self.debuff {
            seconds *= debuff;
        }
        seconds
    }
}

/// What a skill's cooldown is calculated from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CooldownInputs {
    /// The skill's own cooldown (`skillData.cooldown`), if it has one.
    pub own: Option<f64>,
    /// The BASE sum of `CooldownRecovery`: cooldown added by mods.
    pub added: f64,
    /// The BASE sum of `CooldownRecoveryFromTemporalis`.
    pub temporalis: f64,
    /// The OVERRIDE of `CooldownRecovery`, if any.
    pub overridden: Option<f64>,
    /// The cooldown recovery modifier, `calcLib.mod` of `CooldownRecovery`.
    pub recovery: f64,
    /// Whether the skill stores more than one use, so the game keeps its cooldown off the tick.
    pub stored_uses: StoredUses,
}

/// Whether a skill stores more than one use of its cooldown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StoredUses {
    /// One use: the cooldown is rounded up to the server tick.
    Single,
    /// More than one use: the cooldown is not rounded.
    Several,
}

/// A skill's cooldown and whether it was rounded to the server tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cooldown {
    /// The cooldown in seconds.
    pub seconds: f64,
    /// Whether it was rounded up to the server tick.
    pub rounded: bool,
}

impl CooldownInputs {
    /// The cooldown: the override, else the base (own cooldown, added cooldown and, with an own
    /// cooldown, Temporalis) over the recovery modifier clamped at 0; at least 0.1 seconds when
    /// Temporalis changes an own cooldown; rounded up to the server tick unless the skill stores
    /// several uses.
    ///
    /// ```
    /// use tc_core::calc::skill_time::{CooldownInputs, StoredUses};
    ///
    /// let inputs = CooldownInputs {
    ///     own: Some(4.0),
    ///     added: 0.0,
    ///     temporalis: 0.0,
    ///     overridden: None,
    ///     recovery: 1.3,
    ///     stored_uses: StoredUses::Single,
    /// };
    /// assert_eq!(inputs.cooldown(1.0 / 0.033).seconds, 3.1020000000000003);
    /// ```
    #[must_use]
    pub fn cooldown(self, tick_rate: f64) -> Cooldown {
        let mut base = self.own.unwrap_or(0.0) + self.added;
        if self.own.is_some() {
            base += self.temporalis;
        }
        let mut seconds = self
            .overridden
            .unwrap_or_else(|| base / lua::max(0.0, self.recovery));
        if self.own.is_some() && self.temporalis != 0.0 {
            seconds = lua::max(seconds, TEMPORALIS_FLOOR);
        }
        match self.stored_uses {
            StoredUses::Several => Cooldown {
                seconds,
                rounded: false,
            },
            StoredUses::Single => Cooldown {
                seconds: round_up_to_tick(seconds, tick_rate),
                rounded: true,
            },
        }
    }
}

/// The share of time a duration of `duration` seconds is up for a cooldown of `cooldown`
/// seconds, at most 1: `duration / cooldown`, or with no cooldown recovery during the duration,
/// `duration / (cooldown + duration)`.
#[must_use]
pub fn uptime(duration: f64, cooldown: f64, recovery: Recovery) -> f64 {
    let uptime = match recovery {
        Recovery::DuringDuration => duration / cooldown,
        Recovery::AfterDuration => duration / (cooldown + duration),
    };
    lua::min(uptime, 1.0)
}

/// When a skill's cooldown recovers relative to its duration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Recovery {
    /// The cooldown recovers while the duration runs.
    DuringDuration,
    /// The cooldown recovers only after the duration ends (`NoCooldownRecoveryInDuration`).
    AfterDuration,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `data.misc.ServerTickRate` as the committed data holds it.
    const TICK_RATE: f64 = 30.303_030_303_030_3;

    fn inputs(own: Option<f64>) -> CooldownInputs {
        CooldownInputs {
            own,
            added: 0.0,
            temporalis: 0.0,
            overridden: None,
            recovery: 1.0,
            stored_uses: StoredUses::Single,
        }
    }

    #[test]
    fn round_up_to_tick_takes_the_next_whole_tick() {
        assert_eq!(round_up_to_tick(0.0, TICK_RATE), 0.0);
        assert_eq!(round_up_to_tick(1.0, TICK_RATE), 1.023_000_000_000_000_1);
        assert_eq!(round_up_to_tick(0.033, TICK_RATE), 0.033);
    }

    #[test]
    fn duration_clamps_a_negative_modifier_and_applies_the_debuff_before_rounding() {
        let duration = Duration {
            base: 12.0,
            modifier: 0.5,
            debuff: None,
        };
        assert_eq!(duration.ticks(TICK_RATE), 6.006);
        let negative = Duration {
            modifier: -1.0,
            ..duration
        };
        assert_eq!(negative.ticks(TICK_RATE), 0.0);
        let debuff = Duration {
            debuff: Some(0.5),
            ..duration
        };
        assert_eq!(debuff.ticks(TICK_RATE), 3.003);
    }

    #[test]
    fn added_cooldown_without_an_own_cooldown_ignores_temporalis() {
        let cooldown = CooldownInputs {
            added: 10.0,
            temporalis: -5.0,
            ..inputs(None)
        };
        assert_eq!(
            cooldown.cooldown(TICK_RATE),
            Cooldown {
                seconds: 10.032,
                rounded: true
            }
        );
    }

    #[test]
    fn temporalis_shortens_an_own_cooldown_down_to_a_tenth_of_a_second() {
        let cooldown = CooldownInputs {
            temporalis: -0.5,
            ..inputs(Some(1.05))
        };
        assert_eq!(cooldown.cooldown(TICK_RATE).seconds, 0.561);
        let floored = CooldownInputs {
            temporalis: -1.0,
            ..inputs(Some(1.05))
        };
        assert_eq!(floored.cooldown(TICK_RATE).seconds, 0.132);
    }

    #[test]
    fn several_stored_uses_keep_the_cooldown_off_the_tick() {
        let cooldown = CooldownInputs {
            recovery: 1.3,
            stored_uses: StoredUses::Several,
            ..inputs(Some(4.0))
        };
        assert_eq!(
            cooldown.cooldown(TICK_RATE),
            Cooldown {
                seconds: 4.0 / 1.3,
                rounded: false
            }
        );
    }

    #[test]
    fn override_replaces_the_base_and_recovery_and_a_negative_recovery_divides_by_zero() {
        let overridden = CooldownInputs {
            overridden: Some(2.0),
            recovery: 0.0,
            ..inputs(Some(4.0))
        };
        assert_eq!(
            overridden.cooldown(TICK_RATE).seconds,
            2.013_000_000_000_000_3
        );
        let negative = CooldownInputs {
            recovery: -1.0,
            ..inputs(Some(4.0))
        };
        assert_eq!(negative.cooldown(TICK_RATE).seconds, f64::INFINITY);
    }

    #[test]
    fn uptime_is_capped_at_one_and_waits_for_the_duration_without_recovery() {
        assert_eq!(uptime(6.006, 10.0, Recovery::DuringDuration), 0.6006);
        assert_eq!(uptime(12.0, 10.0, Recovery::DuringDuration), 1.0);
        assert_eq!(uptime(5.0, 5.0, Recovery::AfterDuration), 0.5);
    }

    /// The offence.exit outputs of the main pass: thunderstorm (`port-skills-thunderstorm-added-
    /// cooldown-sorceress-l50`, durations 12 and 2 at `DurationMod` 0.5, 10 s of added cooldown
    /// on a skill storing two uses), Flame Breath (`port-skills-flame-breath-attack-speed-druid-l50`,
    /// own cooldown 6, one use) and the minion fixtures' durations at modifier 1.
    #[test]
    fn durations_cooldowns_and_uptimes_match_the_offence_goldens() {
        let duration = |base, modifier| Duration {
            base,
            modifier,
            debuff: None,
        };
        let primary = duration(12.0, 0.5).ticks(TICK_RATE);
        let secondary = duration(2.0, 0.5).ticks(TICK_RATE);
        assert_eq!(primary, 6.006);
        assert_eq!(secondary, 1.023_000_000_000_000_1);
        assert_eq!(duration(20.0, 1.0).ticks(TICK_RATE), 20.031_000_000_000_002);
        assert_eq!(duration(2.0, 1.0).ticks(TICK_RATE), 2.013_000_000_000_000_3);
        assert_eq!(duration(25.0, 1.0).ticks(TICK_RATE), 25.014_000_000_000_003);
        let thunderstorm = CooldownInputs {
            added: 10.0,
            stored_uses: StoredUses::Several,
            ..inputs(None)
        };
        let cooldown = thunderstorm.cooldown(TICK_RATE).seconds;
        assert_eq!(cooldown, 10.0);
        assert_eq!(inputs(Some(6.0)).cooldown(TICK_RATE).seconds, 6.006);
        let uptime = |duration| super::uptime(duration, cooldown, Recovery::DuringDuration) * 100.0;
        assert_eq!(uptime(primary), 60.06);
        assert_eq!(uptime(secondary), 10.230_000_000_000_002);
    }
}
