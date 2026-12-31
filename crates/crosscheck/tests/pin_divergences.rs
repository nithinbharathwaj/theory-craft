//! The committed pin divergences were measured at the pin, and each owner reads its check.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

use tc_crosscheck::pin_divergences::PinDivergences;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn lock_commit() -> String {
    let lock = fs::read_to_string(root().join("harness/pob.lock.toml")).unwrap();
    let lock: toml::Table = toml::from_str(&lock).unwrap();
    lock["commit"].as_str().unwrap().to_owned()
}

#[test]
fn committed_pin_divergences_are_measured_at_the_pin() {
    let known = PinDivergences::load(&root()).unwrap();
    assert_eq!(known.pob_commit(), lock_commit());
}

#[test]
fn committed_pin_divergences_each_name_an_owner_that_reads_them() {
    let known = PinDivergences::load(&root()).unwrap();
    for (name, owner) in known.owners() {
        let source = fs::read_to_string(root().join(owner)).unwrap();
        assert!(
            PinDivergences::reads(&source, name),
            "{owner} does not read {name}"
        );
    }
}

#[test]
fn committed_failing_tests_each_name_a_test_that_runs_through_the_list() {
    let known = PinDivergences::load(&root()).unwrap();
    for id in known.failing_tests() {
        let (path, test) = id.split_once("::").unwrap();
        let source = fs::read_to_string(root().join(path)).unwrap();
        assert!(
            PinDivergences::runs(&source, test),
            "{path} runs no fn {test} through tc_crosscheck::at_pin!"
        );
    }
}

#[test]
fn committed_failing_tests_each_assert_once_outside_a_loop() {
    let known = PinDivergences::load(&root()).unwrap();
    let many: Vec<&str> = (known.failing_tests())
        .filter(|id| {
            let (path, test) = id.split_once("::").unwrap();
            let source = fs::read_to_string(root().join(path)).unwrap();
            !PinDivergences::asserts_once(&source, test)
        })
        .collect();
    assert!(
        many.is_empty(),
        "listed tests that assert more than once or in a loop: {many:#?}"
    );
}

#[test]
fn committed_files_measured_at_a_pob_commit_are_measured_at_the_lock() {
    let mut stamped = Vec::new();
    for dir in [
        "tests/crosscheck/meta",
        "tests/crosscheck/meta/parser_handlers",
        "tests/crosscheck/acceptance",
    ] {
        for entry in fs::read_dir(root().join(dir)).unwrap() {
            let path = format!("{dir}/{}", entry.unwrap().file_name().to_str().unwrap());
            let Ok(text) = fs::read_to_string(root().join(&path)) else {
                continue;
            };
            let commit = text
                .lines()
                .find_map(|line| line.strip_prefix("pob_commit = "));
            if let Some(commit) = commit {
                stamped.push((path, commit.trim_matches('"').to_owned()));
            }
        }
    }
    for path in [
        "tests/crosscheck/meta/numerics_inventory.toml",
        "tests/crosscheck/meta/stages.static.toml",
        "tests/crosscheck/meta/parser_handlers/radius_jewels.toml",
        "tests/crosscheck/acceptance/l3-items.toml",
    ] {
        assert!(
            stamped.iter().any(|(at, _)| at == path),
            "{path} names no pob_commit"
        );
    }
    let lock = lock_commit();
    let behind = (stamped.iter())
        .filter(|(_, commit)| *commit != lock)
        .map(|(path, commit)| {
            let path = path.strip_prefix("tests/crosscheck/").unwrap_or(path);
            format!("{path} {commit}")
        });
    let known = PinDivergences::load(&root()).unwrap();
    if let Err(drift) = known.check("pin.stamps").unwrap().verify(behind) {
        panic!("{drift}");
    }
}
