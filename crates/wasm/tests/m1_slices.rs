//! Every fixture of every `M1-*` fixture slice through `tc_wasm::calculate`, on native and on
//! `wasm32` (Node): the output JavaScript receives must match the golden on each of the slice's
//! keys, byte for byte, with no diagnostic but the expected ones. Both targets passing the same assertions is the
//! native-and-WASM equality of PLAN M1-23 (design note 0005 §5).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;

use serde_json::Value;
use tc_core::RequestBudget;
use tc_core::canon::{self, CanonValue};
use tc_crosscheck::compare::{Applicable, ClosedPrefixes, Scope, Verdict, compare};
use tc_crosscheck::tolerance::{Level, Tolerance};
use tc_wasm::{BuildInput, calculate, calculation_json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, REPO, build_xml, list, text};

const SLICES: &str = "tests/crosscheck/fixtures-inventory/slices";

/// A diagnostic a fixture must have, with the setup stage that reports it.
#[derive(Clone, Copy)]
enum Expected {
    /// The pruned nodes, which `crates/crosscheck/tests/setup_mods.rs` checks against the
    /// goldens.
    Pruned(&'static str),
    /// An unsupported mechanic.
    Unsupported(&'static str, &'static str),
}

impl Expected {
    /// The diagnostic as `calculation_json` writes it.
    fn json(self) -> String {
        let (stage, fields) = match self {
            Self::Pruned(nodes) => ("tree", format!(r#""kind":"PrunedNodes","nodes":{nodes}"#)),
            Self::Unsupported(stage, mechanic) => (
                stage,
                format!(r#""kind":"Unsupported","mechanic":"{mechanic}""#),
            ),
        };
        format!(r#"{{{fields},"invocation":"setup.{stage}|player|-|-|main|1"}}"#)
    }
}

/// The diagnostics of each fixture that has any, in order: the nodes its load prunes, and the
/// mechanics a granted skill reports. Every other fixture has no diagnostic.
const DIAGNOSTICS: [(&str, &[Expected]); 9] = [
    (
        "tree-orphan-notable-warrior-l50",
        &[Expected::Pruned("[55,110]")],
    ),
    ("tree-orphan-witch-l50", &[Expected::Pruned("[38646]")]),
    (
        "tree-unlock-constraint-witch-l50",
        &[Expected::Pruned("[49356,42078]")],
    ),
    (
        "tree-weapon-set-orphan-witch-l50",
        &[Expected::Pruned("[30346]")],
    ),
    (
        "tree-weapon-set-second-prune-witch-l50",
        &[Expected::Pruned("[60685,2254]")],
    ),
    (
        "tree-variant-conflict-duelist-l50",
        &[Expected::Pruned("[9029,52449]")],
    ),
    (
        "tree-variant-inferred-duelist-l50",
        &[Expected::Unsupported("tree", "tree.granted_skills")],
    ),
    (
        "tree-variant-option-stats-mercenary-l50",
        &[
            Expected::Unsupported("character", "skills"),
            Expected::Unsupported("tree", "tree.granted_skills"),
        ],
    ),
    (
        "tree-variant-override-hides-duelist-l50",
        &[
            Expected::Unsupported("character", "skills"),
            Expected::Pruned("[52449]"),
            Expected::Unsupported("tree", "tree.granted_skills"),
        ],
    ),
];

/// The diagnostics fixture `id` must have, as `calculation_json` writes them.
fn diagnostics(id: &str) -> String {
    let expected = DIAGNOSTICS
        .iter()
        .find(|(fixture, _)| *fixture == id)
        .map_or(&[][..], |(_, expected)| expected);
    let json: Vec<String> = expected
        .iter()
        .map(|diagnostic| diagnostic.json())
        .collect();
    format!("[{}]", json.join(","))
}

/// A fixture slice's name, fixtures and assertions, every present key compared exactly.
struct Slice {
    name: String,
    fixtures: Vec<String>,
    applicable: Applicable,
}

fn strs(list: &[String]) -> Vec<&str> {
    list.iter().map(String::as_str).collect()
}

/// The `M1-*` slices that list fixtures, by name.
fn m1_slices() -> Vec<Slice> {
    let mut files = list(&format!("{REPO}/{SLICES}"));
    files.sort();
    files
        .iter()
        .filter(|file| file.starts_with("M1-"))
        .map(|file| toml::from_str(&text(&format!("{SLICES}/{file}"))).unwrap())
        .filter(|slice: &toml::Table| slice.contains_key("fixtures"))
        .map(|slice| {
            let list = |field: &str| -> Vec<String> {
                let items = slice[field].as_array().unwrap().iter();
                items
                    .map(|item| item.as_str().unwrap().to_owned())
                    .collect()
            };
            let mut exact = list("keys");
            exact.extend(list("exact_keys"));
            let absent = list("absent_keys");
            Slice {
                name: slice["name"].as_str().unwrap().to_owned(),
                fixtures: list("fixtures"),
                applicable: Applicable::new(&[], &strs(&exact), &strs(&absent)).unwrap(),
            }
        })
        .collect()
}

/// Fixture `id`'s result as JavaScript receives it: the output read back from
/// `calculation_json`, and the JSON text of the diagnostics, which ends it.
fn result(id: &str) -> (CanonValue, String) {
    let xml = build_xml(id);
    let calculation = calculate(&DATA, BuildInput::Xml(&xml), &mut RequestBudget::default());
    let text = calculation_json(&calculation.unwrap());
    let json: Value = serde_json::from_str(&text).unwrap();
    let output = canon::decode(&serde_json::to_vec(&json["output"]).unwrap()).unwrap();
    let (_, diagnostics) = text.rsplit_once(r#","diagnostics":"#).unwrap();
    (output, diagnostics.trim_end_matches('}').to_owned())
}

/// The golden's player output of fixture `id`.
fn golden(id: &str) -> CanonValue {
    let golden = text(&format!("tests/crosscheck/golden/L4/{id}/golden.json"));
    let golden: Value = serde_json::from_str(&golden).unwrap();
    let output = serde_json::to_vec(&golden["actors"]["player"]["output"]).unwrap();
    canon::decode_flat(&output).unwrap()
}

#[test]
fn every_m1_slice_fixture_matches_its_golden_on_the_slice_keys() {
    let slices = m1_slices();
    assert!(slices.iter().any(|slice| slice.name == "M1-23"));
    assert!(slices.iter().any(|slice| slice.name == "M1-23-smoke"));
    let tolerance =
        Tolerance::from_toml("schema = \"tolerance.v1\"\n[default]\nulps = 0\n").unwrap();
    let closed = ClosedPrefixes::new(&[]).unwrap();
    let mut results = BTreeMap::new();
    let mut failures = Vec::new();
    for slice in &slices {
        let scope = Scope {
            level: Level::L4,
            applicable: &slice.applicable,
            closed: &closed,
        };
        for id in &slice.fixtures {
            let (output, diagnostics) = results.entry(id.clone()).or_insert_with(|| result(id));
            let golden = golden(id);
            let expected = canon::flatten(&golden).unwrap();
            let actual = canon::flatten(output).unwrap();
            let comparison = compare(&tolerance, &scope, &expected, &actual).unwrap();
            failures.extend(
                comparison
                    .gate
                    .iter()
                    .filter(|(_, verdict)| **verdict != Verdict::Pass)
                    .map(|(path, verdict)| format!("{} {id} {path:?}: {verdict:?}", slice.name)),
            );
            if *diagnostics != self::diagnostics(id) {
                failures.push(format!("{} {id}: {diagnostics}", slice.name));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
