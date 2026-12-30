//! `tc diff`, run as the binary in a checkout: its report, errors and exit codes.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use common::{FIXTURE, assert_failures, repo, stderr, stdout, tc};

const GOLDEN: &str = "tests/crosscheck/golden/L4/empty-warrior-l1";
const META: &str = "tests/crosscheck/meta";
const SLICES: &str = "tests/crosscheck/fixtures-inventory/slices";

/// A checkout with copies of the meta files, the slices and `empty-warrior-l1`'s goldens, which a
/// test may change, and links to the rest it reads.
fn checkout() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for path in [
        "data",
        "crates/core/stats/outputs.toml",
        "tests/crosscheck/tolerance.toml",
    ] {
        let to = root.path().join(path);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        symlink(repo().join(path), to).unwrap();
    }
    for dir in [GOLDEN, META, SLICES] {
        fs::create_dir_all(root.path().join(dir)).unwrap();
        for entry in fs::read_dir(repo().join(dir)).unwrap() {
            let from = entry.unwrap().path();
            if !from.is_file() {
                continue;
            }
            fs::copy(&from, root.path().join(dir).join(from.file_name().unwrap())).unwrap();
        }
    }
    root
}

/// Replaces every `from` with `to` in the checkout's file `path`, which must hold `from`.
fn edit(root: &Path, path: &str, from: &str, to: &str) {
    let text = fs::read_to_string(root.join(path)).unwrap();
    assert!(text.contains(from), "{path}: {from}");
    fs::write(root.join(path), text.replace(from, to)).unwrap();
}

/// Runs `tc diff empty-warrior-l1` in a checkout that `change` has changed, checks its exit code
/// and returns its report.
fn diff_in(change: impl FnOnce(&Path), code: i32) -> String {
    let checkout = checkout();
    change(checkout.path());
    let out = tc(checkout.path(), &["diff", FIXTURE]);
    assert_eq!(out.status.code(), Some(code), "{}", stderr(&out));
    let root = checkout.path().to_str().unwrap();
    stdout(&out).to_owned() + &stderr(&out).replace(root, "<checkout>")
}

fn at_pin(test: &str, body: fn()) {
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    if let Err(drift) = known.run(&format!("{}::{test}", file!()), body) {
        panic!("{drift}");
    }
}

#[test]
fn tc_diff_matching_fixture_reports_no_divergence_and_succeeds() {
    at_pin(
        "tc_diff_matching_fixture_reports_no_divergence_and_succeeds",
        tc_diff_matching_fixture_reports_no_divergence_and_succeeds_at_pin,
    );
}

fn tc_diff_matching_fixture_reports_no_divergence_and_succeeds_at_pin() {
    let out = tc(&repo(), &["diff", FIXTURE]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    insta::assert_snapshot!("diff_empty_warrior_l1", stdout(&out));
}

#[test]
fn tc_diff_diverging_fixture_names_candidate_stages_values_and_pob_writers() {
    at_pin(
        "tc_diff_diverging_fixture_names_candidate_stages_values_and_pob_writers",
        tc_diff_diverging_fixture_names_candidate_stages_values_and_pob_writers_at_pin,
    );
}

fn tc_diff_diverging_fixture_names_candidate_stages_values_and_pob_writers_at_pin() {
    let report = diff_in(
        |root| {
            let golden = format!("{GOLDEN}/golden.json");
            edit(root, &golden, r#""/Life":82"#, r#""/Life":81"#);
            edit(root, &golden, r#""/Mana":50"#, r#""/Mana":49"#);
            edit(
                root,
                &format!("{GOLDEN}/trace.json"),
                r#""/Life":82"#,
                r#""/Life":81"#,
            );
        },
        3,
    );
    insta::assert_snapshot!("diff_diverging", report);
}

#[test]
fn tc_diff_divergence_only_at_a_checkpoint_still_diverges() {
    at_pin(
        "tc_diff_divergence_only_at_a_checkpoint_still_diverges",
        tc_diff_divergence_only_at_a_checkpoint_still_diverges_at_pin,
    );
}

fn tc_diff_divergence_only_at_a_checkpoint_still_diverges_at_pin() {
    let report = diff_in(
        |root| {
            edit(
                root,
                &format!("{GOLDEN}/trace.json"),
                r#""/Life":82"#,
                r#""/Life":81"#,
            )
        },
        3,
    );
    insta::assert_snapshot!("diff_trace_only", report);
}

#[test]
fn tc_diff_build_the_engine_rejects_scores_every_record_as_error_and_diverges() {
    at_pin(
        "tc_diff_build_the_engine_rejects_scores_every_record_as_error_and_diverges",
        tc_diff_build_the_engine_rejects_scores_every_record_as_error_and_diverges_at_pin,
    );
}

fn tc_diff_build_the_engine_rejects_scores_every_record_as_error_and_diverges_at_pin() {
    let report = diff_in(
        |root| {
            fs::write(
                root.join(format!("{GOLDEN}/build.xml")),
                "<PathOfBuilding2>",
            )
            .unwrap()
        },
        3,
    );
    insta::assert_snapshot!("diff_rejected_build", report);
}

#[test]
fn tc_diff_fixture_no_oracle_slice_scores_is_not_compared() {
    let out = tc(&repo(), &["diff", "proj-dual-wield-warrior-l50"]);
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    insta::assert_snapshot!("diff_not_compared", stdout(&out));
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

/// A change to a checkout.
type Change = fn(&Path);

/// A slice that lists `empty-warrior-l1` with `fields`.
fn add_slice(root: &Path, fields: &str) {
    let text = format!(
        "schema = \"slice.v1\"\nname = \"Z\"\nmode = [\"oracle\"]\nfixtures = [\"{FIXTURE}\"]\n{fields}\n"
    );
    fs::write(root.join(format!("{SLICES}/Z.toml")), text).unwrap();
}

#[test]
fn tc_diff_broken_or_disagreeing_corpus_files_exit_with_failure() {
    let cases: [(Change, &str); 6] = [
        (
            |root| fs::write(root.join(format!("{META}/checkpoint_map.toml")), "[[map]").unwrap(),
            "map_malformed",
        ),
        (
            |root| fs::remove_file(root.join(format!("{META}/checkpoint_map.toml"))).unwrap(),
            "map_missing",
        ),
        (
            |root| {
                edit(
                    root,
                    &format!("{META}/writers.toml"),
                    "writers.v1",
                    "writers.v2",
                )
            },
            "writers_schema",
        ),
        (
            |root| add_slice(root, "actors = [\"player\"]\nkeys = [\"/Minion/Life\"]"),
            "slice_under_absent",
        ),
        (
            |root| add_slice(root, "actors = [\"minion\"]\nkeys = [\"/Life\"]"),
            "slice_minion",
        ),
        (
            |root| add_slice(root, "actors = [\"player\"]\nkeys = [\"/Life\"]"),
            "slice_exact_conflict",
        ),
    ];
    let reports: Vec<String> = cases
        .iter()
        .map(|(change, name)| format!("{name}: {}", diff_in(change, 1)))
        .collect();
    insta::assert_snapshot!("diff_corpus_errors", reports.concat());
}
