//! Ailments (design note 0024): the enemy's ailment threshold, `offence.ailment_threshold`; per
//! pass, the chance each ailment is inflicted, `offence.ailment_chances`, and what each damaging
//! ailment deals, `offence.damaging_ailments`; then an attack's hands combined,
//! `offence.combine_ailments`. The non-damaging ailments, knockback and stun are
//! `non_damaging`'s.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § ailment flags and thresholds
// (lines 5311-5319) @ 868135ae

mod chances;
mod combine;
mod damaging;
mod non_damaging;
mod source;
mod stats;
#[cfg(test)]
mod tests;

use tc_core::calc::ailment::DamagingAilment;
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::model::ModName;
use tc_data::GameData;

pub use chances::{AilmentChances, AilmentMode};
pub use combine::CombineAilments;
pub use damaging::DamagingAilments;
pub use non_damaging::{
    CombineNonDamaging, NonDamagingChances, NonDamagingEffects, SecondaryChances,
};

use super::mods::Mods;
use super::speed::enemy_of;
use crate::calc_env::whole_u32;
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, CfgSel, InvocationId, OffenceAt, OutFamily, OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.ailment_threshold");

/// PoB's `data.monsterAilmentThresholdTable`.
const THRESHOLDS: &str = "monsterAilmentThresholdTable";

/// The skill flags of every ailment, and impale's, which offence clears before loop C.
const CLEARED_FLAGS: [&str; 7] = [
    "bleed", "poison", "ignite", "chill", "freeze", "shock", "impale",
];

/// PoB's `data.defaultAilmentDamageTypes`.
const DEFAULT_TYPES: &str = "defaultAilmentDamageTypes";

/// The types `ailment` scales from without a mod letting it, and the type it deals, from
/// `data.defaultAilmentDamageTypes`.
fn default_types(
    tables: Tables<'_>,
    ailment: DamagingAilment,
) -> Result<(DamageTypeMap<bool>, DamageType), CalcError> {
    let (scales_from, damage_type) = tables.damage_types(DEFAULT_TYPES, ailment.name())?;
    let damage_type = damage_type.ok_or(CalcError::MissingData {
        table: DEFAULT_TYPES,
        key: ailment.name(),
    })?;
    Ok((scales_from, damage_type))
}

/// The skill condition of a crit, which an ailment's queries set.
const CRITICAL_STRIKE: &str = "CriticalStrike";

fn one(pob: &str) -> [ModName; 1] {
    [ModName::from_pob(pob)]
}

/// The skill-level step before the ailment loop, `offence.ailment_threshold`.
#[derive(Debug)]
pub struct AilmentThreshold {
    base: Option<f64>,
    names: [ModName; 1],
}

impl AilmentThreshold {
    /// The stage against an enemy of `enemy_level`, reading its base threshold from `data`.
    #[must_use]
    pub fn new(data: &GameData, enemy_level: f64) -> Self {
        let tables = Tables::new(data);
        Self {
            base: whole_u32(enemy_level).and_then(|level| tables.entry(THRESHOLDS, level).ok()),
            names: one("EnemyAilmentThreshold"),
        }
    }
}

impl Stage for AilmentThreshold {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::OffenceAilments]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        for flag in CLEARED_FLAGS {
            ctx.set_skill_flag(&at.skill, flag, false)?;
        }
        let base = self.base.ok_or(CalcError::MissingData {
            table: THRESHOLDS,
            key: "[enemyLevel]",
        })?;
        let enemy = Mods::actor(ctx, enemy_of(ctx, at.actor)?)?;
        let threshold = base * enemy.modifier(ctx, CfgSel::Nil, &self.names)?;
        ctx.set_stat(at.actor, OutStat::EnemyAilmentThreshold, threshold)
    }
}
