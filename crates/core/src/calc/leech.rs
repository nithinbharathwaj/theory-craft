//! Leech from hits: the leechable share of a hit, the strongest of a hand's overlapping leech
//! instances, both hands combined, and the per-hit and per-second totals (design note 0025,
//! stages `offence.leech` and `offence.combine_leech`).

// Behaviour reference: Modules/CalcOffence.lua getEffectiveRoll, calcEffectiveInstanceRoll
// (lines 492-561), calcHandEffectiveLeech, calcPooledDualWieldLeech (lines 624-665),
// calcs.offence § leech per hand (lines 4620-4756), § leech combined (lines 5133-5248)
// @ 868135ae

use super::pob_math::lua;

/// A resource leech recovers, in PoB's `baseResourceList` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Resource {
    /// Life.
    Life,
    /// Mana.
    Mana,
    /// Energy shield.
    EnergyShield,
}

impl Resource {
    /// Every resource, in PoB's order.
    pub const ALL: [Self; 3] = [Self::Life, Self::Mana, Self::EnergyShield];

    /// The resource's name in PoB's mod and output names.
    #[must_use]
    pub const fn pob_name(self) -> &'static str {
        match self {
            Self::Life => "Life",
            Self::Mana => "Mana",
            Self::EnergyShield => "EnergyShield",
        }
    }
}

/// One damage type's hit in one inner pass (crit or non-crit).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TypeHit {
    /// The type's minimum.
    pub min: f64,
    /// The type's maximum.
    pub max: f64,
    /// The type's average.
    pub average: f64,
}

/// An average, minimum and maximum leech amount.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LeechRange {
    /// The average.
    pub average: f64,
    /// The minimum.
    pub min: f64,
    /// The maximum.
    pub max: f64,
}

impl LeechRange {
    /// The leechable damage of a type's `hit` in an inner pass whose types average `total`,
    /// under the hit damage `cap`: each type keeps its share of the capped hit, the other types
    /// assumed at their average. `None` for a type with no damage.
    #[must_use]
    pub fn leechable(cap: f64, total: f64, hit: TypeHit) -> Option<Self> {
        if hit.max <= 0.0 {
            return None;
        }
        let assumed_min = total - (hit.average - hit.min);
        let assumed_max = total + (hit.max - hit.average);
        let ratio_average = hit.average / total;
        let ratio_min = if assumed_min > 0.0 {
            hit.min / assumed_min
        } else {
            0.0
        };
        let ratio_max = hit.max / assumed_max;
        Some(Self {
            average: lua::min(cap, total) * ratio_average,
            min: lua::min(cap, assumed_min) * ratio_min,
            max: lua::min(cap, assumed_max) * ratio_max,
        })
    }

    /// Adds `leechable` leeched at `fraction` (a percent over 100).
    pub fn add(&mut self, leechable: Self, fraction: f64) {
        self.average += leechable.average * fraction;
        self.min += leechable.min * fraction;
        self.max += leechable.max * fraction;
    }
}

/// The instant share of leech from the `Instant<Res>Leech` sum, in percent: clamped to
/// 0 to 100, over 100.
#[must_use]
pub fn instant_proportion(sum: f64) -> f64 {
    lua::max(lua::min(sum, 100.0), 0.0) / 100.0
}

/// A leech instance's duration: `base` over the leech rate modifier, which is held at 0.01 or
/// more.
#[must_use]
pub fn duration(base: f64, rate_mod: f64) -> f64 {
    base * (1.0 / lua::max(rate_mod, 0.01))
}

/// The average leech per hit, the crit and non-crit averages weighted by `crit_chance`, a
/// fraction.
#[must_use]
pub fn average_amount(crit_chance: f64, crit: f64, hit: f64) -> f64 {
    crit_chance * crit + (1.0 - crit_chance) * hit
}

/// The leech one hand's pass leaves for the combination.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HandLeech {
    /// The non-crit amount's minimum and maximum (`LeechAmountHitMin`, `Max`).
    pub hit: LeechRange,
    /// The crit amount's minimum and maximum (`LeechAmountCritMin`, `Max`).
    pub crit: LeechRange,
    /// The hand's crit chance, in percent.
    pub crit_chance: f64,
    /// `LeechDuration`.
    pub duration: f64,
    /// `LeechInstances`, the instances active at once.
    pub instances: f64,
}

/// The strongest of a hand's overlapping instances.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectiveLeech {
    /// The effective amount of the active instance.
    pub amount: f64,
    /// The expected number of overlapping instances.
    pub active_instances: f64,
    /// The chance that the active instance is a crit's, a fraction.
    pub crit_active_chance: f64,
}

impl HandLeech {
    /// The hand's effective instance; none without a duration or instances.
    #[must_use]
    pub fn effective(&self) -> EffectiveLeech {
        if self.duration <= 0.0 || self.instances <= 0.0 {
            return EffectiveLeech::default();
        }
        effective_instance(
            self.hit,
            self.crit,
            self.crit_chance / 100.0,
            self.instances,
        )
    }

    /// The minimum and maximum of one instance: the crit range when every hit crits or only
    /// crits leech, the non-crit range when none crits, else the widest of both.
    #[must_use]
    pub fn base_range(&self) -> (f64, f64) {
        let crit_chance = self.crit_chance / 100.0;
        if crit_chance >= 1.0 || (self.hit.max <= 0.0 && self.crit.max > 0.0) {
            (self.crit.min, self.crit.max)
        } else if crit_chance <= 0.0 {
            (self.hit.min, self.hit.max)
        } else {
            (
                lua::min(self.hit.min, self.crit.min),
                lua::max(self.hit.max, self.crit.max),
            )
        }
    }
}

/// The expected roll of the strongest of `instances` uniform rolls in `[min, max]`, one active
/// at a time; the mean when at most one overlaps, and 0 with no roll or instance.
fn effective_roll(min: f64, max: f64, instances: f64) -> f64 {
    if max <= 0.0 || instances <= 0.0 {
        return 0.0;
    }
    if instances <= 1.0 {
        return (min + max) / 2.0;
    }
    let factor = instances / (instances + 1.0);
    min + factor * (max - min)
}

/// `calcEffectiveInstanceRoll` with one active instance: crits dominate once any of the
/// overlapping instances is a crit.
fn effective_instance(
    hit: LeechRange,
    crit: LeechRange,
    crit_chance: f64,
    instances: f64,
) -> EffectiveLeech {
    if instances <= 0.0 {
        return EffectiveLeech::default();
    }
    let crit_instances = if crit.max > 0.0 {
        instances * crit_chance
    } else {
        0.0
    };
    let non_crit_instances = if hit.max > 0.0 {
        instances * (1.0 - crit_chance)
    } else {
        0.0
    };
    let active = crit_instances + non_crit_instances;
    if active <= 0.0 {
        return EffectiveLeech::default();
    }
    let crit_active = 1.0 - lua::pow(1.0 - crit_instances / active, lua::max(active, 1.0));
    let crit_effective = effective_roll(crit.min, crit.max, crit_instances);
    let non_crit_rolls = if hit.max > 0.0 { active } else { 0.0 };
    let non_crit_effective = effective_roll(hit.min, hit.max, non_crit_rolls);
    EffectiveLeech {
        amount: crit_active * crit_effective + (1.0 - crit_active) * non_crit_effective,
        active_instances: active,
        crit_active_chance: crit_active,
    }
}

/// One hand of an attack in the combination: its leech and its whole-hit values.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HandSide {
    /// The hand's leech.
    pub leech: HandLeech,
    /// The hand's `AverageHit`.
    pub average_hit: f64,
    /// The hand's `LeechAmountAvg`.
    pub amount_average: f64,
}

/// How an attack's hands leech together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wield {
    /// One hand attacks: the stronger hand's instance.
    Single,
    /// Both hands hit as one hit, capped at `cap` together (`combinesHitsWhenDualWielding`).
    Combined {
        /// The hit damage cap, `LeechDmgCap`.
        cap: f64,
    },
    /// Both hands hit separately on each attack (`doubleHitsWhenDualWielding`).
    Double,
    /// The hands alternate.
    Alternating,
}

/// Both hands' leech combined.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CombinedLeech {
    /// The effective over-time amount.
    pub amount: f64,
    /// The active instances.
    pub active_instances: f64,
    /// A capped combined hit's `LeechAmountAvg`, replacing combine B's.
    pub amount_average: Option<f64>,
}

impl Wield {
    /// Combines `main` and `off` (an empty hand's values are 0).
    #[must_use]
    pub fn combine(self, main: &HandSide, off: &HandSide) -> CombinedLeech {
        let (mh, oh) = (main.leech.effective(), off.leech.effective());
        let (mh_amount, oh_amount) = (mh.amount, oh.amount);
        let (mh_active, oh_active) = (mh.active_instances, oh.active_instances);
        let mut combined = CombinedLeech::default();
        match self {
            Self::Single => {
                (combined.amount, combined.active_instances) = if mh_amount >= oh_amount {
                    (mh_amount, mh_active)
                } else {
                    (oh_amount, oh_active)
                };
            }
            Self::Combined { cap } => {
                let (mh_hit, oh_hit) = (main.average_hit, off.average_hit);
                let hit = mh_hit + oh_hit;
                if hit > cap && mh_hit > 0.0 && oh_hit > 0.0 {
                    let mh_scale = mh_hit / lua::min(cap, mh_hit);
                    let oh_scale = oh_hit / lua::min(cap, oh_hit);
                    let scale = cap / hit;
                    combined.amount = (mh_amount * mh_scale + oh_amount * oh_scale) * scale;
                    combined.amount_average = Some(
                        (main.amount_average * mh_scale + off.amount_average * oh_scale) * scale,
                    );
                } else {
                    combined.amount = mh_amount + oh_amount;
                }
                combined.active_instances = lua::max(mh_active, oh_active);
            }
            Self::Double => {
                let pooled = if mh_amount > 0.0 && oh_amount > 0.0 {
                    pooled(&main.leech, &off.leech, mh_active, oh_active)
                } else {
                    0.0
                };
                combined.amount = lua::max(lua::max(mh_amount, oh_amount), pooled);
                combined.active_instances = lua::max(mh_active, oh_active);
            }
            Self::Alternating => {
                let active = mh_active + oh_active;
                combined.active_instances = active;
                combined.amount = if active > 0.0 && active < 1.0 {
                    (mh_amount * mh_active + oh_amount * oh_active) / active
                } else {
                    lua::max(mh_amount, oh_amount)
                };
            }
        }
        combined
    }
}

/// The expected strongest roll of both hands' instances pooled into their averaged range.
fn pooled(main: &HandLeech, off: &HandLeech, mh_active: f64, oh_active: f64) -> f64 {
    let instances = lua::max(mh_active, 1.0) + lua::max(oh_active, 1.0);
    let mean = |a: f64, b: f64| (a + b) / 2.0;
    let hit = LeechRange {
        average: 0.0,
        min: mean(main.hit.min, off.hit.min),
        max: mean(main.hit.max, off.hit.max),
    };
    let crit = LeechRange {
        average: 0.0,
        min: mean(main.crit.min, off.crit.min),
        max: mean(main.crit.max, off.crit.max),
    };
    let crit_chance = (main.crit_chance + off.crit_chance) / 200.0;
    effective_instance(hit, crit, crit_chance, instances).amount
}

/// The multiplier the enemy's leech resistance leaves, from its
/// `monsterLeechResistanceTable` entry (hundredths of a percent).
#[must_use]
pub fn resistance_multiplier(entry: f64) -> f64 {
    let resistance = entry / 100.0;
    lua::max((100.0 - resistance) / 100.0, 0.0)
}

/// What one resource's combined leech is built from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RecoveryInputs {
    /// `LeechAmountAvg`, the average leech of a hit.
    pub amount_average: f64,
    /// The effective over-time amount of the active instance.
    pub effective: f64,
    /// The active instances.
    pub active_instances: f64,
    /// `LeechDuration`.
    pub duration: f64,
    /// `LeechInstantProportion`.
    pub instant: f64,
    /// The `<Res>LeechAmount` modifier, at least 0.
    pub amount_mod: f64,
    /// The enemy's [`resistance_multiplier`].
    pub resistance: f64,
    /// `<Res>RecoveryRateMod`.
    pub recovery_rate: f64,
    /// Hits per second.
    pub hit_rate: f64,
}

/// One resource's leech per hit and per second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Recovery {
    /// `LeechAmountInstant`.
    pub amount_instant: f64,
    /// `LeechRateInstant`.
    pub rate_instant: f64,
    /// `LeechRateOverTime`.
    pub rate_over_time: f64,
    /// `LeechAmountTotal`.
    pub amount_total: f64,
    /// `LeechRateTotal`.
    pub rate_total: f64,
    /// `LeechAmountPerHit`.
    pub amount_per_hit: f64,
}

impl Recovery {
    /// The leech of `inputs`: the instant share of each hit at once, the rest over the
    /// duration through at most one active instance.
    #[must_use]
    pub fn new(inputs: &RecoveryInputs) -> Self {
        let per_hit = inputs.amount_average * inputs.amount_mod * inputs.resistance;
        let instant_per_hit = per_hit * inputs.instant;
        let instant_rate = instant_per_hit * inputs.hit_rate;
        let over_time = inputs.effective * inputs.amount_mod * inputs.resistance;
        let over_time_amount = over_time * (1.0 - inputs.instant);
        let over_time_rate = if inputs.duration > 0.0 {
            (over_time_amount / inputs.duration)
                * inputs.recovery_rate
                * lua::min(inputs.active_instances, 1.0)
        } else {
            0.0
        };
        Self {
            amount_instant: instant_per_hit,
            rate_instant: instant_rate,
            rate_over_time: over_time_rate,
            amount_total: over_time_amount + instant_per_hit,
            rate_total: instant_rate + over_time_rate,
            amount_per_hit: instant_per_hit
                + per_hit * (1.0 - inputs.instant) * inputs.recovery_rate,
        }
    }
}

#[cfg(test)]
mod tests;
