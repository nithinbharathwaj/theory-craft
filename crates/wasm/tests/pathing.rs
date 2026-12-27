//! The tree screen's pathing on native and on `wasm32` (Node): the ops JavaScript receives are
//! those `tc_build::pathing` makes, in `l6-ops.v1` form.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use serde_json::{Value, json};
use tc_build::Tree;
use tc_core::RequestBudget;
use tc_wasm::{BuildInput, TreeEdit, edit_json, edit_xml, path_json, spec_json, variant_json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, build_xml};

fn edit(xml: &str, edit: &TreeEdit) -> Result<Value, String> {
    let tree = Tree::new(&DATA);
    let ops: Result<Value, String> = edit_json(
        &tree,
        BuildInput::Xml(xml),
        edit,
        &mut RequestBudget::default(),
    )
    .map(|json| serde_json::from_str(&json).unwrap())
    .map_err(|error| error.to_json());
    if let Ok(ops) = &ops {
        conforms(&ops["ops"]);
    }
    ops
}

#[cfg(not(target_arch = "wasm32"))]
fn conforms(ops: &Value) {
    let schema: Value =
        serde_json::from_str(&common::text("tests/crosscheck/schema/l6-ops.v1.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let errors: Vec<String> = validator.iter_errors(ops).map(|e| e.to_string()).collect();
    assert!(errors.is_empty(), "{ops}: {errors:?}");
}

#[cfg(target_arch = "wasm32")]
fn conforms(_: &Value) {}

#[test]
fn edit_json_writes_the_path_ops_and_path_json_the_path() {
    let xml = build_xml("tree-life-witch-l90");
    let tree = Tree::new(&DATA);
    let budget = &mut RequestBudget::default();
    let path: Value =
        serde_json::from_str(&path_json(&tree, BuildInput::Xml(&xml), 4, budget).unwrap()).unwrap();
    let path: Vec<u64> = path["path"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_u64().unwrap())
        .collect();
    assert_eq!(path.first(), Some(&4));
    let ops = edit(&xml, &TreeEdit::Alloc(4)).unwrap();
    let alloc: Vec<Value> = path
        .iter()
        .rev()
        .map(|id| json!({"op": "alloc", "node_id": id}))
        .collect();
    assert_eq!(ops, json!({ "ops": alloc }));
}

#[test]
fn edit_json_of_a_dealloc_writes_l6_ops() {
    let xml = build_xml("tree-life-witch-l90");
    let ops = edit(&xml, &TreeEdit::Dealloc(4203)).unwrap();
    let ops = ops["ops"].as_array().unwrap();
    assert!(ops.iter().all(|op| op["op"] == "dealloc"), "{ops:?}");
    assert!(ops.contains(&json!({"op": "dealloc", "node_id": 4203})));
}

#[test]
fn edit_json_of_a_refused_edit_is_an_invalid_op_payload() {
    let xml = build_xml("tree-life-witch-l90");
    assert_eq!(
        edit(&xml, &TreeEdit::Dealloc(4)).unwrap_err(),
        r#"{"source":"build","error":{"kind":"InvalidOp","fault":"NotAllocated"}}"#
    );
    let unknown = TreeEdit::SetVariant { node: 4, effect: 1 };
    assert_eq!(
        edit(&xml, &unknown).unwrap_err(),
        r#"{"source":"build","error":{"kind":"InvalidOp","fault":"UnknownVariant"}}"#
    );
}

fn edited(xml: &str, edits: &[TreeEdit]) -> String {
    let tree = Tree::new(&DATA);
    let reply = edit_xml(&tree, xml, edits, &mut RequestBudget::default()).unwrap();
    let reply: Value = serde_json::from_str(&reply).unwrap();
    reply["xml"].as_str().unwrap().to_owned()
}

/// The text before the active spec's start and after its end, with the `Build` element's
/// `ascendClassName` blanked.
fn outside_spec(xml: &str) -> (String, String) {
    let start = xml.find("<Spec").unwrap();
    let end = xml.rfind("</Spec>").unwrap() + "</Spec>".len();
    let blank = |text: &str| {
        let Some(at) = text.find("ascendClassName=\"") else {
            return text.to_owned();
        };
        let value = at + "ascendClassName=\"".len();
        let close = value + text[value..].find('"').unwrap();
        format!("{}{}", &text[..value], &text[close..])
    };
    (blank(&xml[..start]), xml[end..].to_owned())
}

#[test]
fn edit_xml_allocates_a_path_and_keeps_every_byte_outside_the_spec() {
    let xml = build_xml("tree-life-witch-l90");
    let out = edited(&xml, &[TreeEdit::Alloc(4)]);
    assert_eq!(outside_spec(&out), outside_spec(&xml));
    assert!(out.contains(r#"ascendClassName="None""#), "{out}");
    let tree = Tree::new(&DATA);
    let budget = &mut RequestBudget::default();
    let path: Value =
        serde_json::from_str(&path_json(&tree, BuildInput::Xml(&xml), 4, budget).unwrap()).unwrap();
    let after: Value =
        serde_json::from_str(&path_json(&tree, BuildInput::Xml(&out), 4, budget).unwrap()).unwrap();
    assert_eq!(path["path"].as_array().unwrap().len(), 21);
    assert_eq!(after, json!({"path": []}));
}

#[test]
fn edit_xml_changes_the_ascendancy_and_prunes_what_hung_on_it() {
    let xml = build_xml("tree-variant-inferred-duelist-l50");
    let out = edited(
        &xml,
        &[TreeEdit::SetAscendancy(Some("Duelist2".to_owned()))],
    );
    assert!(out.contains(r#"ascendClassName="Knight""#), "{out}");
    assert!(out.contains(r#"ascendancyInternalId="Duelist2""#), "{out}");
    let spec = &out[out.find("<Spec").unwrap()..];
    let nodes = &spec[spec.find("nodes=\"").unwrap() + 7..];
    let nodes: Vec<&str> = nodes[..nodes.find('"').unwrap()].split(',').collect();
    for gone in ["635", "9029", "5252", "62386"] {
        assert!(!nodes.contains(&gone), "{nodes:?}");
    }
    assert!(nodes.contains(&"39383"), "{nodes:?}");
}

#[test]
fn edit_xml_of_a_refused_edit_is_an_invalid_op_payload() {
    let tree = Tree::new(&DATA);
    let xml = build_xml("tree-life-witch-l90");
    let refused = edit_xml(
        &tree,
        &xml,
        &[TreeEdit::SetAscendancy(Some("Duelist2".to_owned()))],
        &mut RequestBudget::default(),
    )
    .unwrap_err();
    assert_eq!(
        refused.to_json(),
        r#"{"source":"build","error":{"kind":"InvalidOp","fault":"UnknownAscendancy"}}"#
    );
}

#[test]
fn variant_json_gives_the_chosen_or_inferred_variant() {
    let tree = Tree::new(&DATA);
    let budget = &mut RequestBudget::default();
    let mut variant = |xml: &str, node| {
        let json = variant_json(&tree, BuildInput::Xml(xml), node, budget).unwrap();
        serde_json::from_str::<Value>(&json).unwrap()
    };
    let inferred = build_xml("tree-variant-inferred-duelist-l50");
    assert_eq!(variant(&inferred, 635), json!({"variant": 20051}));
    let chosen = build_xml("tree-variant-override-deadeye-l50");
    assert_eq!(variant(&chosen, 42416), json!({"variant": 41875}));
    assert_eq!(variant(&chosen, 4), json!({"variant": null}));
}

#[test]
fn spec_json_gives_the_class_and_ascendancy() {
    let budget = &mut RequestBudget::default();
    let spec = |xml: &str, budget: &mut RequestBudget| {
        serde_json::from_str::<Value>(&spec_json(BuildInput::Xml(xml), budget).unwrap()).unwrap()
    };
    let duelist = build_xml("tree-variant-inferred-duelist-l50");
    assert_eq!(
        spec(&duelist, budget),
        json!({"classId": 3, "ascendancy": "Duelist1"})
    );
    let witch = build_xml("tree-life-witch-l90");
    assert_eq!(
        spec(&witch, budget),
        json!({"classId": 1, "ascendancy": null})
    );
}
