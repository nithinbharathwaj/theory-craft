//! A trap's throwing speed, count, cooldown and trigger radius, and a mine's laying speed,
//! count, detonation and aura radius (design note 0034 §2).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § traps (lines 1892-1958), mines
// (lines 2001-2068) @ 868135ae

use tc_core::calc::area::{area_mod, radius};
use tc_core::calc::pob_math::lua;
use tc_core::calc::totem_trap_mine::{mine_laying_speed, throwing_speed, trap_cooldown};
use tc_core::model::ModValue;

use super::{Run, player_override, skill_types};
use crate::{CalcError, OutStat, StageCtx};

/// One of the two placements: its mod names and outputs.
struct Placement {
    time: &'static str,
    time_modifier: &'static str,
    speed: &'static str,
    count: &'static str,
    speed_stat: OutStat,
    count_stat: OutStat,
    time_stat: OutStat,
}

const TRAP: Placement = Placement {
    time: "TrapThrowingTime",
    time_modifier: "SkillTrapThrowingTime",
    speed: "TrapThrowingSpeed",
    count: "TrapThrowCount",
    speed_stat: OutStat::TrapThrowingSpeed,
    count_stat: OutStat::TrapThrowCount,
    time_stat: OutStat::TrapThrowingTime,
};

const MINE: Placement = Placement {
    time: "MineLayingTime",
    time_modifier: "SkillMineThrowingTime",
    speed: "MineLayingSpeed",
    count: "MineThrowCount",
    speed_stat: OutStat::MineLayingSpeed,
    count_stat: OutStat::MineThrowCount,
    time_stat: OutStat::MineLayingTime,
};

/// The trap stats of a skill with the `trap` flag.
pub(super) fn trap(run: &Run<'_>, ctx: &mut StageCtx<'_>, tick: f64) -> Result<(), CalcError> {
    let (time, count) = place(run, ctx, tick, &TRAP)?;
    set_time_override(run, ctx, time / count)?;
    let own = match run.data(ctx, "trapCooldown")? {
        Some(cooldown) => Some(cooldown),
        None => run.data(ctx, "cooldown")?,
    };
    if let Some(base) = own {
        let temporalis = run.sum(ctx, &["CooldownRecoveryFromTemporalis"])?;
        let recovery = run.modifier(ctx, &["CooldownRecovery"])?;
        let cooldown = trap_cooldown(base, temporalis, recovery, tick);
        run.set(ctx, OutStat::TrapCooldown, cooldown)?;
    } else if run.sum(ctx, &["CooldownRecovery"])? > 0.0 {
        let cooldown = skill_types::cooldown_inputs(run, ctx)?
            .cooldown(tick)
            .seconds;
        run.set(ctx, OutStat::TrapCooldown, cooldown)?;
    }
    let (inc, more) = run.mods(ctx, &["TrapTriggerAreaOfEffect"])?;
    let trigger = radius(
        run.constant("TrapTriggerRadiusBase")?,
        area_mod(inc, more),
        1.0,
    );
    run.set(ctx, OutStat::TrapTriggerRadius, trigger)?;
    run.set(ctx, OutStat::TrapTriggerRadiusMetre, trigger / 10.0)
}

/// The mine stats of a skill with the `mine` flag, after its cooldown and area.
pub(super) fn mine(run: &Run<'_>, ctx: &mut StageCtx<'_>, tick: f64) -> Result<(), CalcError> {
    let (time, count) = place(run, ctx, tick, &MINE)?;
    let per_mine = time / count;
    let per_use = if run.skill_flag(ctx, "trap")? {
        let traps = run.stat(ctx, OutStat::TrapThrowCount)?;
        per_mine / traps
    } else {
        per_mine
    };
    set_time_override(run, ctx, per_use)?;
    let (inc, more) = run.mods(ctx, &["MineDetonationAreaOfEffect"])?;
    let base = run.constant("MineDetonationRadiusBase")?;
    let detonation = radius(base, area_mod(inc, more), 1.0);
    run.set(ctx, OutStat::MineDetonationRadius, detonation)?;
    run.set(ctx, OutStat::MineDetonationRadiusMetre, detonation / 10.0)?;
    if run.has_type(ctx, "Aura")? {
        let area = run.stat(ctx, OutStat::AreaOfEffectMod)?;
        let aura = radius(run.constant("MineAuraRadiusBase")?, area, 1.0);
        run.set(ctx, OutStat::MineAuraRadius, aura)?;
        run.set(ctx, OutStat::MineAuraRadiusMetre, aura / 10.0)?;
    }
    Ok(())
}

/// The speed, count and time of `placement`; the time and the count.
fn place(
    run: &Run<'_>,
    ctx: &mut StageCtx<'_>,
    tick: f64,
    placement: &Placement,
) -> Result<(f64, f64), CalcError> {
    let mut speed = throwing_speed(
        run.sum(ctx, &[placement.time])?,
        run.modifier(ctx, &[placement.time_modifier])?,
        run.modifier(ctx, &[placement.speed])?,
        run.action_speed(ctx)?,
    );
    let base = run.sum(ctx, &[placement.count])?;
    let mut count = if base == 0.0 {
        0.0
    } else {
        base * run.modifier(ctx, &[placement.count])?
    };
    if run.data(ctx, "trapCooldown")?.is_some() || run.data(ctx, "cooldown")?.is_some() {
        count = 1.0;
    }
    let count = player_override(ctx, placement.count)?.unwrap_or(count);
    run.set(ctx, placement.count_stat, count)?;
    if placement.speed_stat == OutStat::MineLayingSpeed {
        speed = mine_laying_speed(speed, count);
    }
    let speed = lua::min(speed, tick);
    run.set(ctx, placement.speed_stat, speed)?;
    run.set(ctx, placement.time_stat, 1.0 / speed)?;
    Ok((1.0 / speed, count))
}

fn set_time_override(run: &Run<'_>, ctx: &mut StageCtx<'_>, time: f64) -> Result<(), CalcError> {
    ctx.set_skill_data(&run.at.skill, "timeOverride", ModValue::Number(time))
}
