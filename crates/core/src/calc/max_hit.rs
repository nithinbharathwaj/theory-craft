//! The largest hit of one damage type an actor survives (design note 0033 §4).

// Behaviour reference: Modules/CalcDefence.lua damageMitigationMultiplierForType,
// calcs.takenHitFromDamage (lines 426-459), calcs.buildDefenceEstimations § maximum hit taken
// (lines 3608-3810) @ 868135ae

use super::armour::armour_reduction_unrounded;
use super::damage::DamageTypeMap;
use super::hit_pools::Defender;
use super::pob_math::{helpers, lua};

/// What one damage type takes from a hit, and the hit pool behind it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Taker {
    /// `<type>TotalHitPool`, with the ward, aegis, guard and allies.
    pub hit_pool: f64,
    /// `<type>takenFlat`.
    pub flat: f64,
    /// `<type>AfterReductionTakenHitMulti`.
    pub taken_multi: f64,
    /// `<type>EffectiveAppliedArmour`.
    pub armour: f64,
    /// `<type>ResistTakenHitMulti`.
    pub resist_multi: f64,
    /// `<type>DamageReduction`.
    pub reduction: f64,
    /// The base damage reduction when hit, 0 under `SelfIgnoreBase<type>DamageReduction`.
    pub base_reduction: f64,
    /// `<type>EnemyOverwhelm`, 0 under `SelfIgnore<type>DamageReduction`.
    pub overwhelm: f64,
}

/// The game constants the maximum hit reads, and the Vaal Arctic Armour mitigation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constants {
    /// `ArmourRatio`.
    pub armour_ratio: f64,
    /// `maxHitSmoothingPasses`.
    pub smoothing_passes: f64,
    /// `VaalArcticArmourMitigation`.
    pub arctic_mitigation: f64,
}

/// A hit of one damage type against each type's taker.
#[derive(Clone, Copy, Debug)]
pub struct Hit<'a> {
    /// For each type, the percent of the hit taken as it.
    pub shares: DamageTypeMap<f64>,
    /// Each type's taker.
    pub takers: &'a DamageTypeMap<Taker>,
    /// The hit type's `DamageReductionMax`.
    pub max_reduction: f64,
    /// The hit type's `EnemyDamageMult`.
    pub enemy_damage_mult: f64,
}

impl Hit<'_> {
    /// The largest hit survived, after the enemy's damage multiplier, rounded; infinite when no
    /// type takes any of it.
    #[must_use]
    #[expect(clippy::float_cmp, reason = "PoB compares the share with 100 exactly")]
    pub fn maximum(&self, defender: &Defender, constants: Constants) -> f64 {
        let mut minimum = f64::INFINITY;
        let mut smoothing = false;
        for (kind, taker) in self.takers.iter() {
            let share = self.shares[kind];
            if share > 0.0 || taker.flat != 0.0 {
                minimum = lua::min(minimum, self.part(taker, share, constants));
                smoothing |= share > 0.0 && share != 100.0;
            }
        }
        if minimum == f64::INFINITY {
            minimum
        } else if smoothing {
            helpers::round(self.smooth(minimum, defender, constants) / self.enemy_damage_mult)
        } else {
            helpers::round(minimum / self.enemy_damage_mult)
        }
    }

    #[expect(clippy::float_cmp, reason = "PoB compares the share with 100 exactly")]
    fn part(&self, taker: &Taker, share: f64, constants: Constants) -> f64 {
        let multi = share / 100.0;
        let pool = taker.hit_pool;
        let taken_multi = taker.taken_multi * (1.0 - constants.arctic_mitigation);
        if multi <= 0.0 {
            let without = lua::max(taker.flat, 0.0) * taken_multi;
            return if without >= pool { 0.0 } else { f64::INFINITY };
        }
        if taker.armour == 0.0 && share == 100.0 {
            let reduction = taker.resist_multi * (1.0 - taker.reduction / 100.0);
            return lua::max(pool / multi / reduction - taker.flat, 0.0) / taken_multi;
        }
        let kept = 1.0 - taker.base_reduction / 100.0 + taker.overwhelm / 100.0;
        let raw_pool = (pool / taken_multi - taker.flat) / (multi * taker.resist_multi);
        let ratio = constants.armour_ratio;
        let a = ratio * multi * kept;
        let b = taker.armour * kept - taker.armour - raw_pool * ratio * multi;
        let c = -raw_pool * taker.armour;
        let raw = if a == 0.0 {
            f64::INFINITY
        } else {
            (lua::sqrt(lua::max(b * b - 4.0 * a * c, 0.0)) - b) / (2.0 * a)
        };
        let no_reduction = pool / multi / taker.resist_multi / taken_multi
            * (1.0 - taker.flat * taken_multi / pool);
        let max_reduction = no_reduction / (1.0 - (self.max_reduction - taker.overwhelm) / 100.0);
        lua::floor(lua::max(lua::min(raw, max_reduction), no_reduction))
    }

    fn smooth(&self, estimate: f64, defender: &Defender, constants: Constants) -> f64 {
        let mut incoming = estimate;
        let mut previous: Option<f64> = None;
        let mut pass = 1.0;
        while pass <= constants.smoothing_passes {
            let damage = self.taken(incoming, constants);
            let reduced = defender.reduce(defender.full_pools(), &damage);
            let overkill = reduced.overkill - reduced.hit_pool_remaining;
            let mut ratio: f64 = 0.0;
            for (kind, part) in damage.iter() {
                let pool = self.takers[kind].hit_pool;
                if part.is_some() && pool > 0.0 {
                    ratio = lua::max(ratio, (overkill + pool) / pool);
                }
            }
            if ratio <= 0.0 {
                ratio = 1.0;
            }
            let step = match previous {
                Some(previous) if previous != 0.0 && !previous.is_nan() => {
                    lua::min(lua::abs((overkill - previous) / previous), 2.0)
                }
                _ => 1.0,
            };
            let adjust = if step > 1.0 {
                -overkill / step
            } else if previous.is_some() {
                -overkill * step
            } else {
                0.0
            };
            previous = Some(overkill);
            incoming = (incoming + adjust) / lua::sqrt(ratio);
            if overkill < 1.0 && overkill > -1.0 {
                break;
            }
            pass += 1.0;
        }
        incoming
    }

    /// The damage each type takes from a hit of `raw` damage after every reduction, `None` for
    /// the types it does not reach (PoB's `calcs.takenHitFromDamage`).
    #[must_use]
    pub fn taken(&self, raw: f64, constants: Constants) -> DamageTypeMap<Option<f64>> {
        self.takers.map(|kind, taker| {
            let share = self.shares[kind];
            if share <= 0.0 && taker.flat == 0.0 {
                return None;
            }
            let converted = raw * share / 100.0;
            let mitigated = converted * self.mitigation(taker, converted, constants) + taker.flat;
            let reduced = helpers::round(lua::max(mitigated, 0.0) * taker.taken_multi)
                * (1.0 - constants.arctic_mitigation);
            (reduced > 0.0 || share > 0.0).then_some(reduced)
        })
    }

    fn mitigation(&self, taker: &Taker, damage: f64, constants: Constants) -> f64 {
        let armour = armour_reduction_unrounded(taker.armour, damage, constants.armour_ratio);
        let total = lua::min(self.max_reduction, armour + taker.base_reduction);
        let reduced = lua::max(lua::min(self.max_reduction, total - taker.overwhelm), 0.0);
        taker.resist_multi * (1.0 - reduced / 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::damage::DamageType;
    use crate::calc::hit_pools::tests::defender;

    const CONSTANTS: Constants = Constants {
        armour_ratio: 10.0,
        smoothing_passes: 8.0,
        arctic_mitigation: 0.0,
    };

    fn takers(pool: f64) -> DamageTypeMap<Taker> {
        DamageTypeMap::from_fn(|_| Taker {
            hit_pool: pool,
            taken_multi: 1.0,
            resist_multi: 1.0,
            ..Taker::default()
        })
    }

    fn hit<'a>(takers: &'a DamageTypeMap<Taker>, shares: &[(DamageType, f64)]) -> Hit<'a> {
        Hit {
            shares: DamageTypeMap::from_fn(|kind| {
                shares
                    .iter()
                    .find(|(of, _)| *of == kind)
                    .map_or(0.0, |(_, share)| *share)
            }),
            takers,
            max_reduction: 90.0,
            enemy_damage_mult: 1.0,
        }
    }

    #[test]
    fn maximum_without_armour_divides_the_pool_by_the_reductions_and_the_enemy_multiplier() {
        let mut takers = takers(1000.0);
        let defender = defender(1000.0);
        let mut physical = hit(&takers, &[(DamageType::Physical, 100.0)]);
        physical.enemy_damage_mult = 2.0;
        assert_eq!(physical.maximum(&defender, CONSTANTS), 500.0);
        takers[DamageType::Physical].resist_multi = 0.5;
        takers[DamageType::Physical].reduction = 50.0;
        let physical = hit(&takers, &[(DamageType::Physical, 100.0)]);
        assert_eq!(physical.maximum(&defender, CONSTANTS), 4000.0);
    }

    #[test]
    fn maximum_solves_the_armour_quadratic_within_the_damage_reduction_cap() {
        let mut takers = takers(1000.0);
        takers[DamageType::Physical].armour = 1000.0;
        let defender = defender(1000.0);
        let mut physical = hit(&takers, &[(DamageType::Physical, 100.0)]);
        let raw = (lua::sqrt(1e8 + 4e7) + 10_000.0) / 20.0;
        assert_eq!(physical.maximum(&defender, CONSTANTS), lua::floor(raw));
        physical.max_reduction = 5.0;
        assert_eq!(
            physical.maximum(&defender, CONSTANTS),
            lua::floor(1000.0 / 0.95)
        );
    }

    #[test]
    fn maximum_is_0_when_flat_damage_alone_fills_a_pool_and_infinite_without_damage() {
        let mut takers = takers(1000.0);
        takers[DamageType::Cold].flat = 50.0;
        takers[DamageType::Cold].hit_pool = 30.0;
        let defender = defender(1000.0);
        let fire = hit(&takers, &[(DamageType::Fire, 100.0)]);
        assert_eq!(fire.maximum(&defender, CONSTANTS), 0.0);
        takers[DamageType::Cold].hit_pool = 100.0;
        let fire = hit(&takers, &[(DamageType::Fire, 100.0)]);
        assert_eq!(fire.maximum(&defender, CONSTANTS), 1000.0);
        takers[DamageType::Cold].flat = 0.0;
        let none = hit(&takers, &[]);
        assert_eq!(none.maximum(&defender, CONSTANTS), f64::INFINITY);
    }

    #[test]
    fn maximum_of_a_split_hit_steps_the_estimate_by_the_overkill_against_the_pools() {
        let takers = takers(1000.0);
        let defender = defender(1000.0);
        let split = hit(
            &takers,
            &[(DamageType::Physical, 50.0), (DamageType::Cold, 50.0)],
        );
        let constants = Constants {
            smoothing_passes: 1.0,
            ..CONSTANTS
        };
        let estimate = 2000.0 / lua::sqrt(2.0);
        assert_eq!(
            split.maximum(&defender, constants),
            helpers::round(estimate)
        );
        let constants = Constants {
            smoothing_passes: 0.0,
            ..CONSTANTS
        };
        assert_eq!(split.maximum(&defender, constants), 2000.0);
    }

    #[test]
    fn taken_rounds_each_types_damage_before_vaal_arctic_armour() {
        let mut takers = takers(1000.0);
        takers[DamageType::Physical] = Taker {
            flat: 10.0,
            taken_multi: 1.5,
            resist_multi: 0.5,
            base_reduction: 20.0,
            ..takers[DamageType::Physical]
        };
        let physical = hit(&takers, &[(DamageType::Physical, 100.0)]);
        let constants = Constants {
            arctic_mitigation: 0.2,
            ..CONSTANTS
        };
        let taken = physical.taken(333.0, constants);
        assert_eq!(taken[DamageType::Physical], Some(215.0 * 0.8));
        assert_eq!(taken[DamageType::Cold], None);
    }
}
