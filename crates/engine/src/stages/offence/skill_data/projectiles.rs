//! The chain and projectile counts of chaining and projectile skills, and each hand's melee
//! range.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § Calculate skill type stats
// (lines 1597-1711) @ 60e8e7c4b

use tc_core::calc::pob_math::lua;
use tc_core::model::ModKind;
use tc_core::stats::Hand;

use super::skill_types::attacking;
use super::{CONVERSION, Run, mod_names, unsupported};
use crate::{ActorRef, CalcError, CfgSel, OutStat, StageCtx};

/// The chain counts; `ChainMaxString` is a string output and is not written.
pub(super) fn chains(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    if run.flag(ctx, "CannotChain")? || run.flag(ctx, "NoAdditionalChains")? {
        return Ok(());
    }
    let names: &[&str] = if run.skill_flag(ctx, "projectile")? {
        &["ChainCountMax"]
    } else {
        &["ChainCountMax", "BeamChainCountMax"]
    };
    let mut max =
        (run.sum(ctx, names)? + run.sum(ctx, &["ChainChance"])? / 100.0) * run.more(ctx, names)?;
    let terrain = lua::min(run.sum(ctx, &["TerrainChainChance"])?, 100.0);
    run.set(ctx, OutStat::TerrainChain, terrain)?;
    if run.flag(ctx, "AdditionalProjectilesAddChainsInstead")? {
        let (base, more) = run.projectiles(ctx)?;
        max += (base - 1.0) * more;
    }
    run.set(ctx, OutStat::ChainMax, max)?;
    let chain = lua::min(max, run.sum(ctx, &["ChainCount"])?);
    run.set(ctx, OutStat::Chain, chain)?;
    run.set(ctx, OutStat::ChainRemaining, lua::max(0.0, max - chain))
}

/// The projectile counts, splits, forks, pierces and speed; the string outputs
/// (`SplitCountString`, `ForkCountString`, `PierceCountString`) are not written.
pub(super) fn projectiles(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    if run.flag_nil(ctx, "PointBlank")? || run.flag_nil(ctx, "FarShot")? {
        unsupported(ctx, CONVERSION)?;
    }
    let (base, more) = run.projectiles(ctx)?;
    let count = if run.flag(ctx, "NoAdditionalProjectiles")? {
        1.0 + fixed_extra(run, ctx)?
    } else {
        base * more
    };
    run.set(ctx, OutStat::ProjectileCount, count)?;
    if run.flag(ctx, "AdditionalProjectilesAddBouncesInstead")? {
        let bounces = run.sum(ctx, &["BounceCount"])?;
        run.set(ctx, OutStat::BounceCount, (base + bounces - 1.0) * more)?;
    }
    splits(run, ctx, (base, more))?;
    forks(run, ctx)?;
    pierces(run, ctx)?;
    let speed = run.modifier(ctx, &["ProjectileSpeed"])?;
    run.set(ctx, OutStat::ProjectileSpeedMod, speed)?;
    let two = lua::min(run.sum(ctx, &["TwoAdditionalProjectilesChance"])?, 100.0);
    run.set(ctx, OutStat::TwoAdditionalProjectiles, two)
}

/// The projectiles a skill with a fixed projectile count fires besides its default one.
fn fixed_extra(run: &Run<'_>, ctx: &StageCtx<'_>) -> Result<f64, CalcError> {
    if !run.truthy(ctx, "fixedProjectileCount")? {
        return Ok(0.0);
    }
    Ok(run.data(ctx, "extraBaseProjectiles")?.unwrap_or(0.0))
}

fn splits(
    run: &Run<'_>,
    ctx: &mut StageCtx<'_>,
    (base, more): (f64, f64),
) -> Result<(), CalcError> {
    if run.flag(ctx, "CannotSplit")? || run.has_type(ctx, "ProjectileNumber")? {
        return Ok(());
    }
    let enemy = super::Mods::actor(ctx, ActorRef::Enemy)?;
    let names = mod_names(&["SelfSplitCount"]);
    let own = run.sum(ctx, &["SplitCount"])?;
    let mut count = own + enemy.sum(ctx, ModKind::Base, run.cfg(), &names)?;
    if run.flag(ctx, "AdditionalProjectilesAddSplitsInstead")? {
        count += (base - 1.0) * more;
    }
    if run.flag(ctx, "AdditionalChainsAddSplitsInstead")? {
        count += run.sum(ctx, &["ChainCountMax"])?;
    }
    run.set(ctx, OutStat::SplitCount, count)
}

fn forks(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    if run.flag(ctx, "CannotFork")? || !run.flag(ctx, "ForkOnce")? {
        return Ok(());
    }
    run.set_flag(ctx, "forking", true)?;
    let cap = if run.flag(ctx, "ForkTwice")? {
        2.0
    } else {
        1.0
    };
    let max = lua::min(run.sum(ctx, &["ForkCountMax"])?, cap);
    run.set(ctx, OutStat::ForkCountMax, max)?;
    let forked = lua::min(max, run.sum(ctx, &["ForkedCount"])?);
    run.set(ctx, OutStat::ForkedCount, forked)?;
    run.set(ctx, OutStat::ForkRemaining, lua::max(0.0, max - forked))
}

fn pierces(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    if run.flag(ctx, "CannotPierce")? {
        return run.set(ctx, OutStat::PierceCount, 0.0);
    }
    let enemy = super::Mods::actor(ctx, ActorRef::Enemy)?;
    let always = enemy.flag(ctx, CfgSel::Nil, &mod_names(&["AlwaysPierceSelf"]))?;
    let count = if run.flag(ctx, "PierceAllTargets")? || always {
        100.0
    } else {
        run.sum(ctx, &["PierceCount"])? + run.sum(ctx, &["PierceChance"])? / 100.0
    };
    run.set(ctx, OutStat::PierceCount, count)?;
    if count > 0.0 {
        run.set_flag(ctx, "piercing", true)?;
    }
    let pierced = lua::min(count, run.sum(ctx, &["PiercedCount"])?);
    run.set(ctx, OutStat::PiercedCount, pierced)
}

/// Each attacking hand's melee range, `WeaponRange` and `StrikeTargets` of a single-target
/// melee skill.
pub(super) fn melee(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    let mut nearest = 100.0;
    for hand in attacking(run, ctx)? {
        let range = hand_range(run, ctx, hand)?;
        ctx.set_weapon_range(run.actor(), hand, range)?;
        nearest = lua::min(nearest, range);
    }
    if run.has_type(ctx, "MeleeSingleTarget")? {
        let range = nearest + 2.0;
        run.set(ctx, OutStat::WeaponRange, range)?;
        run.set(ctx, OutStat::WeaponRangeMetre, range / 10.0)?;
        let targets = 1.0 + run.sum(ctx, &["AdditionalStrikeTarget"])?;
        run.set(ctx, OutStat::StrikeTargets, targets)?;
    }
    Ok(())
}

/// A hand's melee range: its weapon's range with the hand's range mods, or the unarmed range.
fn hand_range(run: &Run<'_>, ctx: &mut StageCtx<'_>, hand: Hand) -> Result<f64, CalcError> {
    let weapon = ctx
        .weapon(run.actor(), hand)?
        .and_then(|weapon| weapon.range);
    let Some(range) = weapon else {
        let unarmed = run.sum(ctx, &["UnarmedRange"])?;
        return Ok(6.0 + unarmed + 10.0 * run.sum(ctx, &["UnarmedRangeMetre"])?);
    };
    let cfg = CfgSel::Hand(&run.at.skill, hand);
    let kind = ModKind::Base;
    let extra = run
        .list
        .sum(ctx, kind, cfg, &mod_names(&["MeleeWeaponRange"]))?;
    let metres = run
        .list
        .sum(ctx, kind, cfg, &mod_names(&["MeleeWeaponRangeMetre"]))?;
    Ok(range + extra + 10.0 * metres)
}
