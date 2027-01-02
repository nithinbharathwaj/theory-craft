//! How often a skill is used and hits: base time, attack and cast speed with their caps, crossbow
//! reloads, hit time and sustainable Trauma (design note 0010 §1, loop A and combine A).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § calculate attack/cast speed
// (lines 3079-3420) and combine hit chance and attack speed (lines 3434-3530); Modules/Data.lua
// data.misc.ServerTickRate (line 249) @ 60e8e7c4

use super::hands::Wielding;
use super::pob_math::helpers::round_to;
use super::pob_math::lua;
use super::scaler::Scaler;

/// The most actions per second the server resolves, PoB's `data.misc.ServerTickRate`.
pub const SERVER_TICK_RATE: f64 = 1.0 / 0.033;

/// The time of one use before speed modifiers, PoB's `baseTime`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BaseTime {
    /// A weapon attack: one over the weapon's attack rate, plus the `Speed` base time.
    Weapon {
        /// The source's `AttackRate`; a missing rate counts as 1.
        attack_rate: Option<f64>,
        /// The skill's `attackSpeedMultiplier` plus its `attackSpeedFinal`, in percent, applied
        /// to a present rate and to the additional time.
        rate_multiplier: f64,
        /// The skill's `additionalAttackTime`, in seconds.
        additional_time: f64,
        /// The `Speed` base time added, in seconds.
        added: f64,
        /// The `SkillAttackTime` modifier, which scales the time when positive.
        skill_attack_time: f64,
    },
    /// An attack whose cast time replaces the weapon's rate (`castTimeOverridesAttackTime`).
    CastTimeOverride {
        /// The skill's cast time.
        cast_time: f64,
        /// The source's `AttackSpeedInc` percent.
        attack_speed_inc: f64,
    },
    /// A skill that is not an attack: its cast time plus the `Speed` base time.
    Cast {
        /// The cast time: the skill's `castTimeOverride`, else its cast time, else 1.
        cast_time: f64,
        /// The `Speed` base time added, in seconds.
        added: f64,
    },
}

impl BaseTime {
    /// The base time in seconds.
    #[must_use]
    pub fn seconds(self) -> f64 {
        match self {
            Self::Weapon {
                attack_rate,
                rate_multiplier,
                additional_time,
                added,
                skill_attack_time,
            } => {
                let factor = 1.0 + rate_multiplier / 100.0;
                let rate = match attack_rate {
                    Some(rate) if rate_multiplier != 0.0 => rate * factor,
                    Some(rate) => rate,
                    None => 1.0,
                };
                let time = 1.0 / rate + additional_time / factor + added;
                if skill_attack_time > 0.0 {
                    time * skill_attack_time
                } else {
                    time
                }
            }
            Self::CastTimeOverride {
                cast_time,
                attack_speed_inc,
            } => cast_time / (1.0 + attack_speed_inc / 100.0),
            Self::Cast { cast_time, added } => cast_time + added,
        }
    }
}

/// Uses per second from `base_time` seconds: the base time over the speed factor
/// `(1 + increased / 100) × more` rounded to two places, plus the `TotalAttackTime` and then the
/// `TotalCastTime` seconds, inverted.
///
/// ```
/// use tc_core::calc::scaler::Scaler;
/// use tc_core::calc::speed::use_rate;
///
/// // 15% increased and 10% more is 1.265, which rounds to 1.26.
/// assert_eq!(use_rate(1.2, Scaler::new(15.0, 1.1), 0.0, 0.0), 1.05);
/// ```
#[must_use]
pub fn use_rate(
    base_time: f64,
    speed: Scaler,
    total_attack_time: f64,
    total_cast_time: f64,
) -> f64 {
    1.0 / (base_time / round_to(speed.factor(), 2.0) + total_attack_time + total_cast_time)
}

/// The time between triggers of a skill with `trigger_time`, shortened by `cooldown_recovery`
/// percent and, where `linked` skills share the trigger, multiplied by their number.
#[must_use]
pub fn trigger_time(trigger_time: f64, cooldown_recovery: f64, linked: f64) -> f64 {
    let time = trigger_time / (1.0 + cooldown_recovery / 100.0);
    if linked > 0.0 { time * linked } else { time }
}

/// `speed` at most the `repeats` uses one `cooldown` allows per second.
#[must_use]
pub fn cooldown_capped(speed: f64, cooldown: f64, repeats: f64) -> f64 {
    lua::min(speed, 1.0 / cooldown * repeats)
}

/// `speed` at most [`SERVER_TICK_RATE`] uses of `repeats` each per second.
#[must_use]
pub fn tick_capped(speed: f64, repeats: f64) -> f64 {
    lua::min(speed, SERVER_TICK_RATE * repeats)
}

/// The time of one use at `speed`: its inverse, or 0 for a speed of 0.
#[must_use]
pub fn time_of(speed: f64) -> f64 {
    if speed == 0.0 { 0.0 } else { 1.0 / speed }
}

/// The channel time: `multiplier` stages at `stage_speed` per second, at least `minimum`.
#[must_use]
pub fn channel_time(multiplier: f64, stage_speed: f64, minimum: f64) -> f64 {
    lua::max(multiplier / stage_speed, minimum)
}

/// The fixed time between hits, from the skill's `hitTimeOverride` and its
/// `maxHitRatePerEnemy`, whichever is longer.
#[must_use]
pub fn hit_time_override(hit_time: Option<f64>, max_hit_rate: Option<f64>) -> Option<f64> {
    match (hit_time, max_hit_rate) {
        (Some(hit_time), Some(max_hit_rate)) if hit_time < max_hit_rate => Some(max_hit_rate),
        (Some(hit_time), _) => Some(hit_time),
        (None, max_hit_rate) => max_hit_rate,
    }
}

/// The time between hits of a skill that hits every `multiplier` uses of `time` seconds, at
/// least `minimum` (the minimum channel time of a channelled release).
#[must_use]
pub fn hit_time(time: f64, multiplier: f64, minimum: Option<f64>) -> f64 {
    let hit_time = time * multiplier;
    minimum.map_or(hit_time, |minimum| lua::max(hit_time, minimum))
}

/// What limits how often hits land, besides the hit time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HitLimit {
    /// Nothing.
    None,
    /// The server tick (an attack's combined hit speed).
    ServerTick,
    /// A cooldown that starts after the hits, in seconds.
    CooldownAfter(f64),
    /// A triggered skill's cooldown, which runs during the hits, in seconds.
    CooldownDuring(f64),
}

/// Hits per second at `hit_time` seconds between hits, under `limit`.
#[must_use]
pub fn hit_speed(hit_time: f64, limit: HitLimit) -> f64 {
    match limit {
        HitLimit::None => 1.0 / hit_time,
        HitLimit::ServerTick => lua::min(1.0 / hit_time, SERVER_TICK_RATE),
        HitLimit::CooldownAfter(cooldown) => 1.0 / (hit_time + cooldown),
        HitLimit::CooldownDuring(cooldown) => 1.0 / lua::max(hit_time, cooldown),
    }
}

/// The time between hits of a skill whose uses each leave one patch that hits when it detonates
/// after `detonation_time` seconds, with at most `limit` patches at once: the use time, at least
/// the detonation time over the limit.
#[must_use]
pub fn detonation_hit_time(time: f64, detonation_time: f64, limit: f64) -> f64 {
    lua::max(time, detonation_time / limit)
}

/// `speed` at most one use per full charge of `charge_time` seconds; no use without a charge
/// time.
#[must_use]
pub fn charge_capped(speed: f64, charge_time: Option<f64>) -> f64 {
    lua::min(speed, charge_time.map_or(0.0, |time| 1.0 / time))
}

/// A crossbow skill's bolts and reload.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossbow {
    /// Bolts per reload, the skill's `boltCount`.
    pub bolt_count: f64,
    /// The chance in percent to fire without using a bolt (`ChanceToNotConsumeAmmo`).
    pub ammo_saved: f64,
    /// The chance in percent to reload instantly (`InstantReloadChance`), before its 100% cap.
    pub instant_reload: f64,
    /// The reload time in seconds, the skill's `reloadTime`.
    pub reload_time: f64,
}

/// A crossbow skill's firing and reload cycle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrossbowCycle {
    /// Bolts per second while firing, PoB's `FiringRate`.
    pub firing_rate: f64,
    /// Bolts per reload, PoB's `BoltCount`.
    pub bolt_count: f64,
    /// Shots per reload, counting the bolts saved, PoB's `EffectiveBoltCount`; infinite when no
    /// bolt is ever used.
    pub effective_bolt_count: f64,
    /// The chance to fire without using a bolt, PoB's `ChanceToNotConsumeAmmo`.
    pub ammo_saved: f64,
    /// The chance to reload instantly, at most 100%, PoB's `ChanceToReloadInstantly`.
    pub instant_reload: f64,
    /// Seconds spent firing per reload, PoB's `TotalFiringTime`.
    pub total_firing_time: f64,
    /// Reloads per second, PoB's `ReloadRate`.
    pub reload_rate: f64,
    /// The reload time, PoB's `ReloadTime`.
    pub reload_time: f64,
    /// The reload time on average, counting instant reloads, PoB's `EffectiveReloadTime`.
    pub effective_reload_time: f64,
    /// Shots per second over whole cycles, PoB's `Speed`.
    pub speed: f64,
}

impl Crossbow {
    /// The cycle of firing at `firing_rate` bolts per second.
    #[must_use]
    pub fn cycle(self, firing_rate: f64) -> CrossbowCycle {
        let unlimited = self.ammo_saved >= 100.0;
        let effective_bolt_count = match (self.ammo_saved > 0.0, self.ammo_saved < 100.0) {
            (false, _) => self.bolt_count,
            (true, true) => self.bolt_count / (1.0 - (self.ammo_saved / 100.0)),
            (true, false) => f64::INFINITY,
        };
        let shots = if unlimited { 0.0 } else { effective_bolt_count };
        let total_firing_time = 1.0 / firing_rate * shots;
        let instant_reload = lua::min(self.instant_reload, 100.0);
        let effective_reload_time = self.reload_time * (1.0 - instant_reload / 100.0);
        let speed = if unlimited {
            firing_rate
        } else {
            1.0 / ((total_firing_time + effective_reload_time) / effective_bolt_count)
        };
        CrossbowCycle {
            firing_rate,
            bolt_count: self.bolt_count,
            effective_bolt_count,
            ammo_saved: self.ammo_saved,
            instant_reload,
            total_firing_time,
            reload_rate: 1.0 / self.reload_time,
            reload_time: self.reload_time,
            effective_reload_time,
            speed,
        }
    }
}

impl CrossbowCycle {
    /// The bolts reloaded on average in the last `seconds` seconds: none when a shot never uses
    /// a bolt, else the bolts of each cycle that fits.
    #[must_use]
    pub fn bolts_reloaded_over(self, seconds: f64) -> f64 {
        if self.ammo_saved >= 100.0 {
            0.0
        } else {
            self.bolt_count * seconds / (self.total_firing_time + self.effective_reload_time)
        }
    }
}

/// What the Trauma stacks an attack sustains depend on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trauma {
    /// The attack's base time in seconds.
    pub base_time: f64,
    /// The `Speed` more multiplier.
    pub more: f64,
    /// The `Speed` increased percentage, including what the configured stacks add.
    pub increased: f64,
    /// The action speed modifier, PoB's `ActionSpeedMod`.
    pub action_speed: f64,
    /// The increased attack speed percent per stack (`SpeedPerTrauma`).
    pub increased_per_stack: f64,
    /// The stacks set in the configuration (`Multiplier:TraumaStacks`).
    pub configured_stacks: f64,
    /// The extra Trauma percent per hit (`ExtraTrauma`), before its 100% cap.
    pub extra_per_hit: f64,
    /// A stack's duration in seconds.
    pub duration: f64,
    /// The chance to hit in percent.
    pub hit_chance: f64,
    /// Repeats per use.
    pub repeats: f64,
}

impl Trauma {
    /// The stacks the attack sustains, PoB's `Multiplier:SustainableTraumaStacks`: the steady
    /// state where stacks gained per second, sped up by the stacks themselves, equal those
    /// expiring; at most what one hit per server tick sustains; halved when both hands attack.
    #[must_use]
    pub fn sustainable(self, wielding: Wielding) -> f64 {
        let rate_cap = SERVER_TICK_RATE * self.repeats;
        let per_hit = 1.0 + lua::min(self.extra_per_hit, 100.0) / 100.0;
        let increased = self.increased - self.increased_per_stack * self.configured_stacks;
        let speed = 1.0 / self.base_time * self.action_speed * self.more;
        let increased_cap = (rate_cap - speed * (1.0 + increased / 100.0)) / speed * 100.0;
        let rate = per_hit * (self.hit_chance / 100.0) * speed / self.repeats;
        let mut stacks = rate * (1.0 + increased / 100.0)
            / (1.0 / self.duration - rate * self.increased_per_stack / 100.0);
        if stacks < 0.0 || self.increased_per_stack * stacks > increased_cap {
            stacks = per_hit * (self.hit_chance / 100.0) * rate_cap / self.repeats * self.duration;
        }
        match wielding {
            Wielding::Single => stacks,
            Wielding::Dual | Wielding::DualCombined => stacks / 2.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::hands::{Combine, PerHand};
    use super::*;

    fn bits(value: f64) -> u64 {
        value.to_bits()
    }

    const fn weapon(attack_rate: f64) -> BaseTime {
        BaseTime::Weapon {
            attack_rate: Some(attack_rate),
            rate_multiplier: 0.0,
            additional_time: 0.0,
            added: 0.0,
            skill_attack_time: 1.0,
        }
    }

    #[test]
    fn integrated_efficiency_speed_golden_attacks_at_2_6865() {
        // port-attacks-integrated-efficiency-speed-mercenary-l50: a Razor Quarterstaff (1.35)
        // with 99% increased skill speed.
        let base = weapon(1.35).seconds();
        let speed = use_rate(base, Scaler::new(99.0, 1.0), 0.0, 0.0);
        assert_eq!(bits(speed), bits(2.6865));
        assert_eq!(bits(time_of(speed)), bits(0.372_231_528_010_422_5));
    }

    #[test]
    fn dual_wield_maces_golden_speeds_combine_by_harmonic_mean() {
        // pass-dual-wield-maces-warrior-l50: a Wooden Club (1.45) and a Jade Club (1.4).
        let main = use_rate(weapon(1.45).seconds(), Scaler::new(0.0, 1.0), 0.0, 0.0);
        let off = use_rate(weapon(1.4).seconds(), Scaler::new(0.0, 1.0), 0.0, 0.0);
        assert_eq!(bits(main), bits(1.45));
        assert_eq!(bits(time_of(main)), bits(0.689_655_172_413_793_1));
        assert_eq!(bits(off), bits(1.4));
        let hands = PerHand {
            main_hand: Some(main),
            off_hand: Some(off),
        };
        let speed = Combine::HarmonicMean.apply(hands, Wielding::Dual).unwrap();
        assert_eq!(bits(speed), bits(1.424_561_403_508_771_7));
        assert_eq!(bits(time_of(speed)), bits(0.701_970_443_349_753_8));
    }

    #[test]
    fn spell_golden_casts_from_its_cast_time() {
        // proj-two-skill-sorceress-l50: a 1.2 s cast with no speed modifiers.
        let base = BaseTime::Cast {
            cast_time: 1.2,
            added: 0.0,
        };
        let speed = use_rate(base.seconds(), Scaler::new(0.0, 1.0), 0.0, 0.0);
        assert_eq!(bits(speed), bits(0.833_333_333_333_333_4));
        assert_eq!(bits(time_of(speed)), bits(1.2));
    }

    #[test]
    fn speed_factor_rounds_to_two_places_before_dividing() {
        // (1 + 0.15) · 1.1 is 1.265, held as 1.26499...: it rounds to 1.26, not 1.27.
        let speed = use_rate(1.2, Scaler::new(15.0, 1.1), 0.0, 0.0);
        assert_eq!(bits(speed), bits(1.05));
        assert_ne!(bits(speed), bits(1.0 / (1.2 / ((1.0 + 0.15) * 1.1))));
    }

    #[test]
    fn total_times_add_after_the_scaled_base_time() {
        let speed = use_rate(1.0, Scaler::new(100.0, 1.0), 0.25, 0.25);
        assert_eq!(speed, 1.0);
    }

    #[test]
    fn weapon_base_time_defaults_the_rate_and_scales_by_skill_attack_time() {
        let missing = BaseTime::Weapon {
            attack_rate: None,
            rate_multiplier: 50.0,
            additional_time: 0.0,
            added: 0.5,
            skill_attack_time: 0.0,
        };
        assert_eq!(missing.seconds(), 1.5);
        let multiplied = BaseTime::Weapon {
            attack_rate: Some(1.0),
            rate_multiplier: 25.0,
            additional_time: 0.0,
            added: 0.2,
            skill_attack_time: 2.0,
        };
        assert_eq!(bits(multiplied.seconds()), bits(2.0));
        let overridden = BaseTime::CastTimeOverride {
            cast_time: 1.0,
            attack_speed_inc: 25.0,
        };
        assert_eq!(overridden.seconds(), 0.8);
    }

    #[test]
    fn weapon_base_time_adds_the_additional_time_sped_up_by_the_multiplier() {
        // 100% faster: 1 / (2 × 2) for the weapon plus 0.5 / 2 for the skill.
        let base = BaseTime::Weapon {
            attack_rate: Some(2.0),
            rate_multiplier: 100.0,
            additional_time: 0.5,
            added: 0.0,
            skill_attack_time: 0.0,
        };
        assert_eq!(base.seconds(), 0.5);
        let missing_rate = BaseTime::Weapon {
            attack_rate: None,
            rate_multiplier: 100.0,
            additional_time: 0.5,
            added: 0.0,
            skill_attack_time: 0.0,
        };
        assert_eq!(missing_rate.seconds(), 1.25);
    }

    #[test]
    fn detonation_limits_the_hit_time_to_the_detonation_time_over_the_limit() {
        assert_eq!(detonation_hit_time(0.5, 4.0, 2.0), 2.0);
        assert_eq!(detonation_hit_time(3.0, 4.0, 2.0), 3.0);
    }

    #[test]
    fn charge_time_caps_the_speed_and_no_charge_time_stops_it() {
        assert_eq!(charge_capped(2.0, Some(4.0)), 0.25);
        assert_eq!(charge_capped(0.1, Some(4.0)), 0.1);
        assert_eq!(charge_capped(2.0, None), 0.0);
    }

    #[test]
    fn trigger_time_shortens_by_cooldown_recovery_and_multiplies_by_linked_skills() {
        assert_eq!(trigger_time(0.5, 25.0, 0.0), 0.4);
        assert_eq!(trigger_time(0.5, 25.0, 3.0), 1.2000000000000002);
    }

    #[test]
    fn cooldown_golden_caps_speed_and_sets_the_time() {
        // port-skills-flame-breath-attack-speed-druid-l50: 19.2 uses per second, a 6.006 s
        // cooldown.
        let speed = cooldown_capped(19.2, 6.006, 1.0);
        assert_eq!(bits(speed), bits(0.166_500_166_500_166_5));
        assert_eq!(bits(time_of(speed)), bits(6.006));
        // port-skills-thunderstorm-added-cooldown-sorceress-l50: a 0.9 s cast, a 10 s cooldown.
        let speed = cooldown_capped(1.0 / 0.9, 10.0, 1.0);
        assert_eq!(bits(speed), bits(0.1));
        assert_eq!(time_of(speed), 10.0);
        assert_eq!(cooldown_capped(0.5, 1.0, 2.0), 0.5);
    }

    #[test]
    fn server_tick_caps_speed_per_repeat() {
        assert_eq!(bits(SERVER_TICK_RATE), bits(30.303_030_303_030_3));
        assert_eq!(tick_capped(50.0, 1.0), SERVER_TICK_RATE);
        assert_eq!(tick_capped(50.0, 2.0), 50.0);
        assert_eq!(time_of(0.0), 0.0);
    }

    #[test]
    fn channel_time_is_stages_over_speed_at_least_the_minimum() {
        assert_eq!(channel_time(3.0, 2.0, 0.0), 1.5);
        assert_eq!(channel_time(3.0, 2.0, 2.0), 2.0);
    }

    #[test]
    fn hit_time_override_takes_the_longer_of_the_override_and_max_hit_rate() {
        assert_eq!(hit_time_override(None, None), None);
        assert_eq!(hit_time_override(Some(0.5), None), Some(0.5));
        assert_eq!(hit_time_override(None, Some(0.3)), Some(0.3));
        assert_eq!(hit_time_override(Some(0.2), Some(0.3)), Some(0.3));
        assert_eq!(hit_time_override(Some(0.5), Some(0.3)), Some(0.5));
    }

    #[test]
    fn hit_speed_follows_the_hit_time_and_its_limit() {
        // port-skills-thunderstorm-added-cooldown-sorceress-l50: a 0.5 s hit time.
        assert_eq!(hit_speed(0.5, HitLimit::None), 2.0);
        assert_eq!(hit_speed(0.01, HitLimit::ServerTick), SERVER_TICK_RATE);
        assert_eq!(hit_speed(0.5, HitLimit::CooldownAfter(1.5)), 0.5);
        assert_eq!(hit_speed(0.5, HitLimit::CooldownDuring(4.0)), 0.25);
        assert_eq!(hit_speed(5.0, HitLimit::CooldownDuring(4.0)), 0.2);
        assert_eq!(hit_time(0.8, 2.5, None), 2.0);
        assert_eq!(hit_time(0.8, 2.5, Some(3.0)), 3.0);
    }

    #[test]
    fn crossbow_cycle_spreads_the_reload_over_the_effective_bolts() {
        let crossbow = Crossbow {
            bolt_count: 4.0,
            ammo_saved: 50.0,
            instant_reload: 150.0,
            reload_time: 0.8,
        };
        let cycle = crossbow.cycle(2.0);
        assert_eq!(cycle.effective_bolt_count, 8.0);
        assert_eq!(cycle.total_firing_time, 4.0);
        assert_eq!(cycle.instant_reload, 100.0);
        assert_eq!(cycle.effective_reload_time, 0.0);
        assert_eq!(cycle.speed, 2.0);
        assert_eq!(cycle.reload_rate, 1.25);
        assert_eq!(cycle.bolts_reloaded_over(6.0), 6.0);

        let plain = Crossbow {
            ammo_saved: 0.0,
            instant_reload: 0.0,
            ..crossbow
        }
        .cycle(2.0);
        assert_eq!(plain.effective_bolt_count, 4.0);
        assert_eq!(plain.speed, 1.0 / (2.8 / 4.0));
        assert_eq!(plain.bolts_reloaded_over(8.0), 4.0 * 8.0 / 2.8);
    }

    #[test]
    fn crossbow_that_never_uses_a_bolt_fires_at_its_firing_rate() {
        let crossbow = Crossbow {
            bolt_count: 1.0,
            ammo_saved: 100.0,
            instant_reload: 0.0,
            reload_time: 1.0,
        };
        let cycle = crossbow.cycle(3.0);
        assert_eq!(cycle.effective_bolt_count, f64::INFINITY);
        assert_eq!(cycle.total_firing_time, 0.0);
        assert_eq!(cycle.speed, 3.0);
        assert_eq!(cycle.bolts_reloaded_over(4.0), 0.0);
        let over = Crossbow {
            ammo_saved: 120.0,
            ..crossbow
        }
        .cycle(3.0);
        assert_eq!(over.bolts_reloaded_over(6.0), 0.0);
    }

    const TRAUMA: Trauma = Trauma {
        base_time: 1.0,
        more: 1.0,
        increased: 0.0,
        action_speed: 1.0,
        increased_per_stack: 0.0,
        configured_stacks: 0.0,
        extra_per_hit: 0.0,
        duration: 4.0,
        hit_chance: 100.0,
        repeats: 1.0,
    };

    #[test]
    fn trauma_without_speed_per_stack_is_hits_per_second_times_duration() {
        assert_eq!(TRAUMA.sustainable(Wielding::Single), 4.0);
        assert_eq!(TRAUMA.sustainable(Wielding::Dual), 2.0);
        let extra = Trauma {
            extra_per_hit: 150.0,
            hit_chance: 50.0,
            ..TRAUMA
        };
        assert_eq!(extra.sustainable(Wielding::Single), 4.0);
    }

    #[test]
    fn trauma_speed_per_stack_compounds_and_ignores_the_configured_stacks() {
        let compounding = Trauma {
            increased: 30.0,
            increased_per_stack: 5.0,
            configured_stacks: 6.0,
            duration: 2.0,
            ..TRAUMA
        };
        // 1 / (1/2 - 5/100) = 2.22...: each stack speeds up the next.
        assert_eq!(
            bits(compounding.sustainable(Wielding::Single)),
            bits(1.0 / (1.0 / 2.0 - 1.0 * 5.0 / 100.0))
        );
    }

    #[test]
    fn trauma_past_the_tick_cap_falls_back_to_one_hit_per_tick() {
        let runaway = Trauma {
            increased_per_stack: 50.0,
            ..TRAUMA
        };
        let capped = SERVER_TICK_RATE * 4.0;
        assert_eq!(bits(runaway.sustainable(Wielding::Single)), bits(capped));
        assert_eq!(
            bits(runaway.sustainable(Wielding::DualCombined)),
            bits(capped / 2.0)
        );
    }
}
