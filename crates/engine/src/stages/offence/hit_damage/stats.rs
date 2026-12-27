//! The pass stats `offence.hit_damage` writes for each damage type.

use tc_core::calc::damage::DamageType;
use tc_core::stats::HandStat;

/// The stats of one damage type.
#[derive(Clone, Copy, Debug)]
pub(in crate::stages::offence) struct TypeStats {
    pub(in crate::stages::offence) min_base: HandStat,
    pub(in crate::stages::offence) max_base: HandStat,
    pub(in crate::stages::offence) summed_min_base: HandStat,
    pub(in crate::stages::offence) summed_max_base: HandStat,
    pub(in crate::stages::offence) stored_combined: HandStat,
    pub(in crate::stages::offence) stored_crit: RangeStats,
    pub(in crate::stages::offence) stored_hit: RangeStats,
    pub(in crate::stages::offence) eff_mult: HandStat,
    pub(in crate::stages::offence) crit: RangeStats,
    pub(in crate::stages::offence) hit: RangeStats,
}

/// The range and average of one inner pass.
#[derive(Clone, Copy, Debug)]
pub(in crate::stages::offence) struct RangeStats {
    pub(in crate::stages::offence) min: HandStat,
    pub(in crate::stages::offence) max: HandStat,
    pub(in crate::stages::offence) average: HandStat,
}

/// The stats of `kind`.
pub(in crate::stages::offence) const fn type_stats(kind: DamageType) -> TypeStats {
    match kind {
        DamageType::Physical => PHYSICAL,
        DamageType::Lightning => LIGHTNING,
        DamageType::Cold => COLD,
        DamageType::Fire => FIRE,
        DamageType::Chaos => CHAOS,
    }
}

const PHYSICAL: TypeStats = TypeStats {
    min_base: HandStat::PhysicalMinBase,
    max_base: HandStat::PhysicalMaxBase,
    summed_min_base: HandStat::PhysicalSummedMinBase,
    summed_max_base: HandStat::PhysicalSummedMaxBase,
    stored_combined: HandStat::PhysicalStoredCombinedAvg,
    stored_crit: RangeStats {
        min: HandStat::PhysicalStoredCritMin,
        max: HandStat::PhysicalStoredCritMax,
        average: HandStat::PhysicalStoredCritAvg,
    },
    stored_hit: RangeStats {
        min: HandStat::PhysicalStoredHitMin,
        max: HandStat::PhysicalStoredHitMax,
        average: HandStat::PhysicalStoredHitAvg,
    },
    eff_mult: HandStat::PhysicalEffMult,
    crit: RangeStats {
        min: HandStat::PhysicalCritMin,
        max: HandStat::PhysicalCritMax,
        average: HandStat::PhysicalCritAverage,
    },
    hit: RangeStats {
        min: HandStat::PhysicalMin,
        max: HandStat::PhysicalMax,
        average: HandStat::PhysicalHitAverage,
    },
};

const LIGHTNING: TypeStats = TypeStats {
    min_base: HandStat::LightningMinBase,
    max_base: HandStat::LightningMaxBase,
    summed_min_base: HandStat::LightningSummedMinBase,
    summed_max_base: HandStat::LightningSummedMaxBase,
    stored_combined: HandStat::LightningStoredCombinedAvg,
    stored_crit: RangeStats {
        min: HandStat::LightningStoredCritMin,
        max: HandStat::LightningStoredCritMax,
        average: HandStat::LightningStoredCritAvg,
    },
    stored_hit: RangeStats {
        min: HandStat::LightningStoredHitMin,
        max: HandStat::LightningStoredHitMax,
        average: HandStat::LightningStoredHitAvg,
    },
    eff_mult: HandStat::LightningEffMult,
    crit: RangeStats {
        min: HandStat::LightningCritMin,
        max: HandStat::LightningCritMax,
        average: HandStat::LightningCritAverage,
    },
    hit: RangeStats {
        min: HandStat::LightningMin,
        max: HandStat::LightningMax,
        average: HandStat::LightningHitAverage,
    },
};

const COLD: TypeStats = TypeStats {
    min_base: HandStat::ColdMinBase,
    max_base: HandStat::ColdMaxBase,
    summed_min_base: HandStat::ColdSummedMinBase,
    summed_max_base: HandStat::ColdSummedMaxBase,
    stored_combined: HandStat::ColdStoredCombinedAvg,
    stored_crit: RangeStats {
        min: HandStat::ColdStoredCritMin,
        max: HandStat::ColdStoredCritMax,
        average: HandStat::ColdStoredCritAvg,
    },
    stored_hit: RangeStats {
        min: HandStat::ColdStoredHitMin,
        max: HandStat::ColdStoredHitMax,
        average: HandStat::ColdStoredHitAvg,
    },
    eff_mult: HandStat::ColdEffMult,
    crit: RangeStats {
        min: HandStat::ColdCritMin,
        max: HandStat::ColdCritMax,
        average: HandStat::ColdCritAverage,
    },
    hit: RangeStats {
        min: HandStat::ColdMin,
        max: HandStat::ColdMax,
        average: HandStat::ColdHitAverage,
    },
};

const FIRE: TypeStats = TypeStats {
    min_base: HandStat::FireMinBase,
    max_base: HandStat::FireMaxBase,
    summed_min_base: HandStat::FireSummedMinBase,
    summed_max_base: HandStat::FireSummedMaxBase,
    stored_combined: HandStat::FireStoredCombinedAvg,
    stored_crit: RangeStats {
        min: HandStat::FireStoredCritMin,
        max: HandStat::FireStoredCritMax,
        average: HandStat::FireStoredCritAvg,
    },
    stored_hit: RangeStats {
        min: HandStat::FireStoredHitMin,
        max: HandStat::FireStoredHitMax,
        average: HandStat::FireStoredHitAvg,
    },
    eff_mult: HandStat::FireEffMult,
    crit: RangeStats {
        min: HandStat::FireCritMin,
        max: HandStat::FireCritMax,
        average: HandStat::FireCritAverage,
    },
    hit: RangeStats {
        min: HandStat::FireMin,
        max: HandStat::FireMax,
        average: HandStat::FireHitAverage,
    },
};

const CHAOS: TypeStats = TypeStats {
    min_base: HandStat::ChaosMinBase,
    max_base: HandStat::ChaosMaxBase,
    summed_min_base: HandStat::ChaosSummedMinBase,
    summed_max_base: HandStat::ChaosSummedMaxBase,
    stored_combined: HandStat::ChaosStoredCombinedAvg,
    stored_crit: RangeStats {
        min: HandStat::ChaosStoredCritMin,
        max: HandStat::ChaosStoredCritMax,
        average: HandStat::ChaosStoredCritAvg,
    },
    stored_hit: RangeStats {
        min: HandStat::ChaosStoredHitMin,
        max: HandStat::ChaosStoredHitMax,
        average: HandStat::ChaosStoredHitAvg,
    },
    eff_mult: HandStat::ChaosEffMult,
    crit: RangeStats {
        min: HandStat::ChaosCritMin,
        max: HandStat::ChaosCritMax,
        average: HandStat::ChaosCritAverage,
    },
    hit: RangeStats {
        min: HandStat::ChaosMin,
        max: HandStat::ChaosMax,
        average: HandStat::ChaosHitAverage,
    },
};
