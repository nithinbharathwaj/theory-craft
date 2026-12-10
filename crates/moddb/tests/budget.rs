//! Request budget metering: queries charge every mod they scan, and mutations reserve their
//! growth, both before the work.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use tc_core::budget::{BudgetExceeded, BudgetLimits, Counter, REQUEST_STAGE, RequestBudget};
use tc_core::canon;
use tc_core::model::{ModKind, ModName, Modifier, VarId};
use tc_moddb::{Error, Precision, QueryCfg, StoreClass, StoreId, World};

fn decode(json: &str) -> Modifier {
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

fn base(name: &str, tag: &str) -> Modifier {
    decode(&format!(
        r#"{{{tag}"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":1}}"#
    ))
}

fn world() -> (World, StoreId) {
    let mut budget = RequestBudget::default();
    let mut world = World::new(Precision::new(1).unwrap());
    let actor = world.add_actor(&mut budget).unwrap();
    let store = world
        .add_store(actor, StoreClass::ModDb, &mut budget)
        .unwrap();
    (world, store)
}

fn limited(counter: Counter, limit: u64) -> RequestBudget {
    RequestBudget::new(BudgetLimits::default().with(counter, limit))
}

fn exceeded(counter: Counter) -> Error {
    Error::BudgetExceeded(BudgetExceeded {
        stage: REQUEST_STAGE,
        counter,
    })
}

/// A tagged `Life` mod whose `Multiplier` tag reads two `Multiplier:X` mods: the sum scans the
/// `Life` bucket (1), then `GetMultiplier` scans the `Multiplier:X` bucket for an override (2)
/// and again for its sum (2).
fn nested_query_world() -> (World, StoreId) {
    let (mut world, store) = world();
    let mut budget = RequestBudget::default();
    let tag = r##""#1":{"type":"Multiplier","var":"X"},"##;
    world
        .add_mod(store, base("Life", tag), &mut budget)
        .unwrap();
    for _ in 0..2 {
        world
            .add_mod(store, base("Multiplier:X", ""), &mut budget)
            .unwrap();
    }
    (world, store)
}

fn sum_life(world: &World, store: StoreId, budget: &mut RequestBudget) -> Result<f64, Error> {
    let life = [ModName::from_pob("Life")];
    world.sum(store, ModKind::Base, &QueryCfg::default(), &life, budget)
}

#[test]
fn sum_charges_every_mod_scanned_including_nested_tag_queries() {
    let (world, store) = nested_query_world();
    let mut budget = limited(Counter::ModEvals, 5);
    assert_eq!(sum_life(&world, store, &mut budget), Ok(2.0));
    assert_eq!(budget.used(Counter::ModEvals), 5);
}

#[test]
fn sum_over_the_mod_evaluation_budget_fails_and_charges_only_what_it_scanned() {
    let (world, store) = nested_query_world();
    let mut budget = limited(Counter::ModEvals, 4);
    let result = sum_life(&world, store, &mut budget);
    assert_eq!(result, Err(exceeded(Counter::ModEvals)));
    assert_eq!(budget.used(Counter::ModEvals), 3);
}

#[test]
fn add_mod_over_the_memory_budget_fails_and_stores_nothing() {
    let (mut world, store) = world();
    let mut budget = limited(Counter::Memory, 0);
    let result = world.add_mod(store, base("Life", ""), &mut budget);
    assert_eq!(result, Err(exceeded(Counter::Memory)));
    let mut queries = RequestBudget::default();
    assert_eq!(sum_life(&world, store, &mut queries), Ok(0.0));
}

#[test]
fn set_condition_reserves_when_new_vars_outgrow_the_map_and_never_on_overwrite() {
    let (mut world, store) = world();
    let var = VarId::from_pob("FullLife");
    world
        .set_condition(store, var.clone(), false, &mut RequestBudget::default())
        .unwrap();
    let mut budget = limited(Counter::Memory, 0);
    world
        .set_condition(store, var.clone(), true, &mut budget)
        .unwrap();
    let mut new_vars = (0..64).map(|i| VarId::from_pob(&format!("Var{i}")));
    let first_failure =
        new_vars.find_map(|var| world.set_condition(store, var, true, &mut budget).err());
    assert_eq!(first_failure, Some(exceeded(Counter::Memory)));
    let lookup = tc_moddb::ModLookup::VarsOnly;
    let cfg = QueryCfg::default();
    let full = world.condition(store, &var, &cfg, lookup, &mut budget);
    assert_eq!(full, Ok(Some(true)));
    assert_eq!(budget.used(Counter::Memory), 0);
}

#[test]
fn replace_merge_and_convert_charge_their_scans_to_iterations() {
    let (mut world, store) = world();
    let mut setup = RequestBudget::default();
    for _ in 0..3 {
        world.add_mod(store, base("Life", ""), &mut setup).unwrap();
    }
    let list = world
        .add_child_store(store, StoreClass::ModList, &mut setup)
        .unwrap();
    world.add_mod(list, base("Mana", ""), &mut setup).unwrap();
    world.add_mod(list, base("Life", ""), &mut setup).unwrap();
    let mut budget = RequestBudget::default();
    let life = ModName::from_pob("Life");
    let other = base("Mana", r#""source":"Other","#);
    world
        .replace_mod(list, base("Life", ""), &mut budget)
        .unwrap();
    assert_eq!(budget.used(Counter::Iterations), 2);
    world.convert_mod(list, &life, other, &mut budget).unwrap();
    assert_eq!(budget.used(Counter::Iterations), 2 + 2 + 3);
    let unmerged = tc_moddb::Unmerged::Skip;
    world
        .merge_mod(list, base("Mana", ""), unmerged, &mut budget)
        .unwrap();
    assert_eq!(budget.used(Counter::Iterations), 7 + 3);
    let mut broke = limited(Counter::Iterations, 2);
    let result = world.replace_mod(store, base("Life", ""), &mut broke);
    assert_eq!(result, Err(exceeded(Counter::Iterations)));
}
