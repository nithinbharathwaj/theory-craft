//! The tree screen's pathing on native and on `wasm32` (Node): the ops JavaScript receives are
//! those `tc_build::pathing` makes, in `l6-ops.v1` form.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use serde_json::{Value, json};
use tc_build::Tree;
use tc_core::RequestBudget;
use tc_wasm::{BuildInput, TreeEdit, edit_json, path_json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, build_xml};

fn edit(xml: &str, edit: TreeEdit) -> Result<Value, String> {
    let tree = Tree::new(&DATA);
    let ops: Result<Value, String> = edit_json(
        &DATA,
        DATA.oracle(),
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
    let path: Value = serde_json::from_str(
        &path_json(
            &DATA,
            DATA.oracle(),
            &tree,
            BuildInput::Xml(&xml),
            4,
            budget,
        )
        .unwrap(),
    )
    .unwrap();
    let path: Vec<u64> = path["path"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_u64().unwrap())
        .collect();
    assert_eq!(path.first(), Some(&4));
    let ops = edit(&xml, TreeEdit::Alloc(4)).unwrap();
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
    let ops = edit(&xml, TreeEdit::Dealloc(4203)).unwrap();
    let ops = ops["ops"].as_array().unwrap();
    assert!(ops.iter().all(|op| op["op"] == "dealloc"), "{ops:?}");
    assert!(ops.contains(&json!({"op": "dealloc", "node_id": 4203})));
}

#[test]
fn edit_json_of_a_refused_edit_is_an_invalid_op_payload() {
    let xml = build_xml("tree-life-witch-l90");
    assert_eq!(
        edit(&xml, TreeEdit::Dealloc(4)).unwrap_err(),
        r#"{"source":"build","error":{"kind":"InvalidOp","fault":"NotAllocated"}}"#
    );
    let unknown = TreeEdit::SetVariant { node: 4, effect: 1 };
    assert_eq!(
        edit(&xml, unknown).unwrap_err(),
        r#"{"source":"build","error":{"kind":"InvalidOp","fault":"UnknownVariant"}}"#
    );
}

#[test]
fn edit_json_refuses_a_build_whose_items_grant_jewel_sockets() {
    let voices = "Rarity: UNIQUE
Voices
Sapphire
Variant: 2 Sinister Sockets
Variant: 3 Sinister Sockets
Selected Variant: 1
Limited to: 1
{variant:1}Allocates 2 Sinister Jewel sockets
{variant:2}Allocates 3 Sinister Jewel sockets
Corrupted";
    let xml = build_xml("tree-life-witch-l90").replacen(
        "<ItemSet ",
        &format!(r#"<Item id="1">{voices}</Item><ItemSet "#),
        1,
    );
    assert_eq!(
        edit(&xml, TreeEdit::Alloc(4)).unwrap_err(),
        r#"{"source":"build","error":{"kind":"InvalidOp","fault":"Unmodelled"}}"#
    );
}
