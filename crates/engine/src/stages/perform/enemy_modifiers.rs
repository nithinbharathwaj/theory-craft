// Behaviour reference: CalcPerform.lua applyEnemyModifiers (lines 765-782, called at 1468) @
// 868135ae

use tc_core::model::{ModName, ModValue, Modifier};
use tc_moddb::{KindFilter, QueryCfg};

use super::db::Db;
use crate::stages::setup::new_mod::set_source;
use crate::{CalcError, StageCtx};

pub(super) fn apply(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let Some(enemy) = db.enemy(ctx)? else {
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
                set_source(&mut nested, source.as_str());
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
