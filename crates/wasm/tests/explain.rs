//! `explain` and the JSON it writes for JavaScript, on native and on `wasm32` (Node).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::budget::RequestBudget;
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
    match explain(&DATA, input, stat, &mut RequestBudget::default()) {
        Ok(contributions) => explanation_json(contributions.as_deref()),
        Err(error) => error.to_json(),
    }
}

#[test]
fn explain_writes_each_contribution_with_its_kind_value_source_and_tags() {
    let reply = json(BuildInput::Xml(XML), "ColdResist");
    let row = r#"{"kind":"More","value":100,"source":"Custom:A","tags":["Multiplier"]}"#;
    assert!(reply.starts_with('['), "{reply}");
    assert!(reply.contains(row), "{reply}");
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
