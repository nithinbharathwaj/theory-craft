//! The skill type stats of `calcs.offence`: minions, chains, projectiles, melee range, area,
//! the effect modifiers of auras, reservations, curses, marks and links, and the cooldown.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § Calculate skill type stats
// (lines 1563-2144), calcAreaOfEffect (lines 709-830), calcSkillCooldown (lines 414-438),
// calcWarcryCastTime (lines 440-449) @ 868135ae

use tc_core::calc::area::{area_mod, radius};
use tc_core::calc::pob_math::{helpers, lua};
use tc_core::calc::skill_time::{CooldownInputs, StoredUses, round_up_to_tick};
use tc_core::model::{ModName, ModValue};
use tc_core::stats::Hand;

use super::{
    MINION_DATA, Run, SKILL_TYPE, mod_names, projectiles, timing, totems, traps_mines, unsupported,
};
use crate::{ActorRef, CalcError, CfgSel, OutStat, StageCtx};

/// Runs the skill type stats; the skill's cooldown, if it has one.
pub(super) fn run(
    run: &Run<'_>,
    ctx: &mut StageCtx<'_>,
    tick: f64,
) -> Result<Option<f64>, CalcError> {
    if run.skill_flag(ctx, "minion")? {
        minion(run, ctx)?;
    }
    if run.skill_flag(ctx, "chaining")? {
        projectiles::chains(run, ctx)?;
    }
    if run.skill_flag(ctx, "projectile")? {
        projectiles::projectiles(run, ctx)?;
    }
    if run.skill_flag(ctx, "melee")? {
        projectiles::melee(run, ctx)?;
    }
    let mine_aura = run.skill_flag(ctx, "mine")? && run.has_type(ctx, "Aura")?;
    if run.skill_flag(ctx, "area")? || run.data(ctx, "radius")?.is_some() || mine_aura {
        area(run, ctx)?;
    }
    effects(run, ctx, tick)?;
    let cooldown = cooldown(run, ctx, tick)?;
    if let Some(base) = run.data(ctx, "storedUses")? {
        let uses = base + run.sum(ctx, &["AdditionalCooldownUses"])?;
        run.set(ctx, OutStat::StoredUses, uses)?;
    }
    if run.skill_flag(ctx, "mine")? {
        traps_mines::mine(run, ctx, tick)?;
    }
    if run.skill_flag(ctx, "totem")? {
        totems::run(run, ctx)?;
    }
    if run.skill_flag(ctx, "warcry")? {
        let time = warcry_cast_time(run, ctx, tick)?;
        run.set(ctx, OutStat::WarcryCastTime, time)?;
    }
    for flag in ["brand", "corpse"] {
        if run.skill_flag(ctx, flag)? {
            unsupported(ctx, SKILL_TYPE)?;
        }
    }
    Ok(cooldown)
}

/// `calcWarcryCastTime`: the base time scaled by warcry and action speed, at most one per
/// server tick, and 0 for an instant or autoexerted warcry.
pub(super) fn warcry_cast_time(
    run: &Run<'_>,
    ctx: &mut StageCtx<'_>,
    tick: f64,
) -> Result<f64, CalcError> {
    let base = 1.0 / run.sum(ctx, &["WarcryCastTime"])?;
    let action = run.action_speed(ctx)?;
    let speed = lua::min(base * run.modifier(ctx, &["WarcrySpeed"])? * action, tick);
    let instant = run.flag(ctx, "InstantWarcry")? || run.truthy(ctx, "SupportedByAutoexertion")?;
    Ok(if instant { 0.0 } else { 1.0 / speed })
}

/// The minions a cast summons; the minion limit reads minion data the game data lacks.
fn minion(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    if run.actor() != ActorRef::Minion {
        unsupported(ctx, MINION_DATA)?;
    }
    let name = ModName::from_pob("MinionPerCastCount");
    let count = run.list.val(ctx, run.cfg(), &name)?;
    let count = lua::floor(count);
    run.set(
        ctx,
        OutStat::SummonedMinionsPerCast,
        if count == 0.0 { 1.0 } else { count },
    )
}

/// The hands the skill attacks with, main hand first.
pub(super) fn attacking(run: &Run<'_>, ctx: &StageCtx<'_>) -> Result<Vec<Hand>, CalcError> {
    let mut hands = Vec::with_capacity(2);
    for (hand, flag) in [
        (Hand::MainHand, "weapon1Attack"),
        (Hand::OffHand, "weapon2Attack"),
    ] {
        if run.skill_flag(ctx, flag)? {
            hands.push(hand);
        }
    }
    Ok(hands)
}

/// The area of effect modifier and the primary and secondary radii.
fn area(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    let (increased, more) = run.mods(ctx, &["AreaOfEffect", "AreaOfEffectPrimary"])?;
    let modifier = area_mod(increased, more);
    run.set(ctx, OutStat::AreaOfEffectMod, modifier)?;
    let radius_mod = run.modifier(ctx, &["AreaOfEffectRadius"])?;
    if run.truthy(ctx, "radiusIsWeaponRange")? {
        weapon_radius(run, ctx)?;
    }
    let Some(primary) = run.data(ctx, "radius")? else {
        return Ok(());
    };
    run.set_flag(ctx, "area", true)?;
    let extra = run.data(ctx, "radiusExtra")?.unwrap_or(0.0);
    let base = primary + extra + run.sum(ctx, &["AreaOfEffect"])?;
    let primary = radius(base, modifier, radius_mod);
    run.set(ctx, OutStat::AreaOfEffectRadius, primary)?;
    run.set(ctx, OutStat::AreaOfEffectRadiusMetres, primary / 10.0)?;
    if let Some(secondary) = run.data(ctx, "radiusSecondary")? {
        let (increased, more) = run.mods(ctx, &["AreaOfEffect", "AreaOfEffectSecondary"])?;
        let modifier = area_mod(increased, more);
        run.set(ctx, OutStat::AreaOfEffectModSecondary, modifier)?;
        let secondary = radius(secondary + extra, modifier, radius_mod);
        run.set(ctx, OutStat::AreaOfEffectRadiusSecondary, secondary)?;
        run.set(
            ctx,
            OutStat::AreaOfEffectRadiusSecondaryMetres,
            secondary / 10.0,
        )?;
    }
    if run.data(ctx, "radiusTertiary")?.is_some() {
        unsupported(ctx, SKILL_TYPE)?;
    }
    Ok(())
}

/// `skillData.radius` from the attacking hands' melee ranges; a hand with no range yet, which
/// PoB fails on, is reported.
fn weapon_radius(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    let mut range = 0.0;
    for hand in attacking(run, ctx)? {
        let Some(at) = ctx.weapon_range(run.actor(), hand)? else {
            return unsupported(ctx, SKILL_TYPE);
        };
        range = lua::max(range, at);
    }
    ctx.set_skill_data(&run.at.skill, "radius", ModValue::Number(range + 2.0))
}

/// The effect modifiers of auras, reservations, curses, marks, perfect timing, links and ice
/// crystals, in PoB's order, and the skill types whose stats are reported.
fn effects(run: &Run<'_>, ctx: &mut StageCtx<'_>, tick: f64) -> Result<(), CalcError> {
    if run.has_type(ctx, "Aura")? {
        let names: &[&str] = if run.truthy(ctx, "auraCannotAffectSelf")? {
            &["AuraEffect"]
        } else {
            &["AuraEffect", "SkillAuraEffectOnSelf"]
        };
        let effect = run.modifier(ctx, names)? * run.modifier(ctx, &["Magnitude"])?;
        run.set(ctx, OutStat::AuraEffectMod, effect)?;
    }
    if run.has_type(ctx, "HasReservation")? && !run.has_type(ctx, "ReservationBecomesCost")? {
        reservation(run, ctx)?;
    }
    if run.has_type(ctx, "AppliesCurse")? {
        let effect = run.modifier(ctx, &["CurseEffect"])?;
        run.set(ctx, OutStat::CurseEffectMod, effect)?;
        curse_delay(run, ctx, tick)?;
    }
    effect(run, ctx, "Mark", OutStat::MarkEffectMod, &["MarkEffect"])?;
    if run.has_type(ctx, "PerfectTiming")? {
        let modifier = run.modifier(ctx, &["PerfectTiming"])?;
        let timing = run.sum(ctx, &["PerfectTimingBase"])? * modifier;
        run.set(ctx, OutStat::PerfectTiming, timing)?;
    }
    if run.flag(ctx, "RevivingMinion")? {
        unsupported(ctx, SKILL_TYPE)?;
    }
    if run.has_type(ctx, "Warcry")? {
        warcry_effect(run, ctx, tick)?;
    }
    if run.flag(ctx, "CanCreateHazards")? {
        unsupported(ctx, SKILL_TYPE)?;
    }
    effect(
        run,
        ctx,
        "Link",
        OutStat::LinkEffectMod,
        &["LinkEffect", "BuffEffect"],
    )?;
    if run.has_type(ctx, "GeneratesRemnants")? {
        unsupported(ctx, SKILL_TYPE)?;
    }
    if run.has_type(ctx, "IceCrystal")? {
        let modifier = run.modifier(ctx, &["IceCrystalLife"])?;
        let life = run.sum(ctx, &["IceCrystalLifeBase"])? * modifier;
        run.set(ctx, OutStat::IceCrystalLife, life)?;
    }
    Ok(())
}

/// `stat`, the modifier of `names`, for a skill of type `kind`.
fn effect(
    run: &Run<'_>,
    ctx: &mut StageCtx<'_>,
    kind: &'static str,
    stat: OutStat,
    names: &[&str],
) -> Result<(), CalcError> {
    if run.has_type(ctx, kind)? {
        let effect = run.modifier(ctx, names)?;
        run.set(ctx, stat, effect)?;
    }
    Ok(())
}

fn reservation(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    run.set(ctx, OutStat::SpiritReservedMod, 0.0)?;
    let multiplier = run.modifier(ctx, &["ReservationMultiplier"])?;
    let reserved = run.modifier(ctx, &["SpiritReserved", "Reserved"])?;
    if multiplier > 0.0 && reserved > 0.0 {
        let efficiency = run.modifier(
            ctx,
            &["SpiritReservationEfficiency", "ReservationEfficiency"],
        )?;
        let value = reserved * helpers::floor_to(multiplier, 4.0) / lua::max(0.0, efficiency);
        run.set(ctx, OutStat::SpiritReservedMod, value)?;
    }
    Ok(())
}

fn curse_delay(run: &Run<'_>, ctx: &mut StageCtx<'_>, tick: f64) -> Result<(), CalcError> {
    let activation = run.modifier(ctx, &["CurseActivation"])?;
    let delay = run.modifier(ctx, &["CurseDelay"])?;
    let base = run.data(ctx, "curseDelay")?.unwrap_or(0.0) + run.sum(ctx, &["CurseDelayBase"])?;
    run.set(ctx, OutStat::CurseDelayBase, base)?;
    let seconds = round_up_to_tick(base / activation * delay, tick);
    run.set(ctx, OutStat::CurseDelay, seconds)
}

/// The cooldown of a skill that is not a trap, and the average flags of traps and mines.
fn cooldown(run: &Run<'_>, ctx: &mut StageCtx<'_>, tick: f64) -> Result<Option<f64>, CalcError> {
    let own = run.data(ctx, "cooldown")?;
    let trap = run.skill_flag(ctx, "trap")?;
    if (trap || run.skill_flag(ctx, "mine")?)
        && own.is_none()
        && run.data(ctx, "trapCooldown")?.is_none()
    {
        run.set_flag(ctx, "notAverage", true)?;
        run.set_flag(ctx, "showAverage", false)?;
        ctx.set_skill_data(&run.at.skill, "showAverage", ModValue::Bool(false))?;
    }
    if trap {
        traps_mines::trap(run, ctx, tick)?;
        return Ok(None);
    }
    if own.is_none() && run.sum(ctx, &["CooldownRecovery"])? <= 0.0 {
        return Ok(None);
    }
    if run.sum(ctx, &["CooldownChanceNotConsume"])? > 0.0 {
        unsupported(ctx, super::CONVERSION)?;
    }
    let seconds = cooldown_inputs(run, ctx)?.cooldown(tick).seconds;
    run.set(ctx, OutStat::Cooldown, seconds)?;
    run.set(ctx, OutStat::EffectiveCooldown, seconds)?;
    Ok(Some(seconds))
}

/// What `calcSkillCooldown` reads of the skill.
pub(super) fn cooldown_inputs(
    run: &Run<'_>,
    ctx: &mut StageCtx<'_>,
) -> Result<CooldownInputs, CalcError> {
    let own = run.data(ctx, "cooldown")?;
    let added = run.sum(ctx, &["CooldownRecovery"])?;
    let names = mod_names(&["CooldownRecovery"]);
    let overridden = run.list.override_value(ctx, run.cfg(), &names)?;
    let temporalis = run.sum(ctx, &["CooldownRecoveryFromTemporalis"])?;
    let several = run.data(ctx, "storedUses")?.is_some_and(|uses| uses > 1.0)
        || run
            .data(ctx, "VaalStoredUses")?
            .is_some_and(|uses| uses > 1.0)
        || run.sum(ctx, &["AdditionalCooldownUses"])? > 0.0;
    Ok(CooldownInputs {
        own,
        added,
        temporalis,
        overridden: overridden.as_ref().and_then(super::lua_number),
        recovery: run.modifier(ctx, &["CooldownRecovery"])?,
        stored_uses: if several {
            StoredUses::Several
        } else {
            StoredUses::Single
        },
    })
}

/// `WarcryEffectMod`: the warcry's effect modifier times its uptime, its duration before
/// rounding over its cooldown, at most 1, or 1 with `Condition:WarcryMaxHit`.
fn warcry_effect(run: &Run<'_>, ctx: &mut StageCtx<'_>, tick: f64) -> Result<(), CalcError> {
    let duration = timing::duration(run, ctx)?;
    let cooldown = cooldown_inputs(run, ctx)?.cooldown(tick).seconds;
    let player = super::Mods::actor(ctx, ActorRef::Player)?;
    let max_hit = mod_names(&["Condition:WarcryMaxHit"]);
    let uptime = if player.flag(ctx, CfgSel::Nil, &max_hit)? {
        1.0
    } else {
        lua::min(duration / cooldown, 1.0)
    };
    let effect = run.modifier(ctx, &["WarcryEffect", "BuffEffect"])?;
    run.set(ctx, OutStat::WarcryEffectMod, effect * uptime)
}
