//! The outputs the leech stages write for each resource.

use tc_core::calc::damage::DamageType;
use tc_core::calc::leech::Resource;
use tc_core::stats::{HandStat, OutStat};

/// An average, minimum and maximum amount.
#[derive(Clone, Copy, Debug)]
pub(super) struct RangeStats {
    pub(super) average: HandStat,
    pub(super) min: HandStat,
    pub(super) max: HandStat,
}

/// The pass outputs of one resource.
#[derive(Clone, Copy, Debug)]
pub(super) struct PassStats {
    /// `<Res>LeechFrom<Type>`, in `dmgTypeList` order.
    pub(super) from: [HandStat; 5],
    pub(super) hit: RangeStats,
    pub(super) crit: RangeStats,
    pub(super) instant: HandStat,
    pub(super) duration: HandStat,
    pub(super) instances: HandStat,
    pub(super) amount_average: HandStat,
    pub(super) active_instances: HandStat,
    pub(super) crit_active_chance: HandStat,
    pub(super) base_effective: HandStat,
    pub(super) base_min: HandStat,
    pub(super) base_max: HandStat,
    pub(super) on_hit: HandStat,
    pub(super) on_hit_rate: HandStat,
    pub(super) on_kill: HandStat,
    pub(super) enemy_regen: HandStat,
}

impl PassStats {
    /// `<Res>LeechFrom<Type>` of `kind`.
    pub(super) const fn leech_from(&self, kind: DamageType) -> HandStat {
        let [physical, lightning, cold, fire, chaos] = self.from;
        match kind {
            DamageType::Physical => physical,
            DamageType::Lightning => lightning,
            DamageType::Cold => cold,
            DamageType::Fire => fire,
            DamageType::Chaos => chaos,
        }
    }
}

/// The combined outputs of one resource.
#[derive(Clone, Copy, Debug)]
pub(super) struct CombinedStats {
    pub(super) instant: OutStat,
    pub(super) amount_average: OutStat,
    pub(super) duration: OutStat,
    pub(super) instances: OutStat,
    pub(super) amount_instant: OutStat,
    pub(super) rate_instant: OutStat,
    pub(super) rate_over_time: OutStat,
    pub(super) amount_total: OutStat,
    pub(super) rate_total: OutStat,
    pub(super) amount_per_hit: OutStat,
    pub(super) gain_rate: OutStat,
    pub(super) gain_per_hit: OutStat,
    pub(super) on_hit: OutStat,
    pub(super) on_hit_rate: OutStat,
    pub(super) hit_min: OutStat,
    pub(super) hit_max: OutStat,
    pub(super) crit_min: OutStat,
    pub(super) crit_max: OutStat,
}

/// The pass outputs of `resource`.
pub(super) const fn pass(resource: Resource) -> &'static PassStats {
    match resource {
        Resource::Life => &LIFE,
        Resource::Mana => &MANA,
        Resource::EnergyShield => &ENERGY_SHIELD,
    }
}

/// The combined outputs of `resource`.
pub(super) const fn combined(resource: Resource) -> &'static CombinedStats {
    match resource {
        Resource::Life => &LIFE_COMBINED,
        Resource::Mana => &MANA_COMBINED,
        Resource::EnergyShield => &ENERGY_SHIELD_COMBINED,
    }
}

const LIFE: PassStats = PassStats {
    from: [
        HandStat::LifeLeechFromPhysical,
        HandStat::LifeLeechFromLightning,
        HandStat::LifeLeechFromCold,
        HandStat::LifeLeechFromFire,
        HandStat::LifeLeechFromChaos,
    ],
    hit: RangeStats {
        average: HandStat::LifeLeechAmountHitAvg,
        min: HandStat::LifeLeechAmountHitMin,
        max: HandStat::LifeLeechAmountHitMax,
    },
    crit: RangeStats {
        average: HandStat::LifeLeechAmountCritAvg,
        min: HandStat::LifeLeechAmountCritMin,
        max: HandStat::LifeLeechAmountCritMax,
    },
    instant: HandStat::LifeLeechInstantProportion,
    duration: HandStat::LifeLeechDuration,
    instances: HandStat::LifeLeechInstances,
    amount_average: HandStat::LifeLeechAmountAvg,
    active_instances: HandStat::LifeLeechActiveInstances,
    crit_active_chance: HandStat::LifeLeechCritActiveChance,
    base_effective: HandStat::LifeLeechBaseEffective,
    base_min: HandStat::LifeLeechBaseMin,
    base_max: HandStat::LifeLeechBaseMax,
    on_hit: HandStat::LifeOnHit,
    on_hit_rate: HandStat::LifeOnHitRate,
    on_kill: HandStat::LifeOnKill,
    enemy_regen: HandStat::EnemyLifeRegen,
};

const MANA: PassStats = PassStats {
    from: [
        HandStat::ManaLeechFromPhysical,
        HandStat::ManaLeechFromLightning,
        HandStat::ManaLeechFromCold,
        HandStat::ManaLeechFromFire,
        HandStat::ManaLeechFromChaos,
    ],
    hit: RangeStats {
        average: HandStat::ManaLeechAmountHitAvg,
        min: HandStat::ManaLeechAmountHitMin,
        max: HandStat::ManaLeechAmountHitMax,
    },
    crit: RangeStats {
        average: HandStat::ManaLeechAmountCritAvg,
        min: HandStat::ManaLeechAmountCritMin,
        max: HandStat::ManaLeechAmountCritMax,
    },
    instant: HandStat::ManaLeechInstantProportion,
    duration: HandStat::ManaLeechDuration,
    instances: HandStat::ManaLeechInstances,
    amount_average: HandStat::ManaLeechAmountAvg,
    active_instances: HandStat::ManaLeechActiveInstances,
    crit_active_chance: HandStat::ManaLeechCritActiveChance,
    base_effective: HandStat::ManaLeechBaseEffective,
    base_min: HandStat::ManaLeechBaseMin,
    base_max: HandStat::ManaLeechBaseMax,
    on_hit: HandStat::ManaOnHit,
    on_hit_rate: HandStat::ManaOnHitRate,
    on_kill: HandStat::ManaOnKill,
    enemy_regen: HandStat::EnemyManaRegen,
};

const ENERGY_SHIELD: PassStats = PassStats {
    from: [
        HandStat::EnergyShieldLeechFromPhysical,
        HandStat::EnergyShieldLeechFromLightning,
        HandStat::EnergyShieldLeechFromCold,
        HandStat::EnergyShieldLeechFromFire,
        HandStat::EnergyShieldLeechFromChaos,
    ],
    hit: RangeStats {
        average: HandStat::EnergyShieldLeechAmountHitAvg,
        min: HandStat::EnergyShieldLeechAmountHitMin,
        max: HandStat::EnergyShieldLeechAmountHitMax,
    },
    crit: RangeStats {
        average: HandStat::EnergyShieldLeechAmountCritAvg,
        min: HandStat::EnergyShieldLeechAmountCritMin,
        max: HandStat::EnergyShieldLeechAmountCritMax,
    },
    instant: HandStat::EnergyShieldLeechInstantProportion,
    duration: HandStat::EnergyShieldLeechDuration,
    instances: HandStat::EnergyShieldLeechInstances,
    amount_average: HandStat::EnergyShieldLeechAmountAvg,
    active_instances: HandStat::EnergyShieldLeechActiveInstances,
    crit_active_chance: HandStat::EnergyShieldLeechCritActiveChance,
    base_effective: HandStat::EnergyShieldLeechBaseEffective,
    base_min: HandStat::EnergyShieldLeechBaseMin,
    base_max: HandStat::EnergyShieldLeechBaseMax,
    on_hit: HandStat::EnergyShieldOnHit,
    on_hit_rate: HandStat::EnergyShieldOnHitRate,
    on_kill: HandStat::EnergyShieldOnKill,
    enemy_regen: HandStat::EnemyEnergyShieldRegen,
};

const LIFE_COMBINED: CombinedStats = CombinedStats {
    instant: OutStat::LifeLeechInstantProportion,
    amount_average: OutStat::LifeLeechAmountAvg,
    duration: OutStat::LifeLeechDuration,
    instances: OutStat::LifeLeechInstances,
    amount_instant: OutStat::LifeLeechAmountInstant,
    rate_instant: OutStat::LifeLeechRateInstant,
    rate_over_time: OutStat::LifeLeechRateOverTime,
    amount_total: OutStat::LifeLeechAmountTotal,
    rate_total: OutStat::LifeLeechRateTotal,
    amount_per_hit: OutStat::LifeLeechAmountPerHit,
    gain_rate: OutStat::LifeLeechGainRate,
    gain_per_hit: OutStat::LifeLeechGainPerHit,
    on_hit: OutStat::LifeOnHit,
    on_hit_rate: OutStat::LifeOnHitRate,
    hit_min: OutStat::LifeLeechAmountHitMin,
    hit_max: OutStat::LifeLeechAmountHitMax,
    crit_min: OutStat::LifeLeechAmountCritMin,
    crit_max: OutStat::LifeLeechAmountCritMax,
};

const MANA_COMBINED: CombinedStats = CombinedStats {
    instant: OutStat::ManaLeechInstantProportion,
    amount_average: OutStat::ManaLeechAmountAvg,
    duration: OutStat::ManaLeechDuration,
    instances: OutStat::ManaLeechInstances,
    amount_instant: OutStat::ManaLeechAmountInstant,
    rate_instant: OutStat::ManaLeechRateInstant,
    rate_over_time: OutStat::ManaLeechRateOverTime,
    amount_total: OutStat::ManaLeechAmountTotal,
    rate_total: OutStat::ManaLeechRateTotal,
    amount_per_hit: OutStat::ManaLeechAmountPerHit,
    gain_rate: OutStat::ManaLeechGainRate,
    gain_per_hit: OutStat::ManaLeechGainPerHit,
    on_hit: OutStat::ManaOnHit,
    on_hit_rate: OutStat::ManaOnHitRate,
    hit_min: OutStat::ManaLeechAmountHitMin,
    hit_max: OutStat::ManaLeechAmountHitMax,
    crit_min: OutStat::ManaLeechAmountCritMin,
    crit_max: OutStat::ManaLeechAmountCritMax,
};

const ENERGY_SHIELD_COMBINED: CombinedStats = CombinedStats {
    instant: OutStat::EnergyShieldLeechInstantProportion,
    amount_average: OutStat::EnergyShieldLeechAmountAvg,
    duration: OutStat::EnergyShieldLeechDuration,
    instances: OutStat::EnergyShieldLeechInstances,
    amount_instant: OutStat::EnergyShieldLeechAmountInstant,
    rate_instant: OutStat::EnergyShieldLeechRateInstant,
    rate_over_time: OutStat::EnergyShieldLeechRateOverTime,
    amount_total: OutStat::EnergyShieldLeechAmountTotal,
    rate_total: OutStat::EnergyShieldLeechRateTotal,
    amount_per_hit: OutStat::EnergyShieldLeechAmountPerHit,
    gain_rate: OutStat::EnergyShieldLeechGainRate,
    gain_per_hit: OutStat::EnergyShieldLeechGainPerHit,
    on_hit: OutStat::EnergyShieldOnHit,
    on_hit_rate: OutStat::EnergyShieldOnHitRate,
    hit_min: OutStat::EnergyShieldLeechAmountHitMin,
    hit_max: OutStat::EnergyShieldLeechAmountHitMax,
    crit_min: OutStat::EnergyShieldLeechAmountCritMin,
    crit_max: OutStat::EnergyShieldLeechAmountCritMax,
};
