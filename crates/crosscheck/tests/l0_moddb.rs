//! Eval kind `l0-moddb` against the generated corpus: the scored slices, and a record outside
//! them.
//!
//! The corpus is not committed. Generate it, and the precision table it needs, first:
//! `cargo xtask harness run gen_l0 && cargo xtask harness run dump_data`.

#![cfg(not(target_arch = "wasm32"))]
// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};

use tc_crosscheck::l0_moddb::{self, Corpus};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
#[ignore = "needs the generated corpus: cargo xtask harness run gen_l0 and dump_data"]
fn l0_moddb_slices_match_pob_bit_for_bit() {
    let scores = l0_moddb::score_repo(&root()).unwrap();
    eprint!("{}", l0_moddb::report(&scores));
    assert_eq!(
        l0_moddb::failed(&scores),
        0,
        "{}",
        l0_moddb::report(&scores)
    );
}

/// `globalLimit` is M2-06's, so this record is outside L0-M1: a fresh total per store level, one
/// total shared across a query's names, and both name orders.
#[test]
#[ignore = "needs the generated corpus: cargo xtask harness run gen_l0 and dump_data"]
fn l0_global_limit_record_matches_pob_bit_for_bit() {
    let corpus = Corpus::load(&root()).unwrap();
    assert_eq!(corpus.replay("moddbt#globallimit-001"), Ok(0));
}
