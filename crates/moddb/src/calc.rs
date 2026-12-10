//! The ModDB-backed calculation adapters: PoB's `calcLib.mod` and `calcLib.val`.

// Behaviour reference: Modules/CalcTools.lua calcLib.mod, calcLib.mods, calcLib.val @ 0ed218c5

use std::slice;

use tc_core::budget::RequestBudget;
use tc_core::model::{ModKind, ModName};

use crate::value::lua_eq;
use crate::{Error, QueryCfg, StoreId, World};

/// The combined modifier of `names`: `(1 + INC sum / 100) × More` (PoB's `calcLib.mod`).
///
/// # Errors
///
/// As [`World::sum`] and [`World::more`].
pub fn calc_mod(
    world: &World,
    store: StoreId,
    cfg: &QueryCfg,
    names: &[ModName],
    budget: &mut RequestBudget,
) -> Result<f64, Error> {
    let increased = 1.0 + world.sum(store, ModKind::Inc, cfg, names, budget)? / 100.0;
    Ok(increased * world.more(store, cfg, names, budget)?)
}

/// The BASE sum of `name` times its [`calc_mod`], or 0 when the BASE sum equals 0 (PoB's
/// `calcLib.val`). A NaN BASE sum is not 0, so it is multiplied.
///
/// # Errors
///
/// As [`World::sum`] and [`World::more`].
pub fn calc_val(
    world: &World,
    store: StoreId,
    name: &ModName,
    cfg: &QueryCfg,
    budget: &mut RequestBudget,
) -> Result<f64, Error> {
    let names = slice::from_ref(name);
    let base = world.sum(store, ModKind::Base, cfg, names, budget)?;
    if lua_eq(base, 0.0) {
        return Ok(0.0);
    }
    Ok(base * calc_mod(world, store, cfg, names, budget)?)
}
