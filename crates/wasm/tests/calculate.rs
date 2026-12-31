//! `calculate` and the JSON it writes for JavaScript, on native and on `wasm32` (Node): a
//! fixture's result, the code and XML paths, diagnostics, and the typed error of each input over a
//! limit.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_crosscheck::pin_divergences::{self, PinDivergences};
use tc_wasm::{BuildInput, RustModParser, calculate, calculation_json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, RULES, build_xml, text};

/// What JavaScript receives for `input`: the result, or the thrown payload.
fn reply(input: BuildInput<'_>, budget: &mut RequestBudget) -> String {
    match calculate(&DATA, DATA.oracle(), input, budget) {
        Ok(calculation) => calculation_json(&calculation),
        Err(error) => error.to_json(),
    }
}

fn json(input: BuildInput<'_>) -> String {
    reply(input, &mut RequestBudget::default())
}

const FIXTURE: &str = "custom-defences-monk-l50";

#[test]
fn calculate_xml_writes_the_golden_life_and_no_diagnostics() {
    let result: Value = serde_json::from_str(&json(BuildInput::Xml(&build_xml(FIXTURE)))).unwrap();
    let golden = text(&format!("tests/crosscheck/golden/L4/{FIXTURE}/golden.json"));
    let golden: Value = serde_json::from_str(&golden).unwrap();
    assert_eq!(
        result["output"]["Life"],
        golden["actors"]["player"]["output"]["/Life"]
    );
    assert!(result["output"]["Life"].is_number());
    assert_eq!(result["diagnostics"], Value::Array(Vec::new()));
}

#[test]
fn calculate_code_gives_the_result_of_its_xml() {
    let xml = build_xml(FIXTURE);
    let code = tc_build::encode(xml.as_bytes());
    assert_eq!(json(BuildInput::Code(&code)), json(BuildInput::Xml(&xml)));
}

#[test]
fn calculate_line_not_in_the_source_writes_a_mod_line_diagnostic() {
    let xml = concat!(
        r#"<PathOfBuilding2><Build level="1" targetVersion="0_1"/><Tree activeSpec="1">"#,
        r#"<Spec treeVersion="1_0" classInternalId="1" ascendancyInternalId="" nodes=""/></Tree>"#,
        r#"<Config activeConfigSet="1"><ConfigSet id="1">"#,
        r#"<CustomModifierBlock enabled="true" title="A">unknown</CustomModifierBlock>"#,
        r#"</ConfigSet></Config></PathOfBuilding2>"#,
    );
    let reply = json(BuildInput::Xml(xml));
    let diagnostics = concat!(
        r#","diagnostics":[{"kind":"ModLine","origin":{"kind":"Custom","block":0},"#,
        r#""line":"unknown","problem":"NotInSource","#,
        r#""invocation":"setup.custom_mods|player|-|-|main|1"}],"skillFlags":"#,
    );
    assert!(reply.contains(diagnostics), "{reply}");
}

#[test]
fn calculate_writes_the_main_skills_flags_after_the_diagnostics() {
    let xml = concat!(
        r#"<PathOfBuilding2><Build level="1" targetVersion="0_1" mainSocketGroup="1"/>"#,
        r#"<Tree activeSpec="1"><Spec treeVersion="1_0" classInternalId="1" "#,
        r#"ascendancyInternalId="" nodes=""/></Tree><Skills><SkillSet id="1"><Skill>"#,
        r#"<Gem skillId="FireballPlayer" level="1" quality="0"/></Skill></SkillSet></Skills>"#,
        r#"</PathOfBuilding2>"#,
    );
    let result: Value = serde_json::from_str(&json(BuildInput::Xml(xml))).unwrap();
    let flags: Vec<&str> = result["skillFlags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|flag| flag.as_str().unwrap())
        .collect();
    assert!(flags.contains(&"selfCast"), "{flags:?}");
    assert!(flags.is_sorted(), "{flags:?}");
}

#[test]
fn calculate_input_over_a_limit_throws_its_typed_build_error() {
    let mib = 1024 * 1024;
    let bomb = tc_build::encode(&vec![b' '; 16 * mib + 1]);
    let deep = format!("<PathOfBuilding2>{}", "<a>".repeat(64));
    let long = "A".repeat(2 * mib + 1);
    let rows = [
        (
            BuildInput::Code(&bomb),
            r#"{"source":"build","error":{"kind":"XmlTooLarge","max":16777216}}"#.to_owned(),
        ),
        (
            BuildInput::Xml(&deep),
            r#"{"source":"build","error":{"kind":"TooDeep","max":64}}"#.to_owned(),
        ),
        (
            BuildInput::Code(&long),
            format!(
                r#"{{"source":"build","error":{{"kind":"CodeTooLarge","len":{},"max":{}}}}}"#,
                2 * mib + 1,
                2 * mib
            ),
        ),
    ];
    for (input, expected) in rows {
        assert_eq!(json(input), expected);
    }
}

#[test]
fn calculate_out_of_budget_throws_budget_exceeded() {
    let limits = BudgetLimits::default().with(Counter::ScheduleSteps, 1);
    let xml = build_xml(FIXTURE);
    let budget = &mut RequestBudget::new(limits);
    assert_eq!(
        reply(BuildInput::Xml(&xml), budget),
        r#"{"source":"calc","error":{"kind":"BudgetExceeded","stage":"request","counter":"ScheduleSteps"}}"#
    );
}

/// A result's top-level fields, with each output stat as `output/<stat>`.
fn fields(json: &str) -> BTreeMap<String, Value> {
    let Value::Object(result) = serde_json::from_str(json).unwrap() else {
        panic!("{json} is not an object");
    };
    let mut fields = BTreeMap::new();
    for (key, value) in result {
        match (key.as_str(), value) {
            ("output", Value::Object(stats)) => {
                fields.extend(
                    stats
                        .into_iter()
                        .map(|(stat, v)| (format!("output/{stat}"), v)),
                );
            }
            (_, value) => {
                fields.insert(key, value);
            }
        }
    }
    fields
}

#[test]
fn calculate_with_our_parser_reproduces_the_oracle_result() {
    let xml = build_xml(FIXTURE);
    let parser = RustModParser::new(&RULES);
    let budget = &mut RequestBudget::default();
    let parsed = calculate(&DATA, &parser, BuildInput::Xml(&xml), budget).unwrap();
    assert!(budget.used(Counter::ParsedLines) > 0);
    let ours = fields(&calculation_json(&parsed));
    let oracle = fields(&json(BuildInput::Xml(&xml)));
    let paths: BTreeSet<&String> = ours.keys().chain(oracle.keys()).collect();
    let shown = |value: Option<&Value>| value.map_or("absent".to_owned(), Value::to_string);
    let differing = (paths.into_iter())
        .filter(|path| ours.get(*path) != oracle.get(*path))
        .map(|path| {
            let (golden, ours) = (shown(oracle.get(path)), shown(ours.get(path)));
            format!("{path} golden={golden} ours={ours}")
        });
    let known = PinDivergences::from_toml(&text(pin_divergences::PATH), |path| Ok(text(path)));
    if let Err(drift) = known
        .unwrap()
        .check("wasm.parser_parity")
        .unwrap()
        .verify(differing)
    {
        panic!("{drift}");
    }
}
