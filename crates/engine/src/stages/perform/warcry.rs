// Behaviour reference: CalcPerform.lua calcs.perform § warcry power (lines 1458-1466) @ 868135ae

use tc_core::model::{ModKind, VarId};

use super::db::Db;
use crate::stages::setup::new_mod::NewMod;
use crate::{CalcError, OutStat, StageCtx};

const CRY_WOLF_MINIMUM: f64 = 10.0;
const INFINITE: f64 = 999_999.0;

pub(super) fn warcry_power(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let name = OutStat::WarcryPower.pob_name();
    if db.flag(ctx, "CryWolfMinimumPower")? && db.sum(ctx, ModKind::Base, name)? < CRY_WOLF_MINIMUM
    {
        let source = "Minimum Warcry Power from CryWolf";
        let minimum = NewMod::new(name, ModKind::Override, CRY_WOLF_MINIMUM).source(source);
        ctx.add_mod(db.actor, minimum.build())?;
    }
    if db.flag(ctx, "WarcryInfinitePower")? {
        let source = "Warcries have infinite power";
        let infinite = NewMod::new(name, ModKind::Override, INFINITE).source(source);
        ctx.add_mod(db.actor, infinite.build())?;
    }
    let power = match db.override_output(ctx, name)? {
        Some(power) => power,
        None => db.sum(ctx, ModKind::Base, name)?,
    };
    ctx.set_stat(db.actor, OutStat::WarcryPower, power)?;
    ctx.set_multiplier(db.actor, VarId::from_pob(name), power)
}
