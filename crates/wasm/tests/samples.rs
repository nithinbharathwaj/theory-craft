//! The contract samples in `tests/samples/`: one checked-in JSON file per payload shape the web
//! worker receives, which the web's schemas are tested against (design note 0005 §3). Each is
//! regenerated here, on native and on `wasm32` (Node), and must equal the file byte for byte.
//! `TC_BLESS_SAMPLES=1 cargo test -p tc-wasm --test samples` rewrites them natively.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_data::GameData;
use tc_wasm::{BuildInput, Error, calculate, calculation_json, config_state, config_state_json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, REPO, build_xml, data_dir, read};

/// A level-1 build of class `class` with no nodes, and `config` as its config section.
fn xml(class: u32, config: &str) -> String {
    format!(
        concat!(
            r#"<PathOfBuilding2><Build level="1" targetVersion="0_1"/><Tree activeSpec="1">"#,
            r#"<Spec treeVersion="1_0" classInternalId="{class}" ascendancyInternalId="" "#,
            r#"nodes=""/></Tree>{config}</PathOfBuilding2>"#,
        ),
        class = class,
        config = config,
    )
}

fn reply(input: BuildInput<'_>, budget: &mut RequestBudget) -> String {
    match calculate(&DATA, DATA.oracle(), input, budget) {
        Ok(calculation) => calculation_json(&calculation),
        Err(error) => error.to_json(),
    }
}

fn xml_reply(xml: &str) -> String {
    reply(BuildInput::Xml(xml), &mut RequestBudget::default())
}

fn config_state_reply(xml: &str) -> String {
    let budget = &mut RequestBudget::default();
    match config_state(&DATA, BuildInput::Xml(xml), budget) {
        Ok(state) => config_state_json(&state),
        Err(error) => error.to_json(),
    }
}

/// Each sample's file name and the payload it holds.
fn samples() -> Vec<(&'static str, String)> {
    let unknown_line = concat!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1">"#,
        r#"<CustomModifierBlock enabled="true" title="A">unknown</CustomModifierBlock>"#,
        r#"</ConfigSet></Config>"#,
    );
    let manifest = read(&format!("{}/manifest.json", data_dir()));
    let data_error = GameData::load(&manifest, |_| None).unwrap_err();
    let one_step = BudgetLimits::default().with(Counter::ScheduleSteps, 1);
    let one_node = BudgetLimits::default().with(Counter::XmlNodes, 1);
    let uber_fireball = concat!(
        r#"<Skills><SkillSet id="1"><Skill><Gem skillId="FireballPlayer"/></Skill></SkillSet>"#,
        r#"</Skills><Config activeConfigSet="1"><ConfigSet id="1">"#,
        r#"<Input name="enemyIsBoss" string="Uber"/></ConfigSet></Config>"#,
    );
    let boss_skill = concat!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1">"#,
        r#"<Input name="presetBossSkills" string="Atziri Flameblast"/></ConfigSet></Config>"#,
    );
    vec![
        ("result-clean.json", xml_reply(&build_xml("empty-witch-l1"))),
        (
            "result-pruned-nodes.json",
            xml_reply(&build_xml("tree-orphan-witch-l50")),
        ),
        ("result-mod-line.json", xml_reply(&xml(1, unknown_line))),
        ("error-invalid-build.json", xml_reply(&xml(5, ""))),
        (
            "config-state-new.json",
            config_state_reply(&build_xml("empty-witch-l1")),
        ),
        (
            "config-state-boss-skill.json",
            config_state_reply(&xml(1, boss_skill)),
        ),
        (
            "config-state-uber-fireball.json",
            config_state_reply(&xml(1, uber_fireball)),
        ),
        ("error-build.json", xml_reply("<PathOfBuilding2>")),
        ("error-data.json", Error::Data(data_error).to_json()),
        (
            "error-budget-exceeded.json",
            reply(
                BuildInput::Xml(&build_xml("empty-witch-l1")),
                &mut RequestBudget::new(one_step),
            ),
        ),
        (
            "error-build-budget-exceeded.json",
            reply(
                BuildInput::Xml(&build_xml("empty-witch-l1")),
                &mut RequestBudget::new(one_node),
            ),
        ),
    ]
}

fn path(name: &str) -> String {
    format!("{REPO}/crates/wasm/tests/samples/{name}")
}

#[cfg(not(target_arch = "wasm32"))]
fn bless(name: &str, payload: &str) -> bool {
    let blessing = std::env::var_os("TC_BLESS_SAMPLES").is_some_and(|value| value == "1");
    if blessing {
        std::fs::write(path(name), format!("{payload}\n")).unwrap();
    }
    blessing
}

#[cfg(target_arch = "wasm32")]
fn bless(_: &str, _: &str) -> bool {
    false
}

#[test]
fn every_sample_equals_the_payload_the_api_writes_now() {
    let mut stale = Vec::new();
    for (name, payload) in samples() {
        if bless(name, &payload) {
            continue;
        }
        let committed = String::from_utf8(read(&path(name))).unwrap();
        if committed.strip_suffix('\n') != Some(payload.as_str()) {
            stale.push(name);
        }
    }
    assert!(
        stale.is_empty(),
        "stale samples {stale:?}; regenerate with TC_BLESS_SAMPLES=1 and review the diff"
    );
}
