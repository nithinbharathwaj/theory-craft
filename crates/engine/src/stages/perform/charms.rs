//! The charm limit and empty charm slots `calcs.perform` counts before the attributes: with no
//! charms equipped, every slot is empty (design note 0004 §6).

// Behaviour reference: CalcPerform.lua calcs.perform § charmLimit and mergeCharms
// (lines 2019-2104) @ 60e8e7c4

use tc_core::calc::pob_math::lua;
use tc_core::model::ModKind;

use super::db::Db;
use crate::{CalcError, OutStat, StageCtx};

/// The most charm slots PoB counts; it caps `CharmLimit` here.
const MAX_CHARM_SLOTS: f64 = 6.0;

/// Writes `CharmLimit` (override, else `BASE` sum, at most 6) and, in combat (`mode_combat`),
/// `EmptyCharms`: that limit, at least 0. M1 equips no charm (setup reports `items`).
pub(super) fn charm_slots(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let limit = match db.override_number(ctx, "CharmLimit")? {
        Some(limit) => limit,
        None => db.sum(ctx, ModKind::Base, "CharmLimit")?,
    };
    let limit = lua::min(limit, MAX_CHARM_SLOTS);
    ctx.set_stat(db.actor, OutStat::CharmLimit, limit)?;
    if db.condition(ctx, "Combat")? {
        ctx.set_stat(db.actor, OutStat::EmptyCharms, lua::max(0.0, limit))?;
    }
    Ok(())
}
