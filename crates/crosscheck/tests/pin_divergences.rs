//! The committed pin divergences were measured at the pin, and each owner reads its check.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

use tc_crosscheck::pin_divergences::PinDivergences;

#[test]
fn committed_pin_divergences_are_measured_at_the_pin() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let known = PinDivergences::load(&root).unwrap();
    let lock: toml::Table =
        toml::from_str(&fs::read_to_string(root.join("harness/pob.lock.toml")).unwrap()).unwrap();
    assert_eq!(Some(known.pob_commit()), lock["commit"].as_str());
}

#[test]
fn committed_pin_divergences_each_name_an_owner_that_reads_them() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let known = PinDivergences::load(&root).unwrap();
    for (name, owner) in known.owners() {
        let source = fs::read_to_string(root.join(owner)).unwrap();
        assert!(
            source.contains(&format!("\"{name}\"")),
            "{owner} does not read {name}"
        );
    }
}
