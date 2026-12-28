//! The contract samples in `tests/samples/`: one checked-in JSON file per payload shape the web
//! worker receives, which the web's schemas are tested against (design note 0005 §3). Each is
//! regenerated here, on native and on `wasm32` (Node), and must equal the file byte for byte.
//! `TC_BLESS_SAMPLES=1 cargo test -p tc-wasm --test samples` rewrites them natively.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_build::Tree;
use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_data::GameData;
use tc_wasm::{
    BaseCache, BuildInput, Error, TreeEdit, calculate, calculation_json, comparison_json,
    edit_json, edit_xml, path_json, spec_json, variant_json,
};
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

fn edit_reply(xml: &str, edit: &TreeEdit) -> String {
    let tree = Tree::new(&DATA);
    edit_json(
        &tree,
        BuildInput::Xml(xml),
        edit,
        &mut RequestBudget::default(),
    )
    .unwrap_or_else(|error| error.to_json())
}

/// A build whose spec PoB reads despite odd saving: a space and a trailing comma in its node
/// list, an invalid variant override, and repeated `Overrides` and `AttributeOverride` elements.
const EDIT_INPUT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
	<!-- a comment the edit keeps -->
	<Build level="1" targetVersion="0_1" className="Witch" ascendClassName="None"/>
	<Tree activeSpec="1">
		<Spec treeVersion="1_0" classInternalId="1" ascendClassId="0" ascendancyInternalId="" nodes="54447 44871,">
			<Overrides><VariantOverride nodeId="1" effectId="2"/></Overrides>
			<Overrides><AttributeOverride strNodes="" dexNodes="" intNodes=""/><AttributeOverride strNodes="" dexNodes="" intNodes=""/></Overrides>
		</Spec>
	</Tree>
	<Notes>a &amp; b</Notes>
</PathOfBuilding2>"#;

/// The samples of the tree screen's edits.
fn edit_samples(tree: &Tree) -> Vec<(&'static str, String)> {
    vec![
        ("pathing/edit-input.xml", EDIT_INPUT.to_owned()),
        (
            "pathing/edit-xml.json",
            edit_xml(
                tree,
                EDIT_INPUT,
                &[TreeEdit::SetAscendancy(Some("Witch2".to_owned()))],
                &mut RequestBudget::default(),
            )
            .unwrap_or_else(|error| error.to_json()),
        ),
        (
            "pathing/spec.json",
            spec_json(
                BuildInput::Xml(&build_xml("tree-variant-inferred-duelist-l50")),
                &mut RequestBudget::default(),
            )
            .unwrap_or_else(|error| error.to_json()),
        ),
        (
            "pathing/variant.json",
            variant_json(
                tree,
                BuildInput::Xml(&build_xml("tree-variant-inferred-duelist-l50")),
                635,
                &mut RequestBudget::default(),
            )
            .unwrap_or_else(|error| error.to_json()),
        ),
    ]
}

/// A level-1 Witch compared with the same build given `Doubles Elemental Resistances`.
fn diff_reply() -> String {
    let doubled = concat!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1">"#,
        r#"<CustomModifierBlock enabled="true" title="A">Doubles Elemental Resistances</CustomModifierBlock>"#,
        r#"</ConfigSet></Config>"#,
    );
    let comparison = BaseCache::default().diff(&DATA, DATA.oracle(), &xml(1, ""), &xml(1, doubled));
    comparison.map_or_else(
        |error| error.to_json(),
        |comparison| comparison_json(&comparison),
    )
}

/// Each sample's file name and the payload it holds.
fn samples() -> Vec<(&'static str, String)> {
    let unknown_line = concat!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1">"#,
        r#"<CustomModifierBlock enabled="true" title="A">unknown</CustomModifierBlock>"#,
        r#"</ConfigSet></Config>"#,
    );
    let fireball = concat!(
        r#"<Skills><SkillSet id="1"><Skill><Gem skillId="FireballPlayer" level="1"/>"#,
        r#"</Skill></SkillSet></Skills>"#,
    );
    let manifest = read(&format!("{}/manifest.json", data_dir()));
    let data_error = GameData::load(&manifest, |_| None).unwrap_err();
    let one_step = BudgetLimits::default().with(Counter::ScheduleSteps, 1);
    let one_node = BudgetLimits::default().with(Counter::XmlNodes, 1);
    let tree_build = build_xml("tree-life-witch-l90");
    let tree = Tree::new(&DATA);
    let path = path_json(
        &tree,
        BuildInput::Xml(&tree_build),
        4,
        &mut RequestBudget::default(),
    )
    .unwrap();
    vec![
        ("result-clean.json", xml_reply(&build_xml("empty-witch-l1"))),
        (
            "result-pruned-nodes.json",
            xml_reply(&build_xml("tree-orphan-witch-l50")),
        ),
        ("result-mod-line.json", xml_reply(&xml(1, unknown_line))),
        ("result-unsupported.json", xml_reply(&xml(1, fireball))),
        ("error-invalid-build.json", xml_reply(&xml(5, ""))),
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
        (
            "pathing/ops.json",
            edit_reply(&tree_build, &TreeEdit::Alloc(4)),
        ),
        ("pathing/path.json", path),
        (
            "pathing/error-invalid-op.json",
            edit_reply(&tree_build, &TreeEdit::Dealloc(4)),
        ),
        ("diff/result.json", diff_reply()),
    ]
    .into_iter()
    .chain(edit_samples(&tree))
    .collect()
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
