//! The output stats of each damaging ailment.

use tc_core::calc::ailment::DamagingAilment;
use tc_core::calc::damage::DamageType;
use tc_core::stats::{HandStat, OutStat};

/// One damaging ailment's stats: a pass stat with its actor twin, or an actor stat.
#[derive(Debug)]
pub(super) struct AilmentStats {
    pub(super) on_hit: HandStat,
    pub(super) on_crit: HandStat,
    pub(super) chance: (HandStat, OutStat),
    pub(super) dps: (HandStat, OutStat),
    pub(super) damage: (HandStat, OutStat),
    pub(super) total_dps: (HandStat, OutStat),
    pub(super) stacks_max: (HandStat, OutStat),
    pub(super) per_hit: OutStat,
    pub(super) duration: OutStat,
    pub(super) potential: OutStat,
    pub(super) potential_percent: OutStat,
    pub(super) roll_average: OutStat,
    pub(super) magnitude: OutStat,
    pub(super) eff_mult: OutStat,
    pub(super) unmitigated: OutStat,
}

const BLEED: AilmentStats = AilmentStats {
    on_hit: HandStat::BleedChanceOnHit,
    on_crit: HandStat::BleedChanceOnCrit,
    chance: (HandStat::BleedChance, OutStat::BleedChance),
    dps: (HandStat::BleedDPS, OutStat::BleedDPS),
    damage: (HandStat::BleedDamage, OutStat::BleedDamage),
    total_dps: (HandStat::TotalBleedDPS, OutStat::TotalBleedDPS),
    stacks_max: (HandStat::BleedStacksMax, OutStat::BleedStacksMax),
    per_hit: OutStat::BleedChancePerHit,
    duration: OutStat::BleedDuration,
    potential: OutStat::BleedStackPotential,
    potential_percent: OutStat::BleedStackPotentialPercent,
    roll_average: OutStat::BleedRollAverage,
    magnitude: OutStat::BleedMagnitudeEffect,
    eff_mult: OutStat::BleedEffMult,
    unmitigated: OutStat::BleedUnmitigatedDamage,
};

const POISON: AilmentStats = AilmentStats {
    on_hit: HandStat::PoisonChanceOnHit,
    on_crit: HandStat::PoisonChanceOnCrit,
    chance: (HandStat::PoisonChance, OutStat::PoisonChance),
    dps: (HandStat::PoisonDPS, OutStat::PoisonDPS),
    damage: (HandStat::PoisonDamage, OutStat::PoisonDamage),
    total_dps: (HandStat::TotalPoisonDPS, OutStat::TotalPoisonDPS),
    stacks_max: (HandStat::PoisonStacksMax, OutStat::PoisonStacksMax),
    per_hit: OutStat::PoisonChancePerHit,
    duration: OutStat::PoisonDuration,
    potential: OutStat::PoisonStackPotential,
    potential_percent: OutStat::PoisonStackPotentialPercent,
    roll_average: OutStat::PoisonRollAverage,
    magnitude: OutStat::PoisonMagnitudeEffect,
    eff_mult: OutStat::PoisonEffMult,
    unmitigated: OutStat::PoisonUnmitigatedDamage,
};

const IGNITE: AilmentStats = AilmentStats {
    on_hit: HandStat::IgniteChanceOnHit,
    on_crit: HandStat::IgniteChanceOnCrit,
    chance: (HandStat::IgniteChance, OutStat::IgniteChance),
    dps: (HandStat::IgniteDPS, OutStat::IgniteDPS),
    damage: (HandStat::IgniteDamage, OutStat::IgniteDamage),
    total_dps: (HandStat::TotalIgniteDPS, OutStat::TotalIgniteDPS),
    stacks_max: (HandStat::IgniteStacksMax, OutStat::IgniteStacksMax),
    per_hit: OutStat::IgniteChancePerHit,
    duration: OutStat::IgniteDuration,
    potential: OutStat::IgniteStackPotential,
    potential_percent: OutStat::IgniteStackPotentialPercent,
    roll_average: OutStat::IgniteRollAverage,
    magnitude: OutStat::IgniteMagnitudeEffect,
    eff_mult: OutStat::IgniteEffMult,
    unmitigated: OutStat::IgniteUnmitigatedDamage,
};

/// The stats of `ailment`.
pub(super) const fn stats(ailment: DamagingAilment) -> &'static AilmentStats {
    match ailment {
        DamagingAilment::Bleed => &BLEED,
        DamagingAilment::Poison => &POISON,
        DamagingAilment::Ignite => &IGNITE,
    }
}

/// The pass stats holding the non-crit range of `kind` that `ailment` scales from, where the
/// outputs declare them.
pub(super) const fn range(ailment: DamagingAilment, kind: DamageType) -> Option<[HandStat; 2]> {
    let stats = match (ailment, kind) {
        (DamagingAilment::Bleed, DamageType::Physical) => {
            [HandStat::BleedPhysicalMin, HandStat::BleedPhysicalMax]
        }
        (DamagingAilment::Bleed, DamageType::Lightning) => {
            [HandStat::BleedLightningMin, HandStat::BleedLightningMax]
        }
        (DamagingAilment::Bleed, DamageType::Cold) => {
            [HandStat::BleedColdMin, HandStat::BleedColdMax]
        }
        (DamagingAilment::Bleed, DamageType::Fire) => {
            [HandStat::BleedFireMin, HandStat::BleedFireMax]
        }
        (DamagingAilment::Bleed, DamageType::Chaos) => {
            [HandStat::BleedChaosMin, HandStat::BleedChaosMax]
        }
        (DamagingAilment::Ignite, DamageType::Physical) => {
            [HandStat::IgnitePhysicalMin, HandStat::IgnitePhysicalMax]
        }
        (DamagingAilment::Ignite, DamageType::Lightning) => {
            [HandStat::IgniteLightningMin, HandStat::IgniteLightningMax]
        }
        (DamagingAilment::Ignite, DamageType::Cold) => {
            [HandStat::IgniteColdMin, HandStat::IgniteColdMax]
        }
        (DamagingAilment::Ignite, DamageType::Fire) => {
            [HandStat::IgniteFireMin, HandStat::IgniteFireMax]
        }
        (DamagingAilment::Ignite, DamageType::Chaos) => {
            [HandStat::IgniteChaosMin, HandStat::IgniteChaosMax]
        }
        (DamagingAilment::Poison, _) => return None,
    };
    Some(stats)
}
