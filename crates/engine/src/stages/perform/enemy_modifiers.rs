//! The mods an actor's `EnemyModifier` mods give its enemy, which `calcs.perform` adds to the
//! enemy's ModDb before it sets the player's conditions, and again in each actor's `doActorMisc`.

// Behaviour reference: CalcPerform.lua applyEnemyModifiers (lines 765-779), doActorMisc
// (line 1055), calcs.perform (lines 1468-1472, 3490, 3611) @ 868135ae
// Behaviour reference: CalcPerform.lua calcs.perform § Abyssal Wasting (lines 1493-1504) @
// 60e8e7c4b

use tc_core::budget::Counter;
use tc_core::model::{ActorLink, ModName, ModValue, Modifier, TagKind};
use tc_moddb::{KindFilter, QueryCfg};

use super::db::Db;
use super::unmodelled;
use crate::{ActorRef, CalcError, DiagnosticKind, StageCtx};

struct Row {
    outer: Modifier,
    nested: Modifier,
}

impl Row {
    fn copied(&self) -> bool {
        self.outer.tags.iter().any(|tag| {
            matches!(
                tag.kind,
                TagKind::Multiplier(_) | TagKind::PerStat(_) | TagKind::PercentStat(_)
            )
        })
    }
}

/// For the player and then its enemy, adds the mod of each `EnemyModifier` mod
/// `modDB:Tabulate(nil, nil, "EnemyModifier")` lists to the actor's enemy, with the nested mod's
/// source, else the `EnemyModifier` mod's.
pub(super) fn apply(ctx: &mut StageCtx<'_>, player: ActorRef) -> Result<(), CalcError> {
    let enemy = ctx.state().resolve(player, ActorLink::Enemy);
    for actor in [Some(player), enemy].into_iter().flatten() {
        let Some(target) = ctx.state().resolve(actor, ActorLink::Enemy) else {
            continue;
        };
        let rows = rows(ctx, actor)?;
        let mut applied = Vec::with_capacity(rows.len());
        for row in rows {
            ctx.add_mod(target, row.nested.clone())?;
            if !row.copied() {
                applied.push(row.outer);
            }
        }
        ctx.set_applied_enemy_modifiers(actor, applied)?;
    }
    Ok(())
}

pub(super) fn apply_again(ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<(), CalcError> {
    let Some(target) = ctx.state().resolve(actor, ActorLink::Enemy) else {
        return Ok(());
    };
    if unmodelled::reads_in_own_tags(ctx, actor, "EnemyModifier")? {
        let mechanic = unmodelled::MECHANIC;
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
    }
    let mut applied = ctx.state().applied_enemy_modifiers(actor)?.to_vec();
    for row in rows(ctx, actor)? {
        if !row.copied()
            && let Some(at) = applied.iter().position(|outer| *outer == row.outer)
        {
            applied.swap_remove(at);
            continue;
        }
        ctx.add_mod(target, row.nested)?;
    }
    Ok(())
}

fn rows(ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<Vec<Row>, CalcError> {
    let store = ctx.state().mod_db(actor)?;
    let names = [ModName::from_pob("EnemyModifier")];
    let cfg = QueryCfg::default();
    ctx.query(|world, budget| {
        let rows = world.tabulate(store, KindFilter::Any, &cfg, &names, budget)?;
        Ok(rows
            .iter()
            .filter_map(|row| {
                let ModValue::Table(table) = &*row.value else {
                    return None;
                };
                let mut nested = table.nested_mod()?.clone();
                let source = (nested.source.as_ref())
                    .or(row.modifier.source.as_ref())
                    .map(|source| source.as_str().to_owned());
                if let Some(source) = source {
                    nested.set_source(&source);
                }
                Some(Row {
                    outer: row.modifier.clone(),
                    nested,
                })
            })
            .collect())
    })
}

/// Reports `perform.main_skill_conditions` if the player has an `AbyssalWastingImpliesCondition`
/// mod and the enemy an `AbyssalWasted` one: PoB's test of it needs the main skill's cfg.
pub(super) fn abyssal_wasting(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    if db.actor != ActorRef::Player {
        return Ok(());
    }
    let Some(enemy) = db.linked(ctx, ActorLink::Enemy)? else {
        return Ok(());
    };
    let store = ctx.state().mod_db(db.actor)?;
    let names = [ModName::from_pob("AbyssalWastingImpliesCondition")];
    let cfg = QueryCfg::default();
    let implies =
        ctx.query(|world, budget| Ok(!world.list(store, &cfg, &names, budget)?.is_empty()))?;
    if !implies {
        return Ok(());
    }
    let wasted = ModName::from_pob("AbyssalWasted");
    let store = ctx.state().mod_db(enemy.actor)?;
    let can_be_wasted = ctx.query(|world, budget| {
        for (name, mut bucket) in world.buckets(store)? {
            budget.charge_iter(Counter::ModEvals, 1)?;
            if *name == wasted && bucket.next().is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    })?;
    if can_be_wasted {
        let mechanic = "perform.main_skill_conditions";
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
    }
    Ok(())
}
