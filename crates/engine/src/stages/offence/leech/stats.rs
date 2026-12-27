//! The outputs the leech stages write for each resource.

use tc_core::calc::damage::DamageType;
use tc_core::calc::leech::Resource;
use tc_core::stats::HandStat;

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

/// The pass outputs of `resource`.
pub(super) const fn pass(resource: Resource) -> &'static PassStats {
    match resource {
        Resource::Life => &LIFE,
        Resource::Mana => &MANA,
        Resource::EnergyShield => &ENERGY_SHIELD,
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
