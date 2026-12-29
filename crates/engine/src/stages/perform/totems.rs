// Behaviour reference: CalcPerform.lua calcs.perform § totems (lines 1507-1513) @ 868135ae

use tc_core::calc::pob_math::lua;
use tc_core::model::{ModKind, ModName, VarId};

use super::db::Db;
use crate::stages::offence::mods::{Mods, lua_number};
use crate::{ActorRef, CalcError, CfgSel, OutStat, SkillRef, StageCtx};

const LIMITS: [&str; 2] = ["ActiveTotemLimit", "ActiveBallistaLimit"];

/// The totem limit and the totems summoned of the player's totem skills, each from the main
/// skill's mod list as PoB reads it, and the enemy's `TotemsSummoned` multiplier.
pub(super) fn summoned(
    ctx: &mut StageCtx<'_>,
    db: Db,
    main: Option<&SkillRef>,
) -> Result<(), CalcError> {
    let totems = ctx.state().effects().iter();
    let totems = totems.filter(|effect| effect.skill.flags.contains("totem"));
    let count = totems.count();
    ctx.charge_iter(count)?;
    let (Some(main), true) = (main, count > 0 && db.actor == ActorRef::Player) else {
        return Ok(());
    };
    let limit = lua::max(main_limit(ctx, db, main)?, 0.0);
    let summoned = db.override_output(ctx, "TotemsSummoned")?.unwrap_or(limit);
    ctx.set_stat(db.actor, OutStat::ActiveTotemLimit, limit)?;
    ctx.set_stat(db.actor, OutStat::TotemsSummoned, summoned)?;
    let var = VarId::from_pob("TotemsSummoned");
    let held = ctx.state().multiplier(ActorRef::Enemy, &var)?;
    ctx.set_multiplier(ActorRef::Enemy, var, lua::max(summoned, held))
}

/// The main skill's totem limit: its override, else its `BASE` sum times its modifier.
fn main_limit(ctx: &mut StageCtx<'_>, db: Db, main: &SkillRef) -> Result<f64, CalcError> {
    let list = Mods::skill(ctx, main)?;
    let cfg = CfgSel::Skill(main);
    let names: Vec<ModName> = LIMITS.iter().map(|name| ModName::from_pob(name)).collect();
    if let Some(value) = list.override_value(ctx, cfg, &names)? {
        return lua_number(&value).ok_or(CalcError::NotANumber {
            stage: db.stage(),
            stat: "ActiveTotemLimit",
        });
    }
    let base = list.sum(ctx, ModKind::Base, cfg, &names)?;
    let modifier = list.modifier(ctx, cfg, &[ModName::from_pob("ActiveTotemLimit")])?;
    Ok(base * modifier)
}
