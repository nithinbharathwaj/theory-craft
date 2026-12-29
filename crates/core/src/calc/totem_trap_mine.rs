//! The throwing speed and cooldown of traps, the laying speed of mines, and the placement speed
//! and life of totems (design note 0034 §2, `offence.skill_data`).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § traps (lines 1892-1937), mines
// (lines 2001-2023), totems (lines 2069-2111) @ 868135ae

use super::pob_math::helpers::round;
use super::pob_math::lua;
use super::skill_time::round_up_to_tick;

/// Traps thrown or mines laid per second before the tick cap: `1 / base_time`, over the
/// skill's time modifier when it is above 0, times the speed modifier and the action speed.
#[must_use]
pub fn throwing_speed(
    base_time: f64,
    time_modifier: f64,
    speed_modifier: f64,
    action_speed: f64,
) -> f64 {
    let mut speed = 1.0 / base_time;
    if time_modifier > 0.0 {
        speed *= 1.0 / time_modifier;
    }
    speed * speed_modifier * action_speed
}

/// A mine's laying speed with `count` mines thrown at once: 10% more time for each additional
/// mine from a count of 1.
#[must_use]
pub fn mine_laying_speed(speed: f64, count: f64) -> f64 {
    if count >= 1.0 {
        speed / (1.0 + (count - 1.0) * 0.1)
    } else {
        speed
    }
}

/// A trap's own cooldown: its base plus Temporalis over the cooldown recovery modifier, at
/// least 0.1 seconds with Temporalis, rounded up to the server tick.
#[must_use]
pub fn trap_cooldown(base: f64, temporalis: f64, recovery: f64, tick_rate: f64) -> f64 {
    let mut cooldown = (base + temporalis) / recovery;
    if temporalis != 0.0 {
        cooldown = lua::max(cooldown, 0.1);
    }
    round_up_to_tick(cooldown, tick_rate)
}

/// Totems placed per second: `1 / base_time`, times the placement speed modifier and the action
/// speed modifier, in that order.
#[must_use]
pub fn totem_placement_speed(base_time: f64, speed_modifier: f64, action_speed: f64) -> f64 {
    1.0 / base_time * speed_modifier * action_speed
}

/// A totem's life: the base life of a monster ally of its level times its type's multiplier,
/// floored, times the totem life modifier, rounded.
#[must_use]
pub fn totem_life(base_life: f64, type_multiplier: f64, modifier: f64) -> f64 {
    round(lua::floor(base_life * type_multiplier) * modifier)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throwing_speed_divides_by_a_positive_time_modifier_only() {
        assert_eq!(throwing_speed(0.6, 0.5, 1.2, 1.0), 1.0 / 0.6 * 2.0 * 1.2);
        assert_eq!(throwing_speed(0.6, 0.0, 1.2, 0.5), 1.0 / 0.6 * 1.2 * 0.5);
    }

    #[test]
    fn mine_laying_speed_slows_by_a_tenth_per_additional_mine() {
        assert_eq!(mine_laying_speed(2.0, 3.0), 2.0 / 1.2);
        assert_eq!(mine_laying_speed(2.0, 1.0), 2.0);
        assert_eq!(mine_laying_speed(2.0, 0.5), 2.0);
    }

    #[test]
    fn trap_cooldown_floors_at_a_tenth_with_temporalis_and_rounds_up_to_the_tick() {
        let tick = 1.0 / 0.033;
        assert_eq!(trap_cooldown(4.0, 0.0, 1.3, tick), 3.1020000000000003);
        assert_eq!(
            trap_cooldown(0.2, -0.15, 1.0, tick),
            round_up_to_tick(0.1, tick)
        );
        assert_eq!(
            trap_cooldown(0.05, 0.0, 1.0, tick),
            round_up_to_tick(0.05, tick)
        );
    }

    #[test]
    fn totem_placement_speed_is_the_inverse_time_scaled_by_speed_then_action() {
        assert_eq!(totem_placement_speed(0.6, 1.2, 1.0), 2.0);
        assert_eq!(totem_placement_speed(0.35, 1.0, 0.5), 1.0 / 0.35 * 0.5);
    }

    #[test]
    fn totem_life_floors_the_typed_base_before_the_modifier_and_rounds() {
        assert_eq!(totem_life(886.0, 1.0, 1.3), 1152.0);
        assert_eq!(totem_life(886.0, 0.65, 1.0), 575.0);
        assert_eq!(totem_life(101.0, 0.65, 1.1), 72.0);
    }
}
