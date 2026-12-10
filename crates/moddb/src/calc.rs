//! The ModDB-backed calculation adapters: PoB's `calcLib.mod` and `calcLib.val`.
//!
//! Each reads its modifiers through [`World::sum`] and [`World::more`], so every mod it scans is
//! charged to the request's budget, and feeds them to the pure [`Scaler`], which holds the
//! order-sensitive arithmetic.

// Behaviour reference: Modules/CalcTools.lua calcLib.mod, calcLib.mods, calcLib.val @ 0ed218c5

use std::slice;

use tc_core::budget::RequestBudget;
use tc_core::calc::scaler::Scaler;
use tc_core::model::{ModKind, ModName};

use crate::{Error, QueryCfg, StoreId, World};

/// The [`Scaler`] of `names` on `store`: their INC sum, then their More product, queried in
/// that order (PoB's `calcLib.mods`).
fn scaler(
    world: &World,
    store: StoreId,
    cfg: &QueryCfg,
    names: &[ModName],
    budget: &mut RequestBudget,
) -> Result<Scaler, Error> {
    let increased = world.sum(store, ModKind::Inc, cfg, names, budget)?;
    Ok(Scaler::new(
        increased,
        world.more(store, cfg, names, budget)?,
    ))
}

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
    scaler(world, store, cfg, names, budget).map(Scaler::factor)
}

/// The BASE sum of `name` times its [`calc_mod`], or `+0` when the BASE sum equals 0 (PoB's
/// `calcLib.val`). A NaN BASE sum is not 0, so it is multiplied. A zero BASE sum reads no other
/// modifier, so it charges the budget for the BASE query only.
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
    Scaler::apply_nonzero(base, || scaler(world, store, cfg, names, budget))
}
