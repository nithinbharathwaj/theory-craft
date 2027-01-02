// Behaviour reference: CalcPerform.lua applyEnemyModifiers (lines 765-782, called at 1468) @
// 868135ae
// Behaviour reference: CalcPerform.lua calcs.perform § Abyssal Wasting (lines 1493-1504) @
// 60e8e7c4b

use tc_core::budget::Counter;
use tc_core::model::{ActorLink, ModName, ModValue, Modifier};
use tc_moddb::{KindFilter, QueryCfg};

use super::db::Db;
use crate::{ActorRef, CalcError, DiagnosticKind, StageCtx};

pub(super) fn apply(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let Some(enemy) = db.linked(ctx, ActorLink::Enemy)? else {
        return Ok(());
    };
    let store = ctx.state().mod_db(db.actor)?;
    let names = [ModName::from_pob("EnemyModifier")];
    let cfg = QueryCfg::default();
    let count = ctx.query(|world, budget| {
        Ok(world
            .tabulate(store, KindFilter::Any, &cfg, &names, budget)?
            .len())
    })?;
    ctx.charge_iter(count)?;
    ctx.reserve_bytes(count.saturating_mul(size_of::<Modifier>()))?;
    let mods = ctx.query(|world, budget| {
        let rows = world.tabulate(store, KindFilter::Any, &cfg, &names, budget)?;
        let nested = rows.iter().filter_map(|row| {
            let ModValue::Table(table) = row.value.as_ref() else {
                return None;
            };
            let mut nested = table.nested_mod()?.clone();
            let source = nested
                .source
                .clone()
                .or_else(|| row.modifier.source.clone());
            if let Some(source) = source {
                nested.set_source(source.as_str());
            }
            Some(nested)
        });
        Ok(nested.collect::<Vec<_>>())
    })?;
    for modifier in mods {
        ctx.add_mod(enemy.actor, modifier)?;
    }
    Ok(())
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
