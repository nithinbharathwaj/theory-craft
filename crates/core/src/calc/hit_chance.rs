//! Accuracy, the chance to hit an evasive enemy and the chance a hit is not blocked (design note
//! 0010 §1, loop A).

// Behaviour reference: Modules/CalcDefence.lua calcs.hitChance (lines 33-39);
// Modules/CalcOffence.lua calcs.offence § calculate hit chance (lines 2860-2981) @ 868135ae

use super::pob_math::helpers::{round, round_to};
use super::pob_math::lua;
use super::scaler::Scaler;

/// Whether a chance to hit stops at 100%.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HitChanceCap {
    /// At most 100%.
    Capped,
    /// Above 100% where accuracy allows ("Chance to hit with Attacks can exceed 100%").
    Uncapped,
}

/// Whether the enemy can evade the hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Evasion {
    /// Evasion applies.
    Evadable,
    /// The hit cannot be evaded.
    CannotBeEvaded,
}

/// PoB's `calcs.hitChance`: the chance in percent that `accuracy` hits a target with `evasion`,
/// rounded to a whole percent and at least 5.
///
/// ```
/// use tc_core::calc::hit_chance::{HitChanceCap, hit_chance};
///
/// assert_eq!(hit_chance(1175.0, 336.0, HitChanceCap::Capped), 61.0);
/// assert_eq!(hit_chance(0.0, 336.0, HitChanceCap::Uncapped), 125.0);
/// ```
#[must_use]
pub fn hit_chance(evasion: f64, accuracy: f64, cap: HitChanceCap) -> f64 {
    if accuracy < 0.0 {
        return 5.0;
    }
    let chance = round((accuracy * 1.25) / (accuracy + evasion * 0.3) * 100.0);
    match cap {
        HitChanceCap::Capped => lua::max(lua::min(chance, 100.0), 5.0),
        HitChanceCap::Uncapped => lua::max(chance, 5.0),
    }
}

/// An accuracy rating: `base × (1 + increased / 100) × more`, multiplied left to right, floored
/// and at least 0.
#[must_use]
pub fn accuracy_rating(base: f64, scaler: Scaler) -> f64 {
    lua::max(0.0, lua::floor(scaler.apply_left_to_right(base)))
}

/// The enemy's evasion rating as hit chance reads it: its scaled `Evasion`, rounded, at least 0.
#[must_use]
pub fn enemy_evasion(evasion: f64) -> f64 {
    lua::max(round(evasion), 0.0)
}

/// How accuracy falls off with the distance to the enemy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccuracyFalloff {
    penalty: f64,
}

impl AccuracyFalloff {
    /// The distance, in tenths of a metre, where the falloff starts.
    pub const START: f64 = 20.0;
    /// The distance, in tenths of a metre, where the falloff reaches its full penalty.
    pub const END: f64 = 90.0;

    /// The falloff with the full penalty `max_penalty` (PoB's `MaxAccuracyRangePenalty`) scaled
    /// by `penalty_mod` (the `AccuracyPenalty` modifiers) and floored to a whole percent.
    #[must_use]
    pub fn new(max_penalty: f64, penalty_mod: f64) -> Self {
        Self {
            penalty: lua::floor(max_penalty * penalty_mod),
        }
    }

    /// The accuracy multiplier at `distance` metres, PoB's `Multiplier:enemyDistance` over 10:
    /// 1 up to [`START`](Self::START), falling linearly to the full penalty at
    /// [`END`](Self::END) and no further.
    #[must_use]
    pub fn at_distance(self, distance: f64) -> f64 {
        let capped = lua::max(lua::min(distance * 10.0, Self::END), Self::START);
        1.0 - ((capped - Self::START) / (Self::END - Self::START)) * self.penalty / 100.0
    }
}

/// Accuracy after the distance multiplier `falloff`, floored.
#[must_use]
pub fn accuracy_at_distance(accuracy: f64, falloff: f64) -> f64 {
    lua::floor(accuracy * falloff)
}

/// An attack's chance to hit, before block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackHitChance {
    /// The chance at most 100%, PoB's `AccuracyHitChance`.
    pub capped: f64,
    /// The chance above 100% where the attack's chance can exceed it, PoB's
    /// `AccuracyHitChanceUncapped`; `None` where it cannot.
    pub uncapped: Option<f64>,
}

impl AttackHitChance {
    /// The chance to hit of an attack with `accuracy` (against the enemy, after distance)
    /// against `evasion`, scaled by `hit_chance_mod` (the `HitChance` modifiers).
    ///
    /// An attack that cannot be evaded has a capped chance of 100%; with `cap`
    /// [`Uncapped`](HitChanceCap::Uncapped) its uncapped chance still comes from `evasion`, and
    /// is never below the capped one.
    #[must_use]
    pub fn new(
        evasion: f64,
        accuracy: f64,
        hit_chance_mod: f64,
        evadable: Evasion,
        cap: HitChanceCap,
    ) -> Self {
        let capped = match evadable {
            Evasion::CannotBeEvaded => 100.0,
            Evasion::Evadable => {
                hit_chance(evasion, accuracy, HitChanceCap::Capped) * hit_chance_mod
            }
        };
        let uncapped = match cap {
            HitChanceCap::Capped => None,
            HitChanceCap::Uncapped => Some(lua::max(
                hit_chance(evasion, accuracy, HitChanceCap::Uncapped) * hit_chance_mod,
                capped,
            )),
        };
        Self { capped, uncapped }
    }

    /// The chance above 100%, rounded to two places, PoB's `Multiplier:ExcessHitChance`; `None`
    /// where there is none.
    #[must_use]
    pub fn excess(self) -> Option<f64> {
        let excess = self.uncapped? - 100.0;
        (excess > 0.0).then(|| round_to(excess, 2.0))
    }
}

/// The enemy's chance to block, from its `BlockChance` capped at 100%, less the hit's
/// `reduceEnemyBlock`, and at least 0.
#[must_use]
pub fn enemy_block_chance(block: f64, reduction: f64) -> f64 {
    lua::max(lua::min(block, 100.0) - reduction, 0.0)
}

/// The chance a hit lands: `accuracy_hit_chance` of those `block` percent the enemy does not
/// block.
#[must_use]
pub fn unblocked_hit_chance(accuracy_hit_chance: f64, block: f64) -> f64 {
    accuracy_hit_chance * (1.0 - block / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(value: f64) -> u64 {
        value.to_bits()
    }

    #[test]
    fn pass_dual_wield_maces_golden_hits_61_percent() {
        // pass-dual-wield-maces-warrior-l50: accuracy 336 at the configured 2 m against the
        // enemy's 1175 evasion; the raw chance is 61.002...
        let falloff = AccuracyFalloff::new(90.0, 1.0).at_distance(20.0 / 10.0);
        let accuracy = accuracy_at_distance(336.0, falloff);
        let chance = AttackHitChance::new(
            1175.0,
            accuracy,
            1.0,
            Evasion::Evadable,
            HitChanceCap::Capped,
        );
        assert_eq!(bits(accuracy), bits(336.0));
        assert_eq!(bits(chance.capped), bits(61.0));
        assert_eq!(chance.uncapped, None);
    }

    #[test]
    fn hit_chance_rounds_to_whole_percent_between_5_and_100() {
        assert_eq!(hit_chance(100.0, 100.0, HitChanceCap::Capped), 96.0);
        assert_eq!(hit_chance(0.0, 10.0, HitChanceCap::Capped), 100.0);
        assert_eq!(hit_chance(0.0, 10.0, HitChanceCap::Uncapped), 125.0);
        assert_eq!(hit_chance(1.0e9, 1.0, HitChanceCap::Uncapped), 5.0);
        assert_eq!(hit_chance(0.0, -1.0, HitChanceCap::Uncapped), 5.0);
        assert_eq!(hit_chance(1000.0, 600.0, HitChanceCap::Capped), 83.0);
        assert_eq!(hit_chance(3000.0, 1500.0, HitChanceCap::Capped), 78.0);
    }

    #[test]
    fn hit_chance_rounds_ties_up() {
        // 1 · 1.25 / (1 + 30 · 0.3) · 100 is 12.5 exactly.
        assert_eq!(hit_chance(30.0, 1.0, HitChanceCap::Uncapped), 13.0);
    }

    #[test]
    fn accuracy_floors_the_left_to_right_product_and_stops_at_zero() {
        // 10 · 2.25 · 1.2 is 27 exactly; 10 · (2.25 · 1.2) is 26.999999999999996.
        assert_eq!(accuracy_rating(10.0, Scaler::new(125.0, 1.2)), 27.0);
        assert_eq!(accuracy_rating(100.0, Scaler::new(15.0, 0.7)), 80.0);
        assert_eq!(accuracy_rating(100.0, Scaler::new(-150.0, 1.0)), 0.0);
    }

    #[test]
    fn falloff_is_linear_between_2_and_9_metres_with_a_floored_penalty() {
        let falloff = AccuracyFalloff::new(90.0, 1.0);
        assert_eq!(bits(falloff.at_distance(0.0)), bits(1.0));
        assert_eq!(bits(falloff.at_distance(2.0)), bits(1.0));
        assert_eq!(
            bits(falloff.at_distance(4.5)),
            bits(0.678_571_428_571_428_6)
        );
        assert_eq!(accuracy_at_distance(336.0, falloff.at_distance(4.5)), 228.0);
        assert_eq!(
            bits(falloff.at_distance(9.0)),
            bits(0.099_999_999_999_999_98)
        );
        assert_eq!(
            bits(falloff.at_distance(30.0)),
            bits(0.099_999_999_999_999_98)
        );
        // 90 · 0.505 is 45.45: the penalty is a whole 45%.
        let reduced = AccuracyFalloff::new(90.0, 0.505);
        assert_eq!(bits(reduced.at_distance(9.0)), bits(0.55));
    }

    #[test]
    fn evasion_rounds_and_is_never_negative() {
        assert_eq!(enemy_evasion(998.75), 999.0);
        assert_eq!(enemy_evasion(-12.0), 0.0);
    }

    #[test]
    fn an_attack_that_cannot_be_evaded_hits_100_and_keeps_its_uncapped_chance() {
        let chance = AttackHitChance::new(
            1175.0,
            336.0,
            1.0,
            Evasion::CannotBeEvaded,
            HitChanceCap::Uncapped,
        );
        assert_eq!(chance.capped, 100.0);
        assert_eq!(chance.uncapped, Some(100.0));
        assert_eq!(chance.excess(), None);
    }

    #[test]
    fn hit_chance_mod_scales_both_chances_and_excess_rounds_to_two_places() {
        let chance =
            AttackHitChance::new(0.0, 336.0, 1.1, Evasion::Evadable, HitChanceCap::Uncapped);
        assert_eq!(bits(chance.capped), bits(110.000_000_000_000_01));
        assert_eq!(bits(chance.uncapped.unwrap()), bits(137.5));
        assert_eq!(chance.excess(), Some(37.5));
        let low = AttackHitChance::new(
            1175.0,
            336.0,
            1.0,
            Evasion::Evadable,
            HitChanceCap::Uncapped,
        );
        assert_eq!(low.uncapped, Some(61.0));
        assert_eq!(low.excess(), None);
    }

    #[test]
    fn block_is_capped_at_100_reduced_and_scales_the_hit_chance() {
        assert_eq!(enemy_block_chance(130.0, 20.0), 80.0);
        assert_eq!(enemy_block_chance(15.0, 20.0), 0.0);
        assert_eq!(unblocked_hit_chance(61.0, 0.0), 61.0);
        assert_eq!(
            bits(unblocked_hit_chance(61.0, 30.0)),
            bits(42.699_999_999_999_996)
        );
    }
}
