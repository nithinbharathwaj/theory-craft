//! `tc calc`, run as the binary in a checkout: its report, errors and exit codes.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::fs;
use std::path::Path;

use common::{FIXTURE, assert_failures, repo, stderr, stdout, tc};

fn differing_from_golden(report: &str) -> Vec<String> {
    let path = repo().join(format!("tests/crosscheck/golden/L4/{FIXTURE}/golden.json"));
    let golden: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let output = &golden["actors"]["player"]["output"];
    let lines = report.lines().map(|line| line.split_once(" = ").unwrap());
    // A float JSON cannot hold, such as -0, is the canonical `{"$f": "<text>"}` on both sides.
    let tagged = |value: &serde_json::Value| value["$f"].as_str().map(str::to_owned);
    let bits = |text: &str| {
        let tag = serde_json::from_str(text).ok().as_ref().and_then(tagged);
        (tag.as_deref().unwrap_or(text).parse::<f64>().ok()).map(f64::to_bits)
    };
    lines
        .filter(|(key, ours)| match &output[key] {
            serde_json::Value::Number(golden) => golden.as_f64().map(f64::to_bits) != bits(ours),
            serde_json::Value::Bool(golden) => golden.to_string() != *ours,
            golden => match tagged(golden) {
                Some(golden) => bits(&golden) != bits(ours),
                // Another canonical value, such as the `{"$t": "empty"}` of an empty table.
                None => {
                    serde_json::from_str::<serde_json::Value>(ours)
                        .ok()
                        .as_ref()
                        != Some(golden)
                }
            },
        })
        .map(|(key, ours)| format!("{key} golden={} ours={ours}", output[key]))
        .collect()
}

#[test]
fn tc_calc_fixture_prints_the_player_output_as_its_xml_and_code_do() {
    let out = tc(&repo().join("crates"), &["calc", FIXTURE]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    let diverging = differing_from_golden(stdout(&out));
    if let Err(drift) = known.check("cli.calc").unwrap().verify(diverging) {
        panic!("{drift}");
    }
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
fn tc_calc_mods_parser_calculates_with_our_parser_and_oracle_is_the_default() {
    let oracle = tc(&repo(), &["calc", "--mods", "oracle", FIXTURE]);
    assert_eq!(oracle.status.code(), Some(0), "{}", stderr(&oracle));
    assert_eq!(oracle.stdout, tc(&repo(), &["calc", FIXTURE]).stdout);
    let parser = tc(&repo(), &["calc", "--mods", "parser", FIXTURE]);
    assert_eq!(parser.status.code(), Some(0), "{}", stderr(&parser));
    assert_eq!(parser.stdout, oracle.stdout);
}

#[test]
fn tc_calc_errors_name_what_failed_and_exit_with_failure() {
    assert_failures(&[
        (
            &repo(),
            &["calc", "no-such-fixture"],
            "tc calc: no L4 fixture no-such-fixture\n",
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
    ]);
}
