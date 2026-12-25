//! The mods an actor's `EnemyModifier` mods give its enemy, which `calcs.perform` adds to the
//! enemy's ModDb before it sets the player's conditions.

// Behaviour reference: CalcPerform.lua applyEnemyModifiers (lines 765-779), calcs.perform
// (lines 1468-1472) @ 868135ae. The later pass in doActorMisc adds only mods that other
// unmodelled steps put on the actor since, so it is not repeated.

use tc_core::model::{ActorLink, ModName, ModValue, Modifier};
use tc_moddb::{KindFilter, QueryCfg};

use crate::{ActorRef, CalcError, StageCtx};

/// For the player and then its enemy, adds the mod of each `EnemyModifier` mod
/// `modDB:Tabulate(nil, nil, "EnemyModifier")` lists to the actor's enemy, with the nested mod's
/// source, else the `EnemyModifier` mod's.
pub(super) fn apply(ctx: &mut StageCtx<'_>, player: ActorRef) -> Result<(), CalcError> {
    let enemy = ctx.state().resolve(player, ActorLink::Enemy);
    for actor in [Some(player), enemy].into_iter().flatten() {
        let Some(target) = ctx.state().resolve(actor, ActorLink::Enemy) else {
            continue;
        };
        for modifier in enemy_mods(ctx, actor)? {
            ctx.add_mod(target, modifier)?;
        }
    }
    Ok(())
}

fn enemy_mods(ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<Vec<Modifier>, CalcError> {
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
                let mut modifier = table.nested_mod()?.clone();
                let source = (modifier.source.as_ref())
                    .or(row.modifier.source.as_ref())
                    .map(|source| source.as_str().to_owned());
                if let Some(source) = source {
                    modifier.set_source(&source);
                }
                Some(modifier)
            })
            .collect())
    })
}
