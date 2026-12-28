//! Chances to avoid a hit taken: the enemy's chance to hit through evasion, the chance to deflect,
//! and how luck changes a chance.

// Behaviour reference: Modules/CalcDefence.lua calcs.monsterHitChance, calcs.deflectChance
// (lines 41-55), calcs.defence § Block (lines 1079-1097) @ 868135ae

use super::pob_math::helpers::round;
use super::pob_math::lua;

/// `chance` in percent rolled with luck `luck`: each lucky roll (`luck` above 0) keeps the better
/// of two rolls, `1 − (1 − p)²`; each unlucky roll (below 0) the worse, `p²`.
#[must_use]
pub fn with_luck(chance: f64, luck: i32) -> f64 {
    let mut chance = chance;
    for _ in 0..luck.unsigned_abs() {
        chance = if luck > 0 {
            let missed = 1.0 - chance / 100.0;
            (1.0 - missed * missed) * 100.0
        } else {
            chance / 100.0 * chance
        };
    }
    chance
}

/// PoB's `calcs.monsterHitChance`: the chance in percent that an enemy with `accuracy` hits a
/// target with `evasion`, rounded to a whole percent, between 5 and 100.
#[must_use]
pub fn monster_hit_chance(evasion: f64, accuracy: f64) -> f64 {
    if accuracy < 0.0 {
        return 5.0;
    }
    let chance = round((1.0 - (0.95 * evasion) / (evasion + 4.0 * accuracy)) * 100.0);
    lua::max(lua::min(chance, 100.0), 5.0)
}

/// PoB's `calcs.deflectChance`: the chance in percent that `deflection` deflects a hit with
/// `accuracy`, rounded to a whole percent, between 0 and `cap`; 0 below 1 deflection.
#[must_use]
pub fn deflect_chance(deflection: f64, accuracy: f64, cap: f64) -> f64 {
    if deflection < 1.0 {
        return 0.0;
    }
    let not_deflected = accuracy / (accuracy + deflection * 0.12) * 150.0 - 50.0;
    lua::max(lua::min(100.0 - round(not_deflected), cap), 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_luck_rolls_once_per_lucky_or_unlucky_step() {
        let cases: [(i32, f64); 5] = [(0, 50.0), (1, 75.0), (2, 93.75), (-1, 25.0), (-2, 6.25)];
        for (luck, want) in cases {
            assert_eq!(with_luck(50.0, luck).to_bits(), want.to_bits(), "{luck}");
        }
    }

    #[test]
    fn monster_hit_chance_rounds_and_stays_between_5_and_100() {
        assert_eq!(monster_hit_chance(607.0, 120.0), 47.0);
        assert_eq!(monster_hit_chance(0.0, 120.0), 100.0);
        assert_eq!(monster_hit_chance(1.0e9, 1.0), 5.0);
        assert_eq!(monster_hit_chance(100.0, -1.0), 5.0);
    }

    #[test]
    fn deflect_chance_needs_one_rating_and_stays_between_0_and_the_cap() {
        assert_eq!(deflect_chance(0.99, 100.0, 95.0), 0.0);
        assert_eq!(deflect_chance(368.52, 120.0, 95.0), 40.0);
        assert_eq!(deflect_chance(1.0e9, 1.0, 95.0), 95.0);
        assert_eq!(deflect_chance(1.0, 1.0e9, 95.0), 0.0);
    }
}
