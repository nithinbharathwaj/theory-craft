//! Damage reduction from armour against a hit (design note 0032 §3).

// Behaviour reference: Modules/CalcDefence.lua calcs.armourReductionF, calcs.armourReduction
// (lines 57-70) @ 868135ae

use super::pob_math::helpers::round;

/// PoB's `calcs.armourReduction`: the percent of a hit of `raw` damage that `armour` prevents, with
/// the game's armour ratio `ratio`, rounded; negative armour (broken armour) gives the negative of
/// its absolute value's reduction.
#[must_use]
pub fn armour_reduction(armour: f64, raw: f64, ratio: f64) -> f64 {
    round(armour_reduction_unrounded(armour, raw, ratio))
}

/// PoB's `calcs.armourReductionF`: [`armour_reduction`] before rounding.
#[must_use]
pub fn armour_reduction_unrounded(armour: f64, raw: f64, ratio: f64) -> f64 {
    if armour == 0.0 && raw == 0.0 {
        return 0.0;
    }
    let reduction = armour.abs() / (armour.abs() + raw * ratio) * 100.0;
    if armour < 0.0 { -reduction } else { reduction }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn armour_reduction_rounds_armour_over_armour_and_ratio_times_damage() {
        assert_eq!(armour_reduction(1000.0, 100.0, 10.0), 50.0);
        assert_eq!(armour_reduction(400.0, 6758.0, 10.0), 1.0);
        assert_eq!(
            armour_reduction(300.0, 100.0, 10.0),
            round(300.0 / 1300.0 * 100.0)
        );
    }

    #[test]
    fn armour_reduction_unrounded_keeps_the_fraction() {
        assert_eq!(
            armour_reduction_unrounded(300.0, 100.0, 10.0),
            300.0 / 1300.0 * 100.0
        );
        assert_eq!(
            armour_reduction_unrounded(-300.0, 100.0, 10.0),
            -(300.0 / 1300.0 * 100.0)
        );
    }

    #[test]
    fn armour_reduction_without_armour_or_damage_is_0_and_negative_armour_mirrors() {
        assert_eq!(armour_reduction(0.0, 0.0, 10.0), 0.0);
        assert_eq!(armour_reduction(0.0, 100.0, 10.0), 0.0);
        assert_eq!(armour_reduction(100.0, 0.0, 10.0), 100.0);
        assert_eq!(armour_reduction(-1000.0, 100.0, 10.0), -50.0);
    }
}
