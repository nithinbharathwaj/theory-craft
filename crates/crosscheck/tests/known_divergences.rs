//! The committed known divergences parse and were measured at the pin.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

use tc_crosscheck::known_divergences::KnownDivergences;

#[test]
fn committed_known_divergences_are_measured_at_the_pin() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let known = KnownDivergences::load(&root).unwrap();
    let lock: toml::Table =
        toml::from_str(&fs::read_to_string(root.join("harness/pob.lock.toml")).unwrap()).unwrap();
    assert_eq!(Some(known.pob_commit()), lock["commit"].as_str());
}
