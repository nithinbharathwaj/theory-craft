//! The non-damaging ailments, the buildups against the enemy's poise, knockback and stun (design
//! note 0024 §8): per pass, the legacy and knockback chances before the ailment chances,
//! `offence.secondary_chances`, and the chances of chill, freeze and shock, the buildups and
//! exposure after them, `offence.nondamaging_chances`; then an attack's hands combined,
//! `offence.combine_nondamaging`.

mod chances;
mod combine;
mod secondary;
#[cfg(test)]
mod tests;

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::model::ModName;

pub use chances::NonDamagingChances;
pub use combine::CombineNonDamaging;
pub use secondary::SecondaryChances;

use super::source::AilmentSource;
use crate::stages::setup::tables::Tables;
use crate::{CalcError, HandStat, StageId};

/// PoB's `data.nonDamagingAilment`.
const AILMENT_DATA: &str = "nonDamagingAilment";

/// The sources of the ailment or buildup PoB names `name`: the types its entry of `table` scales
/// from, and the type `data.nonDamagingAilment` associates with it, which `canDoAilment` also
/// accepts.
fn source(
    tables: Tables<'_>,
    table: &'static str,
    name: &'static str,
) -> Result<AilmentSource, CalcError> {
    let (mut scales_from, _) = tables.damage_types(table, name)?;
    if let Some(kind) = tables.member_type(AILMENT_DATA, name, "associatedType")? {
        scales_from[kind] = true;
    }
    Ok(AilmentSource::new(name, scales_from))
}

/// The outputs catalogue, which declares every stat the stages write.
const OUTPUTS: &str = "outputs";

/// The pass stats the source of `name` writes per damage type: its non-crit minimum and the stat
/// PoB names its maximum.
fn type_stats(name: &'static str) -> Result<DamageTypeMap<Option<[HandStat; 2]>>, CalcError> {
    let stat = |kind: DamageType, end: &str| HandStat::from_pob(&format!("{name}{kind}{end}"));
    let stats = DamageTypeMap::from_fn(|kind| Some([stat(kind, "Min")?, stat(kind, "Max")?]));
    if stats.iter().any(|(_, pair)| pair.is_none()) {
        return Err(CalcError::MissingData {
            table: OUTPUTS,
            key: name,
        });
    }
    Ok(stats)
}

fn names<const N: usize>(pob: [&str; N]) -> [ModName; N] {
    pob.map(ModName::from_pob)
}

/// The Lua error PoB raises doing arithmetic on `stat` when it is not a number.
const fn not_a_number(stage: StageId, stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage, stat }
}
