//! The blocks every ailment stage builds on: the chance a hit inflicts an ailment, the damage it
//! scales from, how many stack on the enemy and what they deal (design note 0024 §3).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § calcAilmentDamage (lines
// 5461-5544), calcDamagingAilmentOutputs (lines 5546-5873), scaling threshold ailment chance
// (lines 5966-6002); Modules/Data.lua defaultAilmentDamageTypes (lines 456-488) @ 868135ae

use std::fmt;

use super::damage::DamageType;
use super::hit_damage::DamageRange;
use super::pob_math::lua;

/// An ailment that deals damage over time, in PoB's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DamagingAilment {
    /// `Bleed`.
    Bleed,
    /// `Poison`.
    Poison,
    /// `Ignite`.
    Ignite,
}

impl DamagingAilment {
    /// Every damaging ailment, in the order PoB calculates them.
    pub const ALL: [Self; 3] = [Self::Bleed, Self::Poison, Self::Ignite];

    /// The ailment's name in PoB's stat and mod names, such as `Ignite` in `IgniteDPS`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bleed => "Bleed",
            Self::Poison => "Poison",
            Self::Ignite => "Ignite",
        }
    }

    /// The type of damage the ailment deals.
    #[must_use]
    pub const fn damage_type(self) -> DamageType {
        match self {
            Self::Bleed => DamageType::Physical,
            Self::Poison => DamageType::Chaos,
            Self::Ignite => DamageType::Fire,
        }
    }

    /// Whether hit damage of `kind` scales the ailment without a mod letting it.
    #[must_use]
    pub const fn scales_from(self, kind: DamageType) -> bool {
        matches!(
            (self, kind),
            (Self::Bleed | Self::Poison, DamageType::Physical)
                | (Self::Poison, DamageType::Chaos)
                | (Self::Ignite, DamageType::Fire)
        )
    }
}

impl fmt::Display for DamagingAilment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The non-crit and crit damage an ailment is inflicted from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SourceDamage {
    /// From a non-crit.
    pub hit: f64,
    /// From a crit.
    pub crit: f64,
}

/// The non-crit and crit damage ranges an ailment scales from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceRange {
    /// The non-crit range.
    pub hit: DamageRange,
    /// The crit range.
    pub crit: DamageRange,
}

impl SourceRange {
    /// The damage at `roll` percent of each range.
    #[must_use]
    pub fn rolled(self, roll: f64) -> SourceDamage {
        let at = |range: DamageRange| range.min + ((range.max - range.min) * roll / 100.0);
        SourceDamage {
            hit: at(self.hit),
            crit: at(self.crit),
        }
    }

    /// The mean of each range's ends, the damage of one application.
    #[must_use]
    pub fn midpoint(self) -> SourceDamage {
        SourceDamage {
            hit: (self.hit.min + self.hit.max) / 2.0,
            crit: (self.crit.min + self.crit.max) / 2.0,
        }
    }

    /// Each range's minimum plus half its width, which a threshold chance reads; in floats it
    /// can differ from [`midpoint`](Self::midpoint).
    #[must_use]
    pub fn halfway(self) -> SourceDamage {
        let at = |range: DamageRange| range.min + (range.max - range.min) / 2.0;
        SourceDamage {
            hit: at(self.hit),
            crit: at(self.crit),
        }
    }
}

/// The chance in percent that a non-crit and a crit inflict an ailment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InflictChance {
    /// On a non-crit.
    pub on_hit: f64,
    /// On a crit.
    pub on_crit: f64,
}

/// What one application of an ailment is inflicted with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inflicted {
    /// The chance per hit, in percent.
    pub chance: f64,
    /// The source damage, non-crits and crits weighted by the share of applications each makes.
    pub base: f64,
}

impl InflictChance {
    /// The chance per hit in percent, with `crit_chance` percent of hits crits.
    #[must_use]
    pub fn per_hit(self, crit_chance: f64) -> f64 {
        self.on_hit * (1.0 - crit_chance / 100.0) + self.on_crit * crit_chance / 100.0
    }

    /// The chance per hit as a fraction, as the stack count computes it: each chance is divided
    /// by 100 before it is weighted, so it is not `per_hit / 100` in floats.
    #[must_use]
    pub fn application(self, crit_chance: f64) -> f64 {
        self.on_hit / 100.0 * (1.0 - crit_chance / 100.0)
            + self.on_crit / 100.0 * crit_chance / 100.0
    }

    /// The chance and source damage of an application from `source`, with `crit_chance` percent
    /// of hits crits. A zero chance gives a NaN base, as PoB divides 0 by 0.
    #[must_use]
    pub fn inflict(self, crit_chance: f64, source: SourceDamage) -> Inflicted {
        let from_hit = self.on_hit * (1.0 - crit_chance / 100.0);
        let from_crit = self.on_crit * crit_chance / 100.0;
        let base_from_hit = source.hit * from_hit / (from_hit + from_crit);
        let base_from_crit = source.crit * from_crit / (from_hit + from_crit);
        Inflicted {
            chance: from_hit + from_crit,
            base: base_from_hit + base_from_crit,
        }
    }

    /// Ignite's chance with the flammability other hits leave within `duration` seconds at
    /// `hits_per_second` added to both chances.
    #[must_use]
    pub fn with_flammability(self, crit_chance: f64, hits_per_second: f64, duration: f64) -> Self {
        let other = self.per_hit(crit_chance) * lua::max(hits_per_second * duration - 1.0, 0.0);
        Self {
            on_hit: self.on_hit + other,
            on_crit: self.on_crit + other,
        }
    }

    /// Both chances capped at 100%.
    #[must_use]
    pub fn capped(self) -> Self {
        Self {
            on_hit: lua::min(100.0, self.on_hit),
            on_crit: lua::min(100.0, self.on_crit),
        }
    }
}

/// The `BASE`, `INC` and `More` sums of an ailment's chance mods.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChanceMods {
    /// The added chance, in percent.
    pub base: f64,
    /// The increase, in percent.
    pub increased: f64,
    /// The product of the more multipliers.
    pub more: f64,
}

impl ChanceMods {
    /// The chance in percent that a hit of `damage` inflicts an ailment whose chance scales with
    /// damage against the enemy's `threshold`, with `multiplier` percent per threshold.
    #[must_use]
    pub fn threshold_chance(self, damage: f64, threshold: f64, multiplier: f64) -> f64 {
        let scaled = damage / threshold * multiplier;
        (scaled + self.base) * (1.0 + self.increased / 100.0) * self.more
    }
}

/// How often the skill applies the ailment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HitRate {
    /// Once, triggered on death: the stack count is the per-hit chance alone.
    OnDeath,
    /// By its cooldown, or its hit time when that is longer.
    Cooldown {
        /// The pass's `Cooldown`.
        cooldown: f64,
        /// The pass's `HitTime`, else its `Time`.
        time: f64,
    },
    /// By its hits per second; a rate of 0 or less counts one hit.
    PerSecond(f64),
}

/// What the average number of an ailment's stacks on the enemy is computed from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StackInputs {
    /// The chance per hit, as a fraction ([`InflictChance::application`]).
    pub application: f64,
    /// The pass's `HitChance`.
    pub hit_chance: f64,
    /// The pass's `DpsMultiplier`.
    pub dps_multiplier: f64,
    /// The ailment's duration.
    pub duration: f64,
    /// How often it is applied.
    pub rate: HitRate,
    /// The active totems for a totem skill.
    pub totems: Option<f64>,
    /// The stacks the config sets on the enemy, used when above 0.
    pub configured: f64,
    /// The most stacks that can be active.
    pub max: f64,
}

/// The average stacks of an ailment on the enemy against the most that can be active.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stacking {
    /// The average number applied while hitting constantly.
    pub stacks: f64,
    /// The most that can be active.
    pub max: f64,
    /// Whether the ailment counts as a single one (`Condition:Single<Ailment>`).
    pub single: bool,
}

impl StackInputs {
    /// The stacking these inputs give.
    #[must_use]
    pub fn stacking(&self) -> Stacking {
        let mut stacks = self.hit_chance / 100.0 * self.application * self.dps_multiplier;
        match self.rate {
            HitRate::OnDeath => {
                return Stacking {
                    stacks,
                    max: self.max,
                    single: false,
                };
            }
            HitRate::Cooldown { cooldown, time } => {
                stacks = stacks * self.duration / lua::max(cooldown, time);
            }
            HitRate::PerSecond(speed) if speed > 0.0 => stacks = stacks * self.duration * speed,
            HitRate::PerSecond(_) => {}
        }
        if let Some(totems) = self.totems {
            stacks *= totems;
        }
        if self.configured > 0.0 {
            stacks = self.configured;
        }
        Stacking {
            stacks,
            max: self.max,
            single: stacks <= 1.0,
        }
    }
}

impl Stacking {
    /// The stacks applied per stack that can be active.
    #[must_use]
    pub fn potential(self) -> f64 {
        self.stacks / self.max
    }

    /// The average roll in percent of the strongest active stacks: the middle of the range,
    /// shifted towards its top once more are applied than can be active.
    #[must_use]
    pub fn roll_average(self) -> f64 {
        if self.potential() > 1.0 {
            (self.stacks - (self.max - 1.0) / 2.0) / (self.stacks + 1.0) * 100.0
        } else {
            50.0
        }
    }

    /// The chance in percent that a crit made one of the active stacks, with `crit_chance`
    /// percent of hits crits.
    #[must_use]
    pub fn crit_chance(self, crit_chance: f64) -> f64 {
        let applications = lua::max(self.potential(), 1.0);
        100.0 * (1.0 - lua::pow(1.0 - crit_chance / 100.0, applications))
    }

    /// The stacks active on average.
    #[must_use]
    pub fn active(self) -> f64 {
        lua::min(self.stacks, self.max)
    }
}

/// The duration of an ailment from its base, its duration modifier, the rate it deals damage at
/// and the enemy's debuff expiry multiplier.
#[must_use]
pub fn duration(base: f64, modifier: f64, rate: f64, debuff: f64) -> f64 {
    base * modifier / rate * debuff
}

/// The damage per second of the strongest application, before the stacks and the cap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AilmentDps {
    /// The base damage per second, the source damage times the ailment's percent per second.
    pub base: f64,
    /// The ailment effect modifier.
    pub effect: f64,
    /// The rate modifier.
    pub rate: f64,
    /// The enemy's effective multiplier.
    pub effective: f64,
}

impl AilmentDps {
    /// The damage per second of `active` stacks, capped at `cap`.
    #[must_use]
    pub fn dps(self, active: f64, cap: f64) -> f64 {
        lua::min(
            self.base * self.effect * self.rate * active * self.effective,
            cap,
        )
    }

    /// The damage per second of ground that deals `percent` of the ailment, capped at `cap`.
    #[must_use]
    pub fn ground(self, percent: f64, cap: f64) -> f64 {
        lua::min(
            self.base * self.effect * self.rate * self.effective * percent / 100.0,
            cap,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(value: f64) -> u64 {
        value.to_bits()
    }

    const fn range(min: f64, max: f64) -> DamageRange {
        DamageRange { min, max }
    }

    #[test]
    fn damaging_ailments_scale_from_their_default_types_only() {
        let scaling = |ailment: DamagingAilment| -> Vec<DamageType> {
            DamageType::ALL
                .into_iter()
                .filter(|&kind| ailment.scales_from(kind))
                .collect()
        };
        assert_eq!(scaling(DamagingAilment::Bleed), [DamageType::Physical]);
        assert_eq!(
            scaling(DamagingAilment::Poison),
            [DamageType::Physical, DamageType::Chaos]
        );
        assert_eq!(scaling(DamagingAilment::Ignite), [DamageType::Fire]);
        let types = DamagingAilment::ALL.map(DamagingAilment::damage_type);
        assert_eq!(
            types,
            [DamageType::Physical, DamageType::Chaos, DamageType::Fire]
        );
        assert_eq!(DamagingAilment::Ignite.to_string(), "Ignite");
    }

    #[test]
    fn source_range_rolls_midpoints_and_halfways_in_pobs_float_order() {
        let source = SourceRange {
            hit: range(0.1, 0.7),
            crit: range(415.0, 622.0),
        };
        assert_eq!(
            source.rolled(50.0),
            SourceDamage {
                hit: 0.1 + ((0.7 - 0.1) * 50.0 / 100.0),
                crit: 518.5
            }
        );
        assert_eq!(bits(source.midpoint().hit), bits((0.1 + 0.7) / 2.0));
        assert_eq!(bits(source.halfway().hit), bits(0.1 + (0.7 - 0.1) / 2.0));
        assert_ne!(bits(source.midpoint().hit), bits(source.halfway().hit));
    }

    #[test]
    fn inflict_chance_per_hit_and_application_differ_in_division_order() {
        let chance = InflictChance {
            on_hit: 21.379_675_034_053_317,
            on_crit: 24.406_528_507_491_73,
        };
        let crit = 7.0;
        let per_hit =
            21.379_675_034_053_317 * (1.0 - 7.0 / 100.0) + 24.406_528_507_491_73 * 7.0 / 100.0;
        assert_eq!(bits(chance.per_hit(crit)), bits(per_hit));
        let application = 21.379_675_034_053_317 / 100.0 * (1.0 - 7.0 / 100.0)
            + 24.406_528_507_491_73 / 100.0 * 7.0 / 100.0;
        assert_eq!(bits(chance.application(crit)), bits(application));
    }

    #[test]
    fn inflict_weights_hit_and_crit_damage_by_their_share_of_applications() {
        let chance = InflictChance {
            on_hit: 20.0,
            on_crit: 40.0,
        };
        let source = SourceDamage {
            hit: 100.0,
            crit: 300.0,
        };
        let inflicted = chance.inflict(50.0, source);
        assert_eq!(inflicted.chance, 30.0);
        assert_eq!(
            bits(inflicted.base),
            bits(100.0 * 10.0 / 30.0 + 300.0 * 20.0 / 30.0)
        );
        let never = InflictChance::default().inflict(10.0, source);
        assert_eq!(never.chance, 0.0);
        assert!(never.base.is_nan());
    }

    #[test]
    fn flammability_adds_other_hits_to_both_chances_and_capped_stops_at_100() {
        let chance = InflictChance {
            on_hit: 10.0,
            on_crit: 30.0,
        };
        let flammable = chance.with_flammability(50.0, 0.5, 8.0);
        assert_eq!(
            flammable,
            InflictChance {
                on_hit: 70.0,
                on_crit: 90.0
            }
        );
        assert_eq!(chance.with_flammability(50.0, 0.1, 8.0), chance);
        let capped = InflictChance {
            on_hit: 99.0,
            on_crit: 130.0,
        }
        .capped();
        assert_eq!(
            capped,
            InflictChance {
                on_hit: 99.0,
                on_crit: 100.0
            }
        );
    }

    #[test]
    fn threshold_chance_adds_base_before_scaling() {
        let mods = ChanceMods {
            base: 5.0,
            increased: 50.0,
            more: 2.0,
        };
        let want = (518.5 / 3426.0 * 20.0 + 5.0) * (1.0 + 50.0 / 100.0) * 2.0;
        assert_eq!(bits(mods.threshold_chance(518.5, 3426.0, 20.0)), bits(want));
    }

    fn inputs(rate: HitRate) -> StackInputs {
        StackInputs {
            application: 0.5,
            hit_chance: 80.0,
            dps_multiplier: 1.0,
            duration: 4.0,
            rate,
            totems: None,
            configured: 0.0,
            max: 1.0,
        }
    }

    #[test]
    fn stacking_counts_applications_over_the_duration_by_rate() {
        let speed = inputs(HitRate::PerSecond(2.0)).stacking();
        assert_eq!(speed.stacks, 0.8 * 0.5 * 4.0 * 2.0);
        assert!(!speed.single);
        let cooldown = inputs(HitRate::Cooldown {
            cooldown: 2.0,
            time: 8.0,
        });
        assert_eq!(cooldown.stacking().stacks, 0.4 * 4.0 / 8.0);
        assert!(cooldown.stacking().single);
        assert_eq!(inputs(HitRate::PerSecond(0.0)).stacking().stacks, 0.4);
    }

    #[test]
    fn stacking_scales_by_totems_then_takes_the_configured_stacks() {
        let totems = StackInputs {
            totems: Some(3.0),
            ..inputs(HitRate::PerSecond(1.0))
        };
        assert_eq!(totems.stacking().stacks, 0.4 * 4.0 * 3.0);
        let configured = StackInputs {
            configured: 0.5,
            ..totems
        };
        assert_eq!(configured.stacking().stacks, 0.5);
        assert!(configured.stacking().single);
    }

    #[test]
    fn stacking_on_death_keeps_the_per_hit_chance_and_is_never_single() {
        let on_death = StackInputs {
            configured: 9.0,
            totems: Some(2.0),
            ..inputs(HitRate::OnDeath)
        };
        let stacking = on_death.stacking();
        assert_eq!(stacking.stacks, 0.4);
        assert!(!stacking.single);
    }

    #[test]
    fn roll_average_is_the_middle_until_stacks_exceed_the_maximum() {
        let below = Stacking {
            stacks: 0.9,
            max: 1.0,
            single: true,
        };
        assert_eq!(below.roll_average(), 50.0);
        assert_eq!(below.active(), 0.9);
        assert_eq!(
            bits(below.crit_chance(7.0)),
            bits(100.0 * (1.0 - (1.0 - 7.0 / 100.0)))
        );
        let over = Stacking {
            stacks: 5.0,
            max: 2.0,
            single: false,
        };
        assert_eq!(over.potential(), 2.5);
        assert_eq!(bits(over.roll_average()), bits((5.0 - 0.5) / 6.0 * 100.0));
        assert_eq!(over.active(), 2.0);
        let want = 100.0 * (1.0 - lua::pow(1.0 - 10.0 / 100.0, 2.5));
        assert_eq!(bits(over.crit_chance(10.0)), bits(want));
    }

    #[test]
    fn dps_and_ground_multiply_in_pobs_order_and_cap() {
        let dps = AilmentDps {
            base: 103.7,
            effect: 1.1,
            rate: 1.25,
            effective: 0.75,
        };
        let want = 103.7 * 1.1 * 1.25 * 0.9 * 0.75;
        assert_eq!(bits(dps.dps(0.9, 35_791_394.0)), bits(want));
        assert_eq!(dps.dps(0.9, 10.0), 10.0);
        let ground = 103.7 * 1.1 * 1.25 * 0.75 * 40.0 / 100.0;
        assert_eq!(bits(dps.ground(40.0, 35_791_394.0)), bits(ground));
        assert_eq!(duration(5.0, 1.2, 1.25, 1.0), 5.0 * 1.2 / 1.25);
    }
}
