//! The placement speed and life of totems (design note 0034 §2, `offence.skill_data`).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § totems (lines 2069-2111)
// @ 868135ae

use super::pob_math::helpers::round;
use super::pob_math::lua;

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
