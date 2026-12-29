//! Query and calc adapter throughput on a store chain shaped like a player's: a ModList skill
//! store over a ModDB with 400 mods across 20 names.

// A bench may unwrap like a test; criterion's macros generate undocumented items.
#![allow(clippy::unwrap_used, missing_docs)]

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use tc_core::budget::RequestBudget;
use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, Source};
use tc_moddb::calc::{calc_mod, calc_val};
use tc_moddb::{KindFilter, Precision, QueryCfg, StoreClass, StoreId, World};

/// An unlimited-enough budget: these tests are not about metering.
fn budget() -> RequestBudget {
    RequestBudget::default()
}

const NAMES: usize = 20;

fn name(index: usize) -> ModName {
    ModName::from_pob(&format!("Stat{index}"))
}

fn world() -> (World, StoreId) {
    let mut world = World::new(Precision::new(1).unwrap());
    let actor = world.add_actor(&mut budget()).unwrap();
    let base = world
        .add_store(actor, StoreClass::ModDb, &mut budget())
        .unwrap();
    let skill = world
        .add_child_store(base, StoreClass::ModList, &mut budget())
        .unwrap();
    let kinds = [ModKind::Base, ModKind::Inc, ModKind::More, ModKind::Flag];
    for index in 0..400_usize {
        let kind = kinds[index % kinds.len()];
        let value = match kind {
            ModKind::Flag => ModValue::Bool(true),
            _ => ModValue::Number(f64::from(u32::try_from(index % 17).unwrap())),
        };
        let modifier = Modifier {
            name: name(index % NAMES),
            kind,
            value,
            flags: ModFlags::from_bits_retain(u64::try_from(index % 3).unwrap()),
            keyword_flags: KeywordFlags::empty(),
            source: Some(Source::new("Tree:1")),
            tags: Box::new([]),
            hidden_tags: Default::default(),
            source_slot: None,
            parsed_line: None,
        };
        let store = if index % 4 == 0 { skill } else { base };
        world.add_mod(store, modifier, &mut budget()).unwrap();
    }
    (world, skill)
}

fn queries(c: &mut Criterion) {
    let (world, store) = world();
    let mut cfg = QueryCfg::default();
    cfg.flags = ModFlags::from_bits_retain(0x3);
    let names: Vec<ModName> = (0..3).map(name).collect();
    c.bench_function("sum_base_3_names", |b| {
        b.iter(|| {
            world
                .sum(black_box(store), ModKind::Base, &cfg, &names, &mut budget())
                .unwrap()
        });
    });
    c.bench_function("more_3_names", |b| {
        b.iter(|| {
            world
                .more(black_box(store), &cfg, &names, &mut budget())
                .unwrap()
        });
    });
    c.bench_function("flag_3_names", |b| {
        b.iter(|| {
            world
                .flag(black_box(store), &cfg, &names, &mut budget())
                .unwrap()
        });
    });
    c.bench_function("tabulate_any_3_names", |b| {
        b.iter(|| {
            world
                .tabulate(
                    black_box(store),
                    KindFilter::Any,
                    &cfg,
                    &names,
                    &mut budget(),
                )
                .unwrap()
        });
    });
}

fn calc(c: &mut Criterion) {
    let (world, store) = world();
    let mut cfg = QueryCfg::default();
    cfg.flags = ModFlags::from_bits_retain(0x3);
    let names: Vec<ModName> = (0..3).map(name).collect();
    c.bench_function("calc_mod_3_names", |b| {
        b.iter(|| calc_mod(&world, black_box(store), &cfg, &names, &mut budget()).unwrap());
    });
    let life = name(0);
    c.bench_function("calc_val", |b| {
        b.iter(|| calc_val(&world, black_box(store), &life, &cfg, &mut budget()).unwrap());
    });
}

criterion_group!(benches, queries, calc);
criterion_main!(benches);
