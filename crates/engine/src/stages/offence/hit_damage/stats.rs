//! The pass stats `offence.hit_damage` writes for each damage type.

use tc_core::calc::damage::DamageType;
use tc_core::stats::HandStat;

/// The stats of one damage type.
#[derive(Clone, Copy, Debug)]
pub(super) struct TypeStats {
    pub(super) min_base: HandStat,
    pub(super) max_base: HandStat,
    pub(super) summed_min_base: HandStat,
    pub(super) summed_max_base: HandStat,
    pub(super) stored_combined: HandStat,
}

/// The stats of `kind`.
pub(super) const fn type_stats(kind: DamageType) -> TypeStats {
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
};

const LIGHTNING: TypeStats = TypeStats {
    min_base: HandStat::LightningMinBase,
    max_base: HandStat::LightningMaxBase,
    summed_min_base: HandStat::LightningSummedMinBase,
    summed_max_base: HandStat::LightningSummedMaxBase,
    stored_combined: HandStat::LightningStoredCombinedAvg,
};

const COLD: TypeStats = TypeStats {
    min_base: HandStat::ColdMinBase,
    max_base: HandStat::ColdMaxBase,
    summed_min_base: HandStat::ColdSummedMinBase,
    summed_max_base: HandStat::ColdSummedMaxBase,
    stored_combined: HandStat::ColdStoredCombinedAvg,
};

const FIRE: TypeStats = TypeStats {
    min_base: HandStat::FireMinBase,
    max_base: HandStat::FireMaxBase,
    summed_min_base: HandStat::FireSummedMinBase,
    summed_max_base: HandStat::FireSummedMaxBase,
    stored_combined: HandStat::FireStoredCombinedAvg,
};

const CHAOS: TypeStats = TypeStats {
    min_base: HandStat::ChaosMinBase,
    max_base: HandStat::ChaosMaxBase,
    summed_min_base: HandStat::ChaosSummedMinBase,
    summed_max_base: HandStat::ChaosSummedMaxBase,
    stored_combined: HandStat::ChaosStoredCombinedAvg,
};
