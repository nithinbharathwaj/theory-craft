//! Request budget metering: mutations reserve their growth before it happens.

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

fn sum_life(world: &World, store: StoreId) -> Result<f64, Error> {
    let life = [ModName::from_pob("Life")];
    world.sum(store, ModKind::Base, &QueryCfg::default(), &life)
}

#[test]
fn add_mod_over_the_memory_budget_fails_and_stores_nothing() {
    let (mut world, store) = world();
    let mut budget = limited(Counter::Memory, 0);
    let result = world.add_mod(store, base("Life", ""), &mut budget);
    assert_eq!(result, Err(exceeded(Counter::Memory)));
    assert_eq!(sum_life(&world, store), Ok(0.0));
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
    let full = world.condition(store, &var, &cfg, lookup);
    assert_eq!(full, Ok(Some(true)));
    assert_eq!(budget.used(Counter::Memory), 0);
}
