//! Loading the committed data directory from bytes (PLAN M1-10: under 200 ms natively).

// A bench may unwrap like a test; criterion's macros generate undocumented items.
#![allow(clippy::unwrap_used, missing_docs)]

#[path = "../tests/common/mod.rs"]
mod common;

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use tc_data::GameData;

fn load(c: &mut Criterion) {
    let files = common::read_files(&common::committed_dir());
    let manifest = &files["manifest.json"];
    c.bench_function("load_committed_data", |b| {
        b.iter(|| {
            GameData::load(black_box(manifest), |path| {
                files.get(path).map(Vec::as_slice)
            })
            .unwrap()
        });
    });
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(10);
    targets = load
}
criterion_main!(benches);
