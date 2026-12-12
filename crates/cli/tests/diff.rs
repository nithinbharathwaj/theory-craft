//! `tc diff`, run as the binary in a checkout: its report, errors and exit codes.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

mod common;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use common::{FIXTURE, assert_failures, repo, stderr, stdout, tc};

#[test]
fn tc_diff_matching_fixture_reports_no_divergence_and_succeeds() {
    let out = tc(&repo(), &["diff", FIXTURE]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    insta::assert_snapshot!("diff_empty_warrior_l1", stdout(&out));
}

/// A checkout whose `empty-warrior-l1` goldens say PoB's life is 81, at the end and at every
/// capture, and its mana 49 at the end only; everything else is the repository's.
fn diverging_checkout() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for path in [
        "data",
        "crates/core/stats/outputs.toml",
        "tests/crosscheck/meta",
        "tests/crosscheck/fixtures-inventory",
        "tests/crosscheck/tolerance.toml",
    ] {
        let to = root.path().join(path);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        symlink(repo().join(path), to).unwrap();
    }
    let golden = format!("tests/crosscheck/golden/L4/{FIXTURE}");
    fs::create_dir_all(root.path().join(&golden)).unwrap();
    let edits: [(&str, &[(&str, &str)]); 4] = [
        ("build.xml", &[]),
        ("mods.json", &[]),
        (
            "golden.json",
            &[
                (r#""/Life":82"#, r#""/Life":81"#),
                (r#""/Mana":50"#, r#""/Mana":49"#),
            ],
        ),
        ("trace.json", &[(r#""/Life":82"#, r#""/Life":81"#)]),
    ];
    for (file, replacements) in edits {
        let mut text = fs::read_to_string(repo().join(&golden).join(file)).unwrap();
        for (from, to) in replacements {
            assert!(text.contains(from), "{file}: {from}");
            text = text.replace(from, to);
        }
        fs::write(root.path().join(&golden).join(file), text).unwrap();
    }
    root
}

#[test]
fn tc_diff_diverging_fixture_names_candidate_stages_values_and_pob_writers() {
    let checkout = diverging_checkout();
    let out = tc(checkout.path(), &["diff", FIXTURE]);
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    insta::assert_snapshot!("diff_diverging", stdout(&out));
}

#[test]
fn tc_diff_errors_name_what_failed_and_exit_with_failure() {
    assert_failures(&[
        (
            &repo(),
            &["diff", "../L4/x"],
            "tc diff: no L4 fixture ../L4/x\n",
        ),
        (
            Path::new("/"),
            &["diff", FIXTURE],
            "tc diff: no theory-craft checkout at or above /\n",
        ),
    ]);
}
