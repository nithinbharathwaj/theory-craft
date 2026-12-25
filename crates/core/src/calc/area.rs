//! A skill's area of effect and radius, after the game client's integer rounding stages
//! (design note 0010 §1, `offence.skill_data`).

// Behaviour reference: Modules/CalcOffence.lua calcAreaMod, calcRadius (lines 233-254)
// @ 868135ae

use super::pob_math::helpers::round_symmetric;
use super::pob_math::lua;

/// The area of effect modifier from the increased factor and the more product that
/// `calcLib.mods` gives (`1 + INC / 100` and `More`), each rounded to a whole percent half away
/// from zero, multiplied, truncated toward zero and clamped at 0.
///
/// ```
/// use tc_core::calc::area::area_mod;
///
/// assert_eq!(area_mod(1.25, 1.1), 1.37);
/// assert_eq!(area_mod(1.0, -0.5), 0.0);
/// ```
#[must_use]
pub fn area_mod(increased: f64, more: f64) -> f64 {
    let base = round_symmetric(increased * 100.0);
    let multiplier = round_symmetric(lua::max(0.0, more) * 100.0);
    let percent = base * multiplier / 100.0;
    let percent = if percent >= 0.0 {
        lua::floor(percent)
    } else {
        lua::ceil(percent)
    };
    lua::max(0.0, percent) / 100.0
}

/// The radius of `base` scaled by `area_mod`: the square root of the area as a floored
/// percentage, then the final radius modifier `radius_mod` on that percentage, floored, then the
/// radius, floored.
///
/// ```
/// use tc_core::calc::area::radius;
///
/// assert_eq!(radius(23.0, 1.38, 1.0), 26.0);
/// assert_eq!(radius(10.0, 1.0, 1.5), 15.0);
/// ```
#[must_use]
pub fn radius(base: f64, area_mod: f64, radius_mod: f64) -> f64 {
    let percent = lua::floor(100.0 * lua::sqrt(area_mod));
    let percent = lua::floor(percent * radius_mod);
    lua::floor(base * percent / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_mod_rounds_each_factor_to_a_whole_percent_before_multiplying() {
        assert_eq!(area_mod(1.0, 1.0), 1.0);
        assert_eq!(area_mod(1.0051, 1.0), 1.01);
        assert_eq!(area_mod(1.0049, 1.0), 1.0);
        assert_eq!(area_mod(1.006, 1.006), 1.02);
        assert_eq!(area_mod(1.15, 1.15), 1.32);
    }

    #[test]
    fn area_mod_truncates_toward_zero_and_clamps_at_zero() {
        assert_eq!(area_mod(1.333, 1.0), 1.33);
        assert_eq!(area_mod(-0.5, 1.0), 0.0);
        assert_eq!(area_mod(1.0, 0.0), 0.0);
        assert_eq!(area_mod(1.0, -0.5), 0.0);
    }

    #[test]
    fn radius_floors_the_percentage_then_the_modified_percentage_then_the_radius() {
        assert_eq!(radius(23.0, 1.0, 1.0), 23.0);
        assert_eq!(radius(8.0, 0.5, 1.0), 5.0);
        assert_eq!(radius(20.0, 1.21, 1.0), 22.0);
        assert_eq!(radius(20.0, 1.2, 1.0), 21.0);
        assert_eq!(radius(20.0, 1.0, 1.019), 20.0);
        assert_eq!(radius(20.0, 1.0, 1.05), 21.0);
        assert_eq!(radius(23.0, 0.0, 1.0), 0.0);
    }

    /// `port-skills-contagion-cost-efficiency-witch-l50` (offence.exit, main pass): base radius
    /// 17 with `AreaOfEffectMod` 1.35 gives `AreaOfEffectRadius` 19; `port-skills-thunderstorm-
    /// added-cooldown-sorceress-l50`: radius 23 and secondary radius 8 at modifier 1 stay.
    #[test]
    fn radius_matches_the_offence_goldens() {
        assert_eq!(radius(17.0, 1.35, 1.0), 19.0);
        assert_eq!(radius(23.0, 1.0, 1.0), 23.0);
        assert_eq!(radius(8.0, 1.0, 1.0), 8.0);
    }
}
