//! A hover preview: one full calculation compared with a cached base (PLAN M4-07: p95 under
//! 50 ms).

// A bench may unwrap like a test; criterion's macros generate undocumented items.
#![allow(clippy::unwrap_used, clippy::panic, missing_docs)]

#[path = "../tests/common/mod.rs"]
mod common;

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use tc_wasm::BaseCache;

use common::{DATA, build_xml};

fn diff(c: &mut Criterion) {
    let xml = build_xml("tree-charms-shaman-l90");
    let mut cache = BaseCache::default();
    cache.diff(&DATA, DATA.oracle(), &xml, &xml).unwrap();
    c.bench_function("diff_against_cached_base", |b| {
        b.iter(|| {
            cache
                .diff(&DATA, DATA.oracle(), &xml, black_box(&xml))
                .unwrap()
        });
    });
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = diff
}
criterion_main!(benches);
