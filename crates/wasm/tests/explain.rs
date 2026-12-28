//! `explain` and the JSON it writes for JavaScript, on native and on `wasm32` (Node).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::budget::RequestBudget;
use tc_core::model::Source;
use tc_engine::{Contribution, ContributionKind, Term};
use tc_wasm::{BuildInput, explain, explanation_json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::DATA;

const XML: &str = concat!(
    r#"<PathOfBuilding2><Build level="1" targetVersion="0_1"/><Tree activeSpec="1">"#,
    r#"<Spec treeVersion="1_0" classInternalId="1" ascendancyInternalId="" nodes=""/></Tree>"#,
    r#"<Config activeConfigSet="1"><ConfigSet id="1">"#,
    r#"<CustomModifierBlock enabled="true" title="A">Doubles Elemental Resistances</CustomModifierBlock>"#,
    r#"</ConfigSet></Config></PathOfBuilding2>"#,
);

fn json(input: BuildInput<'_>, stat: &str) -> String {
    match explain(
        &DATA,
        DATA.oracle(),
        input,
        stat,
        &mut RequestBudget::default(),
    ) {
        Ok(contributions) => explanation_json(contributions.as_deref(), &DATA),
        Err(error) => error.to_json(),
    }
}

#[test]
fn explain_writes_each_contribution_with_its_term_kind_value_source_and_tags() {
    let reply = json(BuildInput::Xml(XML), "ColdResist");
    let row = concat!(
        r#"{"term":"Value","kind":"More","value":100,"source":"Custom:A","sourceName":null,"#,
        r#""tags":["Multiplier"]}"#,
    );
    assert!(reply.starts_with('['), "{reply}");
    assert!(reply.contains(row), "{reply}");
}

#[test]
fn explanation_json_names_a_passive_source_and_writes_a_missing_source_as_null() {
    let node = DATA.nodes().first().unwrap();
    let row = |source: Option<Source>| Contribution {
        term: Term::Maximum,
        kind: ContributionKind::Base,
        value: 5.5,
        source,
        tags: Box::new(["Condition"]),
    };
    let rows = [
        row(Some(Source::new(&format!("Tree:{}", node.id)))),
        row(None),
    ];
    let tree = format!(
        r#"{{"term":"Maximum","kind":"Base","value":5.5,"source":"Tree:{}","sourceName":"{}","tags":["Condition"]}}"#,
        node.id, node.name
    );
    let none = r#"{"term":"Maximum","kind":"Base","value":5.5,"source":null,"sourceName":null,"tags":["Condition"]}"#;
    assert_eq!(
        explanation_json(Some(&rows), &DATA),
        format!("[{tree},{none}]")
    );
}

#[test]
fn explain_code_gives_the_breakdown_of_its_xml() {
    let code = tc_build::encode(XML.as_bytes());
    assert_eq!(
        json(BuildInput::Code(&code), "Life"),
        json(BuildInput::Xml(XML), "Life")
    );
}

#[test]
fn explain_stat_without_a_breakdown_writes_null() {
    assert_eq!(json(BuildInput::Xml(XML), "Armour"), "null");
}

#[test]
fn explain_rejected_build_writes_its_build_error() {
    assert_eq!(
        json(BuildInput::Xml("<a/>"), "Life"),
        r#"{"source":"build","error":{"kind":"NotABuild"}}"#
    );
}
