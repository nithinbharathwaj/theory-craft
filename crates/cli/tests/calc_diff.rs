//! `tc calc` and `tc diff`, run as the binary in a checkout: their reports, errors and exit
//! codes.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TC: &str = env!("CARGO_BIN_EXE_tc");
const FIXTURE: &str = "empty-warrior-l1";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn tc(dir: &Path, args: &[&str]) -> Output {
    Command::new(TC)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> &str {
    std::str::from_utf8(&out.stdout).unwrap()
}

fn stderr(out: &Output) -> &str {
    std::str::from_utf8(&out.stderr).unwrap()
}

#[test]
fn tc_calc_fixture_prints_the_player_output_as_its_xml_and_code_do() {
    let out = tc(&repo().join("crates"), &["calc", FIXTURE]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    insta::assert_snapshot!("calc_empty_warrior_l1", stdout(&out));

    let xml_path = repo().join(format!("tests/crosscheck/golden/L4/{FIXTURE}/build.xml"));
    let from_xml = tc(&repo(), &["calc", xml_path.to_str().unwrap()]);
    assert_eq!(from_xml.stdout, out.stdout);
    let code = tc_build::encode(&fs::read(&xml_path).unwrap());
    let from_code = tc(&repo(), &["calc", &code]);
    assert_eq!(from_code.stdout, out.stdout);
    let dir = tempfile::tempdir().unwrap();
    let code_file = dir.path().join("build.txt");
    fs::write(&code_file, format!("{code}\n")).unwrap();
    let from_code_file = tc(&repo(), &["calc", code_file.to_str().unwrap()]);
    assert_eq!(from_code_file.stdout, out.stdout);
}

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
    let link = |path: &str| {
        let to = root.path().join(path);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        symlink(repo().join(path), to).unwrap();
    };
    for path in [
        "data",
        "crates/core/stats/outputs.toml",
        "tests/crosscheck/meta",
        "tests/crosscheck/fixtures-inventory",
        "tests/crosscheck/tolerance.toml",
    ] {
        link(path);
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
fn tc_calc_and_diff_errors_name_what_failed_and_exit_with_failure() {
    let cases: [(&Path, &[&str], &str); 5] = [
        (
            &repo(),
            &["calc", "no-such-fixture"],
            "tc calc: no L4 fixture no-such-fixture\n",
        ),
        (
            &repo(),
            &["diff", "../L4/x"],
            "tc diff: no L4 fixture ../L4/x\n",
        ),
        (
            &repo(),
            &["calc", "eJ!!"],
            "tc calc: reading the build: build code is truncated\n",
        ),
        (
            Path::new("/"),
            &["calc", FIXTURE],
            "tc calc: no theory-craft checkout at or above /\n",
        ),
        (
            Path::new("/"),
            &["diff", FIXTURE],
            "tc diff: no theory-craft checkout at or above /\n",
        ),
    ];
    for (dir, args, message) in cases {
        let out = tc(dir, args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert_eq!(stderr(&out), message, "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
}
