//! The charm slots `calcs.perform` counts before the attributes: with no charms equipped, every
//! slot is empty (design note 0004 §6).

// Behaviour reference: CalcPerform.lua calcs.perform § charmLimit and mergeCharms
// (lines 2019-2104) @ 60e8e7c4

use tc_core::calc::pob_math::lua;
use tc_core::model::ModKind;

use super::db::Db;
use crate::{CalcError, OutStat, StageCtx};

/// The most charm slots PoB counts.
const MAX_CHARM_SLOTS: f64 = 6.0;

/// In combat (`mode_combat`, the `Combat` condition), writes `EmptyCharms`: the `CharmLimit`
/// override, else its `BASE` sum, at most 3. M1 equips no charm (setup reports `items`), so no
/// slot is used.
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
