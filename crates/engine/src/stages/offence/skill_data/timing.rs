//! The skill's durations, their uptime against its cooldown, and its detonation time.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § Skill duration, Skill uptime
// (lines 2145-2327) @ 868135ae

use tc_core::calc::pob_math::lua;
use tc_core::calc::skill_time::{Duration, Recovery, round_up_to_tick, uptime};

use super::{Run, mod_names};
use crate::{ActorRef, CalcError, OutStat, StageCtx};

/// One of the skill's durations: its skill data base, the mod names added to that base, its
/// modifier's names besides `Duration` and `DamagingAilmentDuration`, the skill data that makes
/// it a debuff, whether `MineDuration` can scale it, and its output.
struct Kind {
    base: &'static str,
    added: &'static [&'static str],
    modifiers: &'static [&'static str],
    mine: bool,
    debuff: Option<&'static str>,
    stat: OutStat,
    uptime: Option<OutStat>,
}

/// The secondary to reserve durations, in PoB's order. The primary duration is [`PRIMARY`].
const KINDS: [Kind; 4] = [
    Kind {
        base: "durationSecondary",
        mine: true,
        added: &["Duration", "SecondaryDuration"],
        modifiers: &["SecondaryDuration"],
        debuff: Some("debuffSecondary"),
        stat: OutStat::DurationSecondary,
        uptime: Some(OutStat::DurationSecondaryUptime),
    },
    Kind {
        base: "durationTertiary",
        mine: true,
        added: &["Duration", "TertiaryDuration"],
        modifiers: &["TertiaryDuration"],
        debuff: Some("debuffTertiary"),
        stat: OutStat::DurationTertiary,
        uptime: Some(OutStat::DurationTertiaryUptime),
    },
    Kind {
        base: "auraDuration",
        mine: false,
        added: &[],
        modifiers: &[],
        debuff: None,
        stat: OutStat::AuraDuration,
        uptime: Some(OutStat::AuraDurationUptime),
    },
    Kind {
        base: "reserveDuration",
        mine: false,
        added: &[],
        modifiers: &[],
        debuff: None,
        stat: OutStat::ReserveDuration,
        uptime: None,
    },
];

/// The primary duration's modifier names besides `Duration` and `DamagingAilmentDuration`.
const PRIMARY: &[&str] = &["PrimaryDuration"];

/// Runs the durations, the uptimes against `cooldown` and the detonation time.
pub(super) fn run(
    run: &Run<'_>,
    ctx: &mut StageCtx<'_>,
    tick: f64,
    cooldown: Option<f64>,
) -> Result<(), CalcError> {
    let debuff = debuff_mult(run, ctx)?;
    let mine = run.truthy(ctx, "mineDurationAppliesToSkill")?;
    let modifier = lua::max(duration_mod(run, ctx, PRIMARY, mine)?, 0.0);
    run.set(ctx, OutStat::DurationMod, modifier)?;
    let mut uptimes = Vec::with_capacity(KINDS.len() + 1);
    let base = run.data(ctx, "duration")?.unwrap_or(0.0)
        + run.sum(ctx, &["Duration", "PrimaryDuration"])?;
    if base > 0.0 {
        let debuff = run.truthy(ctx, "debuff")?.then_some(debuff);
        let seconds = Duration {
            base,
            modifier,
            debuff,
        }
        .ticks(tick);
        run.set(ctx, OutStat::Duration, seconds)?;
        uptimes.push((seconds, OutStat::DurationUptime));
    }
    for kind in &KINDS {
        let base = run.data(ctx, kind.base)?.unwrap_or(0.0) + run.sum(ctx, kind.added)?;
        if base <= 0.0 {
            continue;
        }
        let modifier = duration_mod(run, ctx, kind.modifiers, mine && kind.mine)?;
        let debuff = match kind.debuff {
            Some(key) => run.truthy(ctx, key)?.then_some(debuff),
            None => None,
        };
        let seconds = Duration {
            base,
            modifier,
            debuff,
        }
        .ticks(tick);
        run.set(ctx, kind.stat, seconds)?;
        if let Some(stat) = kind.uptime {
            uptimes.push((seconds, stat));
        }
    }
    soul_prevention(run, ctx, tick, mine)?;
    totem(run, ctx, tick)?;
    if !run.has_type(ctx, "Vaal")? {
        skill_uptime(run, ctx, cooldown.unwrap_or(0.0), &uptimes)?;
    }
    detonation(run, ctx)
}

/// `calcSkillDuration`: the skill's primary duration before rounding.
pub(super) fn duration(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<f64, CalcError> {
    let mine = run.truthy(ctx, "mineDurationAppliesToSkill")?;
    let modifier = duration_mod(run, ctx, PRIMARY, mine)?;
    let base = run.data(ctx, "duration")?.unwrap_or(0.0)
        + run.sum(ctx, &["Duration", "PrimaryDuration"])?;
    let debuff = if run.truthy(ctx, "debuff")? {
        Some(debuff_mult(run, ctx)?)
    } else {
        None
    };
    Ok(Duration {
        base,
        modifier,
        debuff,
    }
    .seconds())
}

/// The enemy's debuff expiration multiplier, `calcBuffExpirationMult`.
fn debuff_mult(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<f64, CalcError> {
    let enemy = super::Mods::actor(ctx, ActorRef::Enemy)?;
    let expire = enemy.modifier(ctx, run.cfg(), &mod_names(&["BuffExpireFaster"]))?;
    Ok(1.0 / lua::max(run.constant("BuffExpirationSlowCap")?, expire))
}

/// `calcLib.mod` of `Duration`, `names`, `DamagingAilmentDuration` and, when `mine`,
/// `MineDuration`.
fn duration_mod(
    run: &Run<'_>,
    ctx: &mut StageCtx<'_>,
    names: &[&str],
    mine: bool,
) -> Result<f64, CalcError> {
    let mut all = Vec::with_capacity(names.len() + 3);
    all.push("Duration");
    all.extend_from_slice(names);
    all.push("DamagingAilmentDuration");
    if mine {
        all.push("MineDuration");
    }
    run.modifier(ctx, &all)
}

fn soul_prevention(
    run: &Run<'_>,
    ctx: &mut StageCtx<'_>,
    tick: f64,
    mine: bool,
) -> Result<(), CalcError> {
    let Some(base) = run
        .data(ctx, "soulPreventionDuration")?
        .filter(|base| *base > 0.0)
    else {
        return Ok(());
    };
    let scaled = if run.truthy(ctx, "skillEffectAppliesToSoulGainPrevention")? {
        "Duration"
    } else {
        "DamagingAilmentDuration"
    };
    let mut names = vec!["SoulGainPreventionDuration", scaled];
    if mine {
        names.push("MineDuration");
    }
    let modifier = lua::max(run.modifier(ctx, &names)?, 0.0);
    let seconds = lua::max(lua::ceil(base * modifier * tick), 1.0) / tick;
    run.set(ctx, OutStat::SoulGainPreventionDuration, seconds)
}

fn totem(run: &Run<'_>, ctx: &mut StageCtx<'_>, tick: f64) -> Result<(), CalcError> {
    let modifier = lua::max(run.modifier(ctx, &["TotemDuration"])?, 0.0);
    run.set(ctx, OutStat::TotemDurationMod, modifier)?;
    let base = run.sum(ctx, &["TotemDuration"])?;
    run.set(
        ctx,
        OutStat::TotemDuration,
        round_up_to_tick(base * modifier, tick),
    )
}

/// Each duration's share of the cooldown, as a percentage, when both are non-zero.
fn skill_uptime(
    run: &Run<'_>,
    ctx: &mut StageCtx<'_>,
    cooldown: f64,
    durations: &[(f64, OutStat)],
) -> Result<(), CalcError> {
    for &(duration, stat) in durations {
        if duration == 0.0 || cooldown == 0.0 {
            continue;
        }
        let recovery = if run.flag(ctx, "NoCooldownRecoveryInDuration")? {
            Recovery::AfterDuration
        } else {
            Recovery::DuringDuration
        };
        run.set(ctx, stat, uptime(duration, cooldown, recovery) * 100.0)?;
    }
    Ok(())
}

fn detonation(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    if !run.has_type(ctx, "DetonatesAfterTime")? {
        return Ok(());
    }
    let base = run.sum(ctx, &["DetonationTime"])?;
    let (increased, more) = run.mods(ctx, &["DetonationTime"])?;
    run.set(ctx, OutStat::DetonationTime, base * increased * more)
}
