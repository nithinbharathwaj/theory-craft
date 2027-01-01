//! Double and triple damage and culling for one offence pass (design note 0010 §1, stage
//! `offence.damage_effects`).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § double and triple damage, culling
// (lines 4199-4268) @ 868135ae

use super::pob_math::lua;

/// The mod sums the double and triple damage chances are built from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DamageChanceSums {
    /// `BASE` `TripleDamageChance`.
    pub triple: f64,
    /// `BASE` `TripleDamageChanceOnCrit`.
    pub triple_on_crit: f64,
    /// `BASE` `DoubleDamageChance`.
    pub double: f64,
    /// The enemy's `BASE` `SelfDoubleDamageChance`, zero outside effective mode.
    pub enemy_double: f64,
    /// `BASE` `DoubleDamageChanceOnCrit`.
    pub double_on_crit: f64,
}

/// Intimidating Cry's share of double damage, once the warcry has an uptime.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intimidating {
    /// Its uptime ratio, in percent, added to the chance.
    Uptime(f64),
    /// `Condition:WarcryMaxHit`: every hit deals double damage.
    MaxHit,
}

/// The double and triple damage of one pass, as PoB writes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageChances {
    /// `TripleDamageChanceOnCrit`.
    pub triple_on_crit: f64,
    /// `TripleDamageChance`.
    pub triple: f64,
    /// `TripleDamageEffect`.
    pub triple_effect: f64,
    /// `DoubleDamageChanceOnCrit`.
    pub double_on_crit: f64,
    /// `DoubleDamageChance`, after triple damage takes its share.
    pub double: f64,
    /// `DoubleDamageEffect`.
    pub double_effect: f64,
}

impl DamageChances {
    /// The chances of `sums` for a pass with crit chance `crit_chance`.
    #[must_use]
    pub fn new(
        sums: &DamageChanceSums,
        crit_chance: f64,
        intimidating: Option<Intimidating>,
    ) -> Self {
        let triple_on_crit = lua::min(sums.triple_on_crit, 100.0);
        let triple = lua::min(sums.triple, 100.0);
        let double_on_crit = lua::min(sums.double_on_crit, 100.0);
        let rolled = sums.double + sums.enemy_double + double_on_crit * crit_chance / 100.0;
        let mut double = lua::min(rolled, 100.0);
        match intimidating {
            Some(Intimidating::MaxHit) => double = 100.0,
            Some(Intimidating::Uptime(uptime)) => double = lua::min(double + uptime, 100.0),
            None => {}
        }
        if triple > 0.0 {
            double = lua::max(double - triple * double / 100.0, 0.0);
        }
        Self {
            triple_on_crit,
            triple,
            triple_effect: 2.0 * triple / 100.0,
            double_on_crit,
            double,
            double_effect: double / 100.0,
        }
    }

    /// `ScaledDamageEffect` after double and triple damage scale `scaled`.
    #[must_use]
    pub fn scale(&self, scaled: f64) -> f64 {
        scaled * (1.0 + self.double_effect + self.triple_effect)
    }
}

/// The cull thresholds of one pass, in percent of the enemy's life.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cull {
    /// The critical cull threshold: `CriticalCullPercent`, else the enemy's culling strike
    /// threshold with `CritCanCull`, else zero.
    pub critical: f64,
    /// The regular cull threshold: `CullPercent`, else the threshold with `CanCull`, else zero.
    pub regular: f64,
    /// `INC` `CullPercent`.
    pub increased: f64,
}

/// What can hit the enemy to cull it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hits {
    /// Real hits.
    Real,
    /// `skillFlags.fakeHit`: nothing culls.
    Fake,
}

impl Cull {
    /// `CullPercent`: the larger threshold, the critical one scaled by the chance that one of
    /// `hit_rate` hits a second crits, then increased.
    #[must_use]
    pub fn percent(&self, crit_chance: f64, hit_rate: f64, hits: Hits) -> f64 {
        let mut critical = self.critical;
        if critical > 0.0 {
            let culls = 1.0 - lua::pow(1.0 - crit_chance / 100.0, hit_rate);
            critical = lua::min(critical, critical * culls);
        }
        match hits {
            Hits::Real => lua::max(critical, self.regular) * (1.0 + self.increased / 100.0),
            Hits::Fake => 0.0,
        }
    }
}

/// `CullMultiplier`: the damage culling `percent` of the enemy's life is worth.
#[must_use]
pub fn cull_multiplier(percent: f64) -> f64 {
    100.0 / (100.0 - percent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(value: f64) -> u64 {
        value.to_bits()
    }

    #[test]
    fn no_sums_give_no_double_or_triple_damage() {
        let chances = DamageChances::new(&DamageChanceSums::default(), 30.0, None);
        assert_eq!(
            chances,
            DamageChances {
                triple_on_crit: 0.0,
                triple: 0.0,
                triple_effect: 0.0,
                double_on_crit: 0.0,
                double: 0.0,
                double_effect: 0.0,
            }
        );
        assert_eq!(chances.scale(1.0), 1.0);
    }

    #[test]
    fn double_damage_adds_the_enemys_chance_and_the_crit_share_then_caps() {
        let sums = DamageChanceSums {
            double: 10.0,
            enemy_double: 5.0,
            double_on_crit: 150.0,
            ..DamageChanceSums::default()
        };
        let chances = DamageChances::new(&sums, 30.0, None);
        assert_eq!(chances.double_on_crit, 100.0);
        assert_eq!(chances.double, 45.0);
        assert_eq!(chances.double_effect, 0.45);
        let capped = DamageChanceSums {
            double: 90.0,
            ..sums
        };
        assert_eq!(DamageChances::new(&capped, 30.0, None).double, 100.0);
    }

    #[test]
    fn triple_damage_chance_is_its_own_sum_only_as_pobs_or_binds() {
        let sums = DamageChanceSums {
            triple: 20.0,
            triple_on_crit: 50.0,
            enemy_double: 40.0,
            ..DamageChanceSums::default()
        };
        let chances = DamageChances::new(&sums, 100.0, None);
        assert_eq!(chances.triple_on_crit, 50.0);
        assert_eq!(chances.triple, 20.0);
        assert_eq!(chances.triple_effect, 0.4);
        let over = DamageChanceSums {
            triple: 130.0,
            ..sums
        };
        assert_eq!(DamageChances::new(&over, 0.0, None).triple, 100.0);
    }

    #[test]
    fn triple_damage_takes_its_share_of_double_damage() {
        let sums = DamageChanceSums {
            triple: 25.0,
            double: 40.0,
            ..DamageChanceSums::default()
        };
        let chances = DamageChances::new(&sums, 0.0, None);
        assert_eq!(bits(chances.double), bits(40.0 - 25.0 * 40.0 / 100.0));
        assert_eq!(bits(chances.scale(2.0)), bits(2.0 * (1.0 + 0.3 + 0.5)));
        let all = DamageChanceSums {
            triple: 100.0,
            double: 100.0,
            ..sums
        };
        assert_eq!(DamageChances::new(&all, 0.0, None).double, 0.0);
    }

    #[test]
    fn intimidating_cry_adds_its_uptime_or_forces_double_damage_before_triple() {
        let sums = DamageChanceSums {
            double: 30.0,
            ..DamageChanceSums::default()
        };
        let uptime = DamageChances::new(&sums, 0.0, Some(Intimidating::Uptime(80.0)));
        assert_eq!(uptime.double, 100.0);
        let partial = DamageChances::new(&sums, 0.0, Some(Intimidating::Uptime(20.0)));
        assert_eq!(partial.double, 50.0);
        let max = DamageChanceSums {
            triple: 50.0,
            ..DamageChanceSums::default()
        };
        let max = DamageChances::new(&max, 0.0, Some(Intimidating::MaxHit));
        assert_eq!(max.double, 50.0);
    }

    #[test]
    fn regular_cull_is_increased_and_beats_a_smaller_critical_cull() {
        let cull = Cull {
            critical: 10.0,
            regular: 10.0,
            increased: 50.0,
        };
        assert_eq!(cull.percent(0.0, 2.0, Hits::Real), 15.0);
        assert_eq!(cull.percent(50.0, 2.0, Hits::Fake), 0.0);
    }

    #[test]
    fn critical_cull_scales_by_the_chance_a_second_of_hits_crits() {
        let cull = Cull {
            critical: 10.0,
            regular: 0.0,
            increased: 0.0,
        };
        let want = 10.0 * (1.0 - lua::pow(1.0 - 0.3, 1.5));
        assert_eq!(bits(cull.percent(30.0, 1.5, Hits::Real)), bits(want));
        assert_eq!(cull.percent(100.0, 1.0, Hits::Real), 10.0);
        assert_eq!(cull.percent(0.0, 1.0, Hits::Real), 0.0);
    }

    #[test]
    fn no_cull_multiplies_by_one_and_ten_percent_by_a_ninth_more() {
        assert_eq!(cull_multiplier(0.0), 1.0);
        assert_eq!(bits(cull_multiplier(10.0)), bits(100.0 / 90.0));
    }
}
