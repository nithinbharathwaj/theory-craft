//! A totem skill's placement speed, totem limit, the totems summoned and the totem's life,
//! energy shield, block chance and armour (design note 0034 §2).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § totems (lines 2069-2111)
// @ 868135ae

use tc_core::calc::totem_trap_mine::{totem_life, totem_placement_speed};
use tc_core::model::ModValue;

use super::{Run, mod_names};
use crate::calc_env::whole_u32;
use crate::stages::offence::mods::{Mods, lua_number};
use crate::{ActorRef, CalcError, CfgSel, OutStat, StageCtx};

/// The mod names of the totem limit, whose `BASE` sum and override PoB reads together.
const LIMITS: [&str; 2] = ["ActiveTotemLimit", "ActiveBallistaLimit"];

/// The flat totem stats, each a `BASE` sum.
const FLAT: [(OutStat, &str); 3] = [
    (OutStat::TotemEnergyShield, "TotemEnergyShield"),
    (OutStat::TotemBlockChance, "TotemBlockChance"),
    (OutStat::TotemArmour, "TotemArmour"),
];

/// Runs the totem stats of a skill with the `totem` flag.
pub(super) fn run(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    let base_time = if run.skill_flag(ctx, "ballista")? {
        "BallistaPlacementTime"
    } else {
        "TotemPlacementTime"
    };
    let speed = totem_placement_speed(
        run.sum(ctx, &[base_time])?,
        run.modifier(ctx, &["TotemPlacementSpeed"])?,
        run.action_speed(ctx)?,
    );
    run.set(ctx, OutStat::TotemPlacementSpeed, speed)?;
    run.set(ctx, OutStat::TotemPlacementTime, 1.0 / speed)?;
    let limit = limit(run, ctx)?;
    run.set(ctx, OutStat::ActiveTotemLimit, limit)?;
    let summoned = summoned(ctx)?.unwrap_or(limit);
    run.set(ctx, OutStat::TotemsSummoned, summoned)?;
    let modifier = run.modifier(ctx, &["TotemLife"])?;
    run.set(ctx, OutStat::TotemLifeMod, modifier)?;
    if let Some(life) = life(run, ctx, modifier)? {
        run.set(ctx, OutStat::TotemLife, life)?;
    }
    for (stat, name) in FLAT {
        let value = run.sum(ctx, &[name])?;
        run.set(ctx, stat, value)?;
    }
    Ok(())
}

/// The totem limit: its override, else its `BASE` sum times its modifier.
fn limit(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<f64, CalcError> {
    let names = mod_names(&LIMITS);
    if let Some(value) = run.list.override_value(ctx, run.cfg(), &names)? {
        return lua_number(&value).ok_or(not_a_number("ActiveTotemLimit"));
    }
    Ok(run.sum(ctx, &LIMITS)? * run.modifier(ctx, &["ActiveTotemLimit"])?)
}

/// The player's override of the totems summoned, the config's `TotemsSummoned`.
fn summoned(ctx: &mut StageCtx<'_>) -> Result<Option<f64>, CalcError> {
    let player = Mods::actor(ctx, ActorRef::Player)?;
    let names = mod_names(&["TotemsSummoned"]);
    match player.override_value(ctx, CfgSel::Nil, &names)? {
        Some(ModValue::Number(value)) => Ok(Some(value)),
        Some(_) => Err(not_a_number("TotemsSummoned")),
        None => Ok(None),
    }
}

/// The totem's life from its level's monster ally life and its type's multiplier, once setup
/// has found its totem base; a skill without one is reported by setup.
fn life(run: &Run<'_>, ctx: &StageCtx<'_>, modifier: f64) -> Result<Option<f64>, CalcError> {
    let calc = ctx.skill_calc(&run.at.skill)?;
    let (Some(level), Some(kind)) = (calc.data.number("totemLevel"), calc.skill_totem_id) else {
        return Ok(None);
    };
    let level = whole_u32(level).ok_or(not_a_number("totemLevel"))?;
    let base = run.tables.entry("monsterAllyLifeTable", level)?;
    let multiplier = run.tables.keyed_entry("totemLifeMult", kind)?;
    Ok(Some(totem_life(base, multiplier, modifier)))
}

const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber {
        stage: super::ID,
        stat,
    }
}
