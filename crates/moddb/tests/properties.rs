//! `Sum` is independent of insertion order and of how mods split between a store and its
//! parent, under bounded generators: values `k / 2^10` with `|k| ≤ 2^30` and at most 64 terms,
//! so every partial sum in every order is exact (docs/standards/rust.md).

#![cfg(not(target_arch = "wasm32"))]
// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use tc_core::budget::RequestBudget;
use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier};
use tc_moddb::{Precision, QueryCfg, StoreClass, World};

/// An unlimited-enough budget: these tests are not about metering.
fn budget() -> RequestBudget {
    RequestBudget::default()
}

const BOUND: i32 = 1 << 30;

fn config() -> Config {
    Config {
        cases: 1000,
        rng_seed: RngSeed::Fixed(0x5_0d_db),
        failure_persistence: None,
        ..Config::default()
    }
}

fn life(k: i32) -> Modifier {
    Modifier {
        name: ModName::from_pob("Life"),
        kind: ModKind::Base,
        value: ModValue::Number(f64::from(k) / 1024.0),
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::new([]),
        hidden_tags: Default::default(),
        source_slot: None,
        parsed_line: None,
    }
}

/// The `Sum` of `ks` with the first `split` in a store of `child` class and the rest in its
/// ModDB parent.
fn sum(ks: &[i32], split: usize, child: StoreClass) -> f64 {
    let mut world = World::new(Precision::new(1).unwrap());
    let actor = world.add_actor(&mut budget()).unwrap();
    let parent = world
        .add_store(actor, StoreClass::ModDb, &mut budget())
        .unwrap();
    let store = world.add_child_store(parent, child, &mut budget()).unwrap();
    let (own, inherited) = ks.split_at(split.min(ks.len()));
    world
        .add_list(store, own.iter().copied().map(life), &mut budget())
        .unwrap();
    world
        .add_list(parent, inherited.iter().copied().map(life), &mut budget())
        .unwrap();
    let names = [ModName::from_pob("Life")];
    world
        .sum(
            store,
            ModKind::Base,
            &QueryCfg::default(),
            &names,
            &mut budget(),
        )
        .unwrap()
}

fn terms() -> impl Strategy<Value = (Vec<i32>, Vec<i32>)> {
    prop::collection::vec(-BOUND..=BOUND, 0..=64)
        .prop_flat_map(|ks| (Just(ks.clone()), Just(ks).prop_shuffle()))
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn sum_is_independent_of_insertion_order_and_split(
        (ks, shuffled) in terms(),
        split in 0..=64_usize,
        other_split in 0..=64_usize,
        child in prop::sample::select(vec![StoreClass::ModDb, StoreClass::ModList]),
    ) {
        let exact = ks.iter().fold(0.0, |total, &k| total + f64::from(k) / 1024.0);
        prop_assert_eq!(sum(&ks, split, child).to_bits(), exact.to_bits());
        prop_assert_eq!(sum(&shuffled, other_split, child).to_bits(), exact.to_bits());
    }
}
