//! The contract samples in `tests/samples/`: one checked-in JSON file per payload shape the web
//! worker receives, which the web's schemas are tested against (design note 0005 §3). Each is
//! regenerated here, on native and on `wasm32` (Node), and must equal the file byte for byte.
//! `TC_BLESS_SAMPLES=1 cargo test -p tc-wasm --test samples` rewrites them natively.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use serde_json::Value;
use tc_build::Tree;
use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_crosscheck::pin_divergences::{self, PinDivergences};
use tc_data::GameData;
use tc_wasm::{
    BuildInput, Error, TreeEdit, calculate, calculation_json, edit_json, items_json, path_json,
    read_items,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, REPO, build_xml, data_dir, read, text};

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

fn edit_reply(xml: &str, edit: TreeEdit) -> String {
    let tree = Tree::new(&DATA);
    edit_json(
        &tree,
        BuildInput::Xml(xml),
        edit,
        &mut RequestBudget::default(),
    )
    .unwrap_or_else(|error| error.to_json())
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
    let ring = concat!(
        "Item Class: Rings\nRarity: Rare\nDoom Spiral\nRuby Ring\n--------\nQuality: +5%\n",
        "Item Level: 80\n--------\n{enchant}+10% to Fire Resistance\n",
        "+8% to Fire Resistance (implicit)\n--------\n{crafted}+20 to maximum Life\n",
        "Grants the wearer a sense of doom\n--------\nCorrupted",
    );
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
        (
            "items-read.json",
            items_json(&read_items(&DATA, &[ring, "not an item"])),
        ),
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
            edit_reply(&tree_build, TreeEdit::Alloc(4)),
        ),
        ("pathing/path.json", path),
        (
            "pathing/error-invalid-op.json",
            edit_reply(&tree_build, TreeEdit::Dealloc(4)),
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

/// The L4 golden each result sample's output must equal. `result-mod-line.json` is the level-1
/// class-1 build without nodes of `empty-witch-l1`, plus a custom line the parser does not
/// answer, which adds no mod.
const GOLDENS: [(&str, &str); 3] = [
    ("result-clean.json", "empty-witch-l1"),
    ("result-mod-line.json", "empty-witch-l1"),
    ("result-pruned-nodes.json", "tree-orphan-witch-l50"),
];

fn golden_differences(name: &str, payload: &str) -> Vec<String> {
    let Some((_, fixture)) = GOLDENS.iter().find(|(sample, _)| *sample == name) else {
        return Vec::new();
    };
    let golden = text(&format!("tests/crosscheck/golden/L4/{fixture}/golden.json"));
    let golden: Value = serde_json::from_str(&golden).unwrap();
    let golden = &golden["actors"]["player"]["output"];
    let ours: Value = serde_json::from_str(payload).unwrap();
    let Value::Object(output) = &ours["output"] else {
        panic!("{name} holds no output");
    };
    let mut ours = Vec::new();
    for (stat, value) in output {
        flatten(stat.clone(), value, &mut ours);
    }
    (ours.into_iter())
        .filter_map(|(stat, value)| {
            let pob = golden.get(format!("/{stat}"));
            let same = match (value.as_f64(), pob.and_then(Value::as_f64)) {
                (Some(ours), Some(pob)) => ours.to_bits() == pob.to_bits(),
                _ => pob == Some(value),
            };
            let shown = || pob.map_or_else(|| "absent".to_owned(), Value::to_string);
            (!same).then(|| format!("{name} output/{stat} golden={} ours={value}", shown()))
        })
        .collect()
}

/// Each stat of `value` under `path`, a hand's table split into its stats as the golden's
/// `/<hand>/<stat>` keys are; a tagged value such as `{"$t": "empty"}` stays whole.
fn flatten<'v>(path: String, value: &'v Value, out: &mut Vec<(String, &'v Value)>) {
    match value {
        Value::Object(table) if !table.contains_key("$t") => {
            for (stat, value) in table {
                flatten(format!("{path}/{stat}"), value, out);
            }
        }
        _ => out.push((path, value)),
    }
}

#[test]
fn every_sample_equals_the_payload_the_api_writes_now() {
    let mut diverging = Vec::new();
    for (name, payload) in samples() {
        diverging.extend(golden_differences(name, &payload));
        if bless(name, &payload) {
            continue;
        }
        let committed = String::from_utf8(read(&path(name))).unwrap();
        if committed.strip_suffix('\n') != Some(payload.as_str()) {
            diverging.push(name.to_owned());
        }
    }
    let known = PinDivergences::from_toml(&text(pin_divergences::PATH), |path| Ok(text(path)));
    if let Err(drift) = known
        .unwrap()
        .check("wasm.samples")
        .unwrap()
        .verify(&diverging)
    {
        panic!("{drift}regenerate stale samples with TC_BLESS_SAMPLES=1 and review the diff");
    }
}
