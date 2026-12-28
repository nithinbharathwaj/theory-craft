//! Hits against an actor's pools and how many of them it survives (design note 0033 §4).

// Behaviour reference: Modules/CalcDefence.lua calcLifeHitPoolWithLossPrevention,
// calcs.reducePoolsByDamage (lines 461-704), numberOfHitsToDie (lines 2021-2187) @ 868135ae

use super::damage::{DamageType, DamageTypeMap};
use super::pob_math::lua;

/// An ally that takes `share` (a fraction) of each hit before the actor, up to its `life`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ally {
    /// The life the ally can lose.
    pub life: f64,
    /// The fraction of each hit it takes.
    pub share: f64,
}

/// A guard: `rate` percent of each hit is taken from `absorb`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guard {
    /// The damage the guard absorbs in all.
    pub absorb: f64,
    /// The percent of each hit it takes.
    pub rate: f64,
}

/// Life lost over time instead of at once.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LifeLoss {
    /// `preventedLifeLoss`: the percent of life loss prevented.
    pub prevented: f64,
    /// `preventedLifeLossBelowHalf`.
    pub prevented_below_half: f64,
    /// `preventedLifeLossTotal`.
    pub prevented_total: f64,
    /// The `LifeLossBelowHalfPrevented` `BASE` sum.
    pub below_half_sum: f64,
}

/// The outputs of an actor that the pools in front of its life come from.
#[derive(Clone, Debug, PartialEq)]
pub struct Defender {
    /// The allies taking damage first, in the order they take it.
    pub allies: Vec<Ally>,
    /// Each type's aegis.
    pub aegis: DamageTypeMap<f64>,
    /// The aegis of every type.
    pub shared_aegis: f64,
    /// The aegis of the elements.
    pub shared_elemental_aegis: f64,
    /// Each type's guard.
    pub guard: DamageTypeMap<Guard>,
    /// The guard of every type.
    pub shared_guard: Guard,
    /// The runic ward.
    pub ward: f64,
    /// Whether the ward takes damage (no `WardBypass`).
    pub ward_applies: bool,
    /// The energy shield, `EnergyShieldRecoveryCap`.
    pub energy_shield: f64,
    /// The unreserved mana.
    pub mana: f64,
    /// `Life`, the maximum.
    pub life: f64,
    /// `LifeRecoverable`.
    pub life_recoverable: f64,
    /// Life loss prevented and lost over time.
    pub life_loss: LifeLoss,
    /// Each type's energy shield bypass, a percent.
    pub bypass: DamageTypeMap<f64>,
    /// Each type's damage taken from mana first, shared and typed, a percent.
    pub mind_over_matter: DamageTypeMap<f64>,
    /// `EternalLife`.
    pub eternal_life: bool,
    /// `ChaosNotDoubleESDamage`.
    pub chaos_not_double: bool,
}

/// What is left of each pool between hits.
#[derive(Clone, Debug, PartialEq)]
pub struct Pools {
    allies: Vec<f64>,
    aegis: DamageTypeMap<f64>,
    shared_aegis: f64,
    shared_elemental_aegis: f64,
    guard: DamageTypeMap<f64>,
    shared_guard: f64,
    ward: f64,
    energy_shield: f64,
    mana: f64,
    life: f64,
    life_loss_over_time: f64,
    below_half_loss_over_time: f64,
}

impl Pools {
    /// The life left.
    #[must_use]
    pub fn life(&self) -> f64 {
        self.life
    }
}

/// One hit's effect on the pools.
#[derive(Clone, Debug, PartialEq)]
pub struct Reduced {
    /// The pools after the hit.
    pub pools: Pools,
    /// The damage beyond the pools.
    pub overkill: f64,
    /// The hit pool still left, floored.
    pub hit_pool_remaining: f64,
}

/// The hit pool `life` gives when `prevented` percent of life loss is prevented, and
/// `below_half` percent more below half of `max_life`.
#[must_use]
pub fn life_hit_pool(life: f64, max_life: f64, prevented: f64, below_half: f64) -> f64 {
    let half = max_life * 0.5;
    lua::max(life - half, 0.0) / (1.0 - prevented / 100.0)
        + lua::min(life, half) / (1.0 - below_half / 100.0) / (1.0 - prevented / 100.0)
}

impl Defender {
    /// The pools before any hit.
    #[must_use]
    pub fn full_pools(&self) -> Pools {
        Pools {
            allies: self.allies.iter().map(|ally| ally.life).collect(),
            aegis: self.aegis,
            shared_aegis: self.shared_aegis,
            shared_elemental_aegis: self.shared_elemental_aegis,
            guard: self.guard.map(|_, guard| guard.absorb),
            shared_guard: self.shared_guard.absorb,
            ward: self.ward,
            energy_shield: self.energy_shield,
            mana: self.mana,
            life: self.life_recoverable,
            life_loss_over_time: 0.0,
            below_half_loss_over_time: 0.0,
        }
    }

    fn life_hit_pool(&self, life: f64) -> f64 {
        let loss = self.life_loss;
        life_hit_pool(life, self.life, loss.prevented, loss.below_half_sum)
    }

    /// Takes the hit `damage`, per type after every reduction, from `pools`.
    #[must_use]
    pub fn reduce(&self, mut pools: Pools, damage: &DamageTypeMap<Option<f64>>) -> Reduced {
        let before = self.before_energy_shield(&mut pools, damage);
        let mut overkill = 0.0;
        let mut mana_left = f64::INFINITY;
        let mut shield_left = f64::INFINITY;
        for kind in DamageType::ALL.into_iter().rev() {
            let Some(mut remainder) = before[kind] else {
                continue;
            };
            let multiplier = if kind == DamageType::Chaos && !self.chaos_not_double {
                2.0
            } else {
                1.0
            };
            let bypass = self.bypass[kind] / 100.0;
            let life_pool = self.life_hit_pool(pools.life);
            let mind = lua::min(self.mind_over_matter[kind], 100.0) / 100.0;
            let mana_pool = if mind < 1.0 {
                lua::min(life_pool / (1.0 - mind) - life_pool, pools.mana)
            } else {
                pools.mana
            };
            if pools.energy_shield > 0.0 && self.eternal_life {
                let taken = lua::min(remainder, pools.energy_shield / (1.0 - bypass) / multiplier);
                pools.energy_shield -= taken * (1.0 - bypass) * multiplier;
                shield_left = lua::min(shield_left, pools.energy_shield);
                remainder -= taken;
            } else if pools.energy_shield > 0.0 && bypass < 1.0 {
                let behind = mana_pool + life_pool;
                let pool = if bypass > 0.0 {
                    lua::min(behind / bypass * multiplier - behind, pools.energy_shield)
                } else {
                    pools.energy_shield
                };
                let taken = lua::min(remainder * (1.0 - bypass), pool / multiplier);
                shield_left = lua::min(shield_left, pool - taken * multiplier);
                pools.energy_shield -= taken * multiplier;
                remainder -= taken;
            }
            if mind > 0.0 && pools.mana > 0.0 {
                let taken = lua::min(remainder * mind, mana_pool);
                mana_left = lua::min(mana_left, mana_pool - taken);
                pools.mana -= taken;
                remainder -= taken;
            } else {
                mana_left = 0.0;
            }
            if self.life_loss.prevented_total > 0.0 {
                remainder = self.prevent_life_loss(&mut pools, remainder, &mut overkill);
            }
            if pools.life > 0.0 {
                remainder = self.take_life(&mut pools, remainder);
            }
            overkill += remainder;
        }
        let ward = if self.ward_applies { pools.ward } else { 0.0 };
        let finite = |left: f64| if left == f64::INFINITY { 0.0 } else { left };
        let remaining =
            self.life_hit_pool(pools.life) + finite(mana_left) + finite(shield_left) + ward;
        Reduced {
            pools,
            overkill,
            hit_pool_remaining: lua::floor(remaining),
        }
    }

    fn before_energy_shield(
        &self,
        pools: &mut Pools,
        damage: &DamageTypeMap<Option<f64>>,
    ) -> DamageTypeMap<Option<f64>> {
        let mut left = DamageTypeMap::default();
        for kind in DamageType::ALL {
            let Some(mut remainder) = damage[kind] else {
                continue;
            };
            for (ally, life) in self.allies.iter().zip(&mut pools.allies) {
                if *life > 0.0 {
                    let taken = lua::min(remainder * ally.share, *life);
                    *life -= taken;
                    remainder -= taken;
                }
            }
            let mut absorb = |pool: &mut f64, rate: f64| {
                if *pool > 0.0 {
                    let taken = lua::min(remainder * rate, *pool);
                    *pool -= taken;
                    remainder -= taken;
                }
            };
            absorb(&mut pools.aegis[kind], 1.0);
            if kind.is_elemental() {
                absorb(&mut pools.shared_elemental_aegis, 1.0);
            }
            absorb(&mut pools.shared_aegis, 1.0);
            absorb(&mut pools.guard[kind], self.guard[kind].rate / 100.0);
            absorb(&mut pools.shared_guard, self.shared_guard.rate / 100.0);
            left[kind] = (remainder > 0.0).then_some(remainder);
        }
        left
    }

    fn prevent_life_loss(&self, pools: &mut Pools, mut remainder: f64, overkill: &mut f64) -> f64 {
        let half = self.life * 0.5;
        let prevent = self.life_loss.prevented / 100.0;
        let above_low = lua::max(pools.life - half, 0.0) / (1.0 - prevent);
        let below_half = self.life_loss.below_half_sum / 100.0;
        let can_take = above_low
            + lua::max(lua::min(pools.life, half), 0.0) / (1.0 - below_half) / (1.0 - prevent);
        if can_take < remainder {
            *overkill += remainder - can_take;
            remainder = can_take;
        }
        if self.life_loss.prevented_below_half == 0.0 {
            let prevented = remainder * self.life_loss.prevented / 100.0;
            pools.life_loss_over_time += prevented;
            return remainder - prevented;
        }
        let split = lua::min(remainder, above_low);
        remainder -= split;
        pools.life_loss_over_time += split * prevent;
        pools.life -= split * (1.0 - prevent);
        if pools.life <= half {
            let prevented = remainder * prevent;
            pools.life_loss_over_time += prevented;
            remainder -= prevented;
            let below = remainder * below_half;
            pools.below_half_loss_over_time += below;
            remainder -= below;
        }
        remainder
    }

    fn take_life(&self, pools: &mut Pools, mut remainder: f64) -> f64 {
        let taken = lua::min(remainder, pools.life - 1.0);
        pools.life -= taken;
        remainder -= taken;
        if pools.ward > 0.0 && self.ward_applies {
            let taken = lua::min(remainder, pools.ward);
            pools.ward -= taken;
            remainder -= taken;
        }
        if remainder > 0.0 {
            let taken = lua::min(remainder, pools.life);
            pools.life -= taken;
            remainder -= taken;
        }
        remainder
    }
}

/// What each hit gives back to the pools: recovery on block and suppression.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gain {
    /// Life per hit.
    pub life: f64,
    /// Mana per hit.
    pub mana: f64,
    /// Energy shield per hit.
    pub energy_shield: f64,
    /// Ward per hit.
    pub ward: f64,
}

/// The hits [`Defender::hits_to_die`] takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Incoming {
    /// Each type's damage per hit, after every reduction.
    pub damage: DamageTypeMap<f64>,
    /// What each hit gives back, if anything.
    pub gain: Option<Gain>,
    /// Whether to speed up by the slower step (life loss prevention, recoup or gains).
    pub limit_speedup: bool,
    /// Vaal Arctic Armour: its hits and their mitigation.
    pub arctic_armour: (f64, f64),
}

/// The limits of [`Defender::hits_to_die`], from the game data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// `ehpCalcMaxDamage`: the damage survived that counts as surviving every hit.
    pub max_damage: f64,
    /// `ehpCalcMaxIterationsToCalc`, shared by the nested runs.
    pub max_iterations: f64,
    /// `ehpCalcSpeedUp`.
    pub speed_up: f64,
}

/// The number of hits to die, and the life loss lost over time on the way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Survival {
    /// The number of hits, infinite when the pools outlast the damage limit.
    pub hits: f64,
    /// The life loss prevented then lost over time, above and below half life.
    pub life_loss_over_time: (f64, f64),
}

struct Run {
    damage: DamageTypeMap<f64>,
    cycles: f64,
}

impl Defender {
    /// How many hits of `incoming` the full pools last.
    #[must_use]
    pub fn hits_to_die(&self, incoming: &Incoming, limits: Limits) -> Survival {
        let mut iterations = 0.0;
        let run = Run {
            damage: incoming.damage,
            cycles: 1.0,
        };
        let (hits, pools) = self.run(&run, incoming, limits, &mut iterations);
        let life_loss_over_time = pools.map_or((0.0, 0.0), |pools| {
            (pools.life_loss_over_time, pools.below_half_loss_over_time)
        });
        Survival {
            hits,
            life_loss_over_time,
        }
    }

    fn run(
        &self,
        run: &Run,
        incoming: &Incoming,
        limits: Limits,
        iterations: &mut f64,
    ) -> (f64, Option<Pools>) {
        let sum = |damage: &DamageTypeMap<f64>| damage.iter().fold(0.0, |sum, (_, v)| sum + v);
        if sum(&run.damage) == 0.0 {
            return (f64::INFINITY, None);
        }
        let mut pools = self.full_pools();
        if run.cycles > 1.0 {
            pools.ward = 0.0;
        }
        let (arctic_hits, arctic_mitigation) = incoming.arctic_armour;
        let mut arctic_left = if run.cycles > 1.0 { 0.0 } else { arctic_hits };
        let mut multiplier: f64 = 1.0;
        let mut damage_total = 0.0;
        let mut overkill = 0.0;
        let mut hits = 0.0;
        let mut nested = false;
        while pools.life > 0.0 && *iterations < limits.max_iterations {
            *iterations += 1.0;
            let arctic = if arctic_left > 0.0 {
                1.0 - arctic_mitigation * lua::min(arctic_left / multiplier, 1.0)
            } else {
                1.0
            };
            arctic_left -= multiplier;
            let damage = run
                .damage
                .map(|_, damage| (*damage > 0.0).then(|| damage * multiplier * arctic));
            damage_total = sum(&run.damage);
            if let Some(gain) = incoming.gain
                && (multiplier > 1.0 || run.cycles > 1.0)
            {
                self.gain_many(&mut pools, gain, multiplier * run.cycles);
            }
            let reduced = self.reduce(pools, &damage);
            pools = reduced.pools;
            overkill = reduced.overkill;
            if pools.life > 0.0 && damage_total >= limits.max_damage {
                return (f64::INFINITY, None);
            }
            if let Some(gain) = incoming.gain
                && pools.life > 0.0
            {
                self.gain_one(&mut pools, gain);
            }
            multiplier = 1.0;
            let speed_up = if incoming.limit_speedup {
                4.0
            } else {
                limits.speed_up
            };
            if !nested && pools.life > 0.0 && *iterations < limits.max_iterations {
                let faster = Run {
                    damage: run.damage.map(|_, damage| damage * speed_up),
                    cycles: run.cycles * speed_up,
                };
                let (inner, _) = self.run(&faster, incoming, limits, iterations);
                multiplier = lua::max((inner - 1.0) * speed_up - 1.0, 1.0);
                if multiplier == f64::INFINITY {
                    return (f64::INFINITY, None);
                }
                nested = true;
            }
            hits += multiplier;
        }
        #[expect(
            clippy::float_cmp,
            reason = "PoB counts the overkill when life is exactly 0"
        )]
        if pools.life == 0.0 && run.cycles == 1.0 {
            hits -= overkill / damage_total;
        }
        if pools.life >= 0.0 && sum(&run.damage) * hits >= limits.max_damage {
            return (f64::INFINITY, None);
        }
        let hits = if hits.is_nan() {
            0.0
        } else {
            lua::max(hits, 0.0)
        };
        (hits, Some(pools))
    }

    fn gain_many(&self, pools: &mut Pools, gain: Gain, times: f64) {
        let others = times - 1.0;
        pools.life = lua::min(
            pools.life + gain.life * others,
            times * self.life_recoverable,
        );
        pools.mana = lua::min(pools.mana + gain.mana * others, times * self.mana);
        pools.energy_shield = lua::min(
            pools.energy_shield + gain.energy_shield * others,
            times * self.energy_shield,
        );
        pools.ward = lua::min(pools.ward + gain.ward * others, times * self.ward);
    }

    fn gain_one(&self, pools: &mut Pools, gain: Gain) {
        pools.life = lua::min(pools.life + gain.life, self.life_recoverable);
        pools.mana = lua::min(pools.mana + gain.mana, self.mana);
        pools.energy_shield =
            lua::min(pools.energy_shield + gain.energy_shield, self.energy_shield);
        pools.ward = lua::min(pools.ward + gain.ward, self.ward);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        max_damage: 1e8,
        max_iterations: 50.0,
        speed_up: 8.0,
    };

    pub(crate) fn defender(life: f64) -> Defender {
        Defender {
            allies: Vec::new(),
            aegis: DamageTypeMap::default(),
            shared_aegis: 0.0,
            shared_elemental_aegis: 0.0,
            guard: DamageTypeMap::default(),
            shared_guard: Guard::default(),
            ward: 0.0,
            ward_applies: true,
            energy_shield: 0.0,
            mana: 0.0,
            life,
            life_recoverable: life,
            life_loss: LifeLoss::default(),
            bypass: DamageTypeMap::default(),
            mind_over_matter: DamageTypeMap::default(),
            eternal_life: false,
            chaos_not_double: false,
        }
    }

    fn hit(kind: DamageType, damage: f64) -> DamageTypeMap<Option<f64>> {
        DamageTypeMap::from_fn(|of| (of == kind).then_some(damage))
    }

    fn incoming(kind: DamageType, damage: f64) -> Incoming {
        Incoming {
            damage: DamageTypeMap::from_fn(|of| if of == kind { damage } else { 0.0 }),
            gain: None,
            limit_speedup: false,
            arctic_armour: (0.0, 0.0),
        }
    }

    #[test]
    fn reduce_takes_allies_then_aegis_then_guard_before_life() {
        let mut defender = defender(1000.0);
        defender.allies = vec![Ally {
            life: 100.0,
            share: 0.5,
        }];
        defender.aegis[DamageType::Physical] = 50.0;
        defender.shared_elemental_aegis = 500.0;
        defender.shared_aegis = 30.0;
        defender.shared_guard = Guard {
            absorb: 1000.0,
            rate: 50.0,
        };
        let reduced = defender.reduce(defender.full_pools(), &hit(DamageType::Physical, 400.0));
        assert_eq!(reduced.pools.allies, vec![0.0]);
        assert_eq!(reduced.pools.aegis[DamageType::Physical], 0.0);
        assert_eq!(reduced.pools.shared_elemental_aegis, 500.0);
        assert_eq!(reduced.pools.shared_aegis, 0.0);
        assert_eq!(reduced.pools.shared_guard, 890.0);
        assert_eq!(reduced.pools.life(), 890.0);
        assert_eq!((reduced.overkill, reduced.hit_pool_remaining), (0.0, 890.0));
    }

    #[test]
    fn reduce_doubles_chaos_on_energy_shield_and_bypasses_it_by_the_share() {
        let mut defender = defender(1000.0);
        defender.energy_shield = 100.0;
        defender.bypass[DamageType::Chaos] = 50.0;
        let reduced = defender.reduce(defender.full_pools(), &hit(DamageType::Chaos, 100.0));
        assert_eq!(reduced.pools.energy_shield, 0.0);
        assert_eq!(reduced.pools.life(), 950.0);
        defender.chaos_not_double = true;
        let reduced = defender.reduce(defender.full_pools(), &hit(DamageType::Chaos, 100.0));
        assert_eq!(reduced.pools.energy_shield, 50.0);
        assert_eq!(reduced.pools.life(), 950.0);
    }

    #[test]
    fn reduce_under_eternal_life_drains_energy_shield_and_drops_the_bypassed_part() {
        let mut defender = defender(1000.0);
        defender.energy_shield = 100.0;
        defender.bypass[DamageType::Physical] = 50.0;
        defender.eternal_life = true;
        let reduced = defender.reduce(defender.full_pools(), &hit(DamageType::Physical, 300.0));
        assert_eq!(reduced.pools.energy_shield, 0.0);
        assert_eq!(reduced.pools.life(), 900.0);
    }

    #[test]
    fn reduce_takes_the_mind_over_matter_share_from_mana_up_to_its_pool() {
        let mut defender = defender(1000.0);
        defender.mana = 1000.0;
        defender.mind_over_matter[DamageType::Physical] = 40.0;
        let reduced = defender.reduce(defender.full_pools(), &hit(DamageType::Physical, 500.0));
        assert_eq!((reduced.pools.mana, reduced.pools.life()), (800.0, 700.0));
        let mana_left = (1000.0 / 0.6 - 1000.0) - 200.0;
        assert_eq!(reduced.hit_pool_remaining, (700.0_f64 + mana_left).floor());
        defender.life = 100.0;
        defender.life_recoverable = 100.0;
        let reduced = defender.reduce(defender.full_pools(), &hit(DamageType::Physical, 500.0));
        let mana_pool = 100.0 / 0.6 - 100.0;
        assert_eq!(reduced.pools.mana, 1000.0 - mana_pool);
        assert_eq!(reduced.overkill, 500.0 - mana_pool - 100.0);
    }

    #[test]
    fn reduce_leaves_1_life_until_the_ward_is_gone_unless_ward_is_bypassed() {
        let mut defender = defender(100.0);
        defender.ward = 50.0;
        let reduced = defender.reduce(defender.full_pools(), &hit(DamageType::Fire, 120.0));
        assert_eq!((reduced.pools.life(), reduced.pools.ward), (1.0, 29.0));
        assert_eq!((reduced.overkill, reduced.hit_pool_remaining), (0.0, 30.0));
        defender.ward_applies = false;
        let reduced = defender.reduce(defender.full_pools(), &hit(DamageType::Fire, 120.0));
        assert_eq!((reduced.pools.life(), reduced.pools.ward), (0.0, 50.0));
        assert_eq!((reduced.overkill, reduced.hit_pool_remaining), (20.0, 0.0));
    }

    #[test]
    fn reduce_prevents_life_loss_and_more_of_it_below_half_life() {
        let mut defender = defender(1000.0);
        defender.life_loss = LifeLoss {
            prevented: 20.0,
            prevented_below_half: 40.0,
            prevented_total: 40.0,
            below_half_sum: 50.0,
        };
        let reduced = defender.reduce(defender.full_pools(), &hit(DamageType::Cold, 1000.0));
        assert_eq!(reduced.pools.life(), 350.0);
        assert_eq!(reduced.pools.life_loss_over_time, 200.0);
        assert_eq!(reduced.pools.below_half_loss_over_time, 150.0);
        defender.life_loss.prevented_below_half = 0.0;
        let reduced = defender.reduce(defender.full_pools(), &hit(DamageType::Cold, 100.0));
        assert_eq!(reduced.pools.life(), 920.0);
        assert_eq!(reduced.pools.life_loss_over_time, 20.0);
    }

    #[test]
    fn hits_to_die_counts_the_last_hit_by_the_share_of_it_life_took() {
        let survival = defender(1000.0).hits_to_die(&incoming(DamageType::Physical, 300.0), LIMITS);
        assert_eq!(survival.hits, 4.0 - 200.0 / 300.0);
        assert_eq!(survival.life_loss_over_time, (0.0, 0.0));
    }

    #[test]
    fn hits_to_die_is_infinite_without_damage_or_beyond_the_damage_limit() {
        let defender = defender(1000.0);
        let none = defender.hits_to_die(&incoming(DamageType::Physical, 0.0), LIMITS);
        assert_eq!(none.hits, f64::INFINITY);
        let limits = Limits {
            max_damage: 0.5,
            ..LIMITS
        };
        let small = defender.hits_to_die(&incoming(DamageType::Physical, 1.0), limits);
        assert_eq!(small.hits, f64::INFINITY);
    }

    #[test]
    fn hits_to_die_speeds_up_by_4_instead_when_the_speed_up_is_limited() {
        let defender = defender(100.0);
        let limits = Limits {
            max_iterations: 4.0,
            ..LIMITS
        };
        let mut incoming = incoming(DamageType::Fire, 10.0);
        assert_eq!(defender.hits_to_die(&incoming, limits).hits, 7.0);
        incoming.limit_speedup = true;
        assert_eq!(defender.hits_to_die(&incoming, limits).hits, 3.0);
    }

    #[test]
    fn hits_to_die_mitigates_the_first_hits_by_vaal_arctic_armour() {
        let mut incoming = incoming(DamageType::Physical, 600.0);
        incoming.arctic_armour = (1.0, 0.5);
        let survival = defender(1000.0).hits_to_die(&incoming, LIMITS);
        assert_eq!(survival.hits, 3.0 - 500.0 / 600.0);
    }

    #[test]
    fn hits_to_die_returns_the_life_loss_lost_over_time_of_the_hits() {
        let mut defender = defender(1000.0);
        defender.life_loss.prevented = 20.0;
        defender.life_loss.prevented_total = 20.0;
        let mut incoming = incoming(DamageType::Physical, 500.0);
        incoming.limit_speedup = true;
        let survival = defender.hits_to_die(&incoming, LIMITS);
        assert_eq!(survival.hits, 3.0 - 250.0 / 500.0);
        assert_eq!(survival.life_loss_over_time, (250.0, 0.0));
    }

    #[test]
    fn hits_to_die_gives_back_each_hits_gain_capped_at_the_full_pools() {
        let defender = defender(1000.0);
        let mut pools = defender.full_pools();
        pools.life = 500.0;
        let gain = Gain {
            life: 300.0,
            ..Gain::default()
        };
        defender.gain_one(&mut pools, gain);
        assert_eq!(pools.life, 800.0);
        defender.gain_one(&mut pools, gain);
        assert_eq!(pools.life, 1000.0);
        defender.gain_many(&mut pools, gain, 4.0);
        assert_eq!(pools.life, 1900.0);
        let mut incoming = incoming(DamageType::Physical, 600.0);
        incoming.gain = Some(Gain {
            life: 100.0,
            ..Gain::default()
        });
        incoming.limit_speedup = true;
        let survival = defender.hits_to_die(&incoming, LIMITS);
        assert_eq!(survival.hits, 2.0 - 100.0 / 600.0);
    }
}
