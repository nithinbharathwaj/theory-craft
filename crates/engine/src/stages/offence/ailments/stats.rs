//! The output stats of each damaging ailment.

use tc_core::calc::ailment::DamagingAilment;
use tc_core::calc::damage::DamageType;
use tc_core::stats::HandStat;

/// One damaging ailment's stats.
#[derive(Debug)]
pub(super) struct AilmentStats {
    pub(super) on_hit: HandStat,
    pub(super) on_crit: HandStat,
}

const BLEED: AilmentStats = AilmentStats {
    on_hit: HandStat::BleedChanceOnHit,
    on_crit: HandStat::BleedChanceOnCrit,
};

const POISON: AilmentStats = AilmentStats {
    on_hit: HandStat::PoisonChanceOnHit,
    on_crit: HandStat::PoisonChanceOnCrit,
};

const IGNITE: AilmentStats = AilmentStats {
    on_hit: HandStat::IgniteChanceOnHit,
    on_crit: HandStat::IgniteChanceOnCrit,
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
        (DamagingAilment::Bleed | DamagingAilment::Poison, _) => return None,
    };
    Some(stats)
}
