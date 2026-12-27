//! The tree payload on native and on `wasm32` (Node): every node's render fields are the tree's
//! own, as the committed node data holds them, the group centres are the tree's scaled, and the
//! geometry is the one `treeGeometry()` gives.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;

use serde_json::{Value, json};
use tc_data::FileName;
use tc_wasm::{TREE_VERSION, tree_geometry_json, tree_json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, data_dir, read};

fn exported() -> Value {
    serde_json::from_str(&tree_json(&DATA)).unwrap()
}

fn records(file: FileName) -> String {
    let path = &DATA.manifest().file(file).unwrap().path;
    String::from_utf8(read(&format!("{}/{path}", data_dir()))).unwrap()
}

/// The renderer's kind of a node record, from PoB's `type` and the tree's `isAttribute`.
fn kind(record: &Value) -> &'static str {
    let attribute = record["tree"]["isAttribute"] == json!(true);
    match record["type"].as_str().unwrap() {
        "Normal" if attribute => "attribute",
        "Normal" => "normal",
        "Notable" => "notable",
        "Keystone" => "keystone",
        "Socket" => "jewelSocket",
        "OnlyImage" => "onlyImage",
        "AscendClassStart" => "ascendancyStart",
        "ClassStart" => "classStart",
        other => panic!("node type {other}"),
    }
}

fn or_null(value: &Value) -> Value {
    if value.is_null() || value == "" {
        Value::Null
    } else {
        value.clone()
    }
}

fn list(value: &Value) -> Value {
    if value.is_array() {
        value.clone()
    } else {
        json!([])
    }
}

/// A multiple-choice variant node's options as the payload writes them: each tree option's
/// `effectId` and name with the stat lines of the option at its position.
fn variants(record: &Value) -> Value {
    if record["tree"]["isMultipleChoiceVariant"] != json!(true) {
        return json!([]);
    }
    let options = record["options"].as_array().unwrap();
    let tree_options = record["tree"]["options"].as_array().unwrap();
    let variants: Vec<Value> = options
        .iter()
        .zip(tree_options)
        .map(|(option, tree_option)| {
            json!({
                "effectId": tree_option["effectId"],
                "name": tree_option["name"],
                "stats": list(&option["sd"]),
            })
        })
        .collect();
    json!(variants)
}

fn requirement(tree: &Value) -> Value {
    let requirement = &tree["variantRequirement"];
    if requirement.is_null() {
        return Value::Null;
    }
    json!({"node": requirement["nodeId"], "effect": requirement["effectId"]})
}

#[test]
fn tree_json_gives_every_node_its_trees_kind_names_and_art() {
    let pob: BTreeMap<u64, Value> = records(FileName::Nodes)
        .lines()
        .map(|line| {
            let node: Value = serde_json::from_str(line).unwrap();
            (node["id"].as_u64().unwrap(), node)
        })
        .collect();
    let exported = exported();
    let nodes = exported["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), pob.len());
    for node in nodes {
        let id = node["id"].as_u64().unwrap();
        let record = &pob[&id];
        let tree = &record["tree"];
        let want = json!({
            "id": id,
            "x": record["x"],
            "y": record["y"],
            "angle": record["angle"],
            "group": tree["group"],
            "kind": kind(record),
            "name": tree["name"],
            "ascendancy": or_null(&tree["ascendancyName"]),
            "icon": or_null(&tree["icon"]),
            "nodeOverlay": or_null(&tree["nodeOverlay"]),
            "activeEffectImage": or_null(&tree["activeEffectImage"]),
            "unlockConstraint": list(&tree["unlockConstraint"]["nodes"]),
            "classesStart": list(&tree["classesStart"]),
            "variants": variants(record),
            "variantRequirement": requirement(tree),
            "stats": list(&record["sd"]),
        });
        assert_eq!(node, &want, "node {id}");
    }
}

#[test]
fn tree_json_writes_no_empty_text_in_any_field_that_may_be_null() {
    let exported = exported();
    for node in exported["nodes"].as_array().unwrap() {
        let overlay = node["nodeOverlay"]
            .as_object()
            .into_iter()
            .flat_map(|o| o.values());
        let texts = ["ascendancy", "icon", "activeEffectImage"]
            .iter()
            .map(|field| &node[field])
            .chain(overlay)
            .chain(node["classesStart"].as_array().unwrap());
        for text in texts {
            assert_ne!(text, "", "node {}", node["id"]);
        }
    }
}

#[test]
fn tree_json_gives_every_group_its_scaled_centre_by_id() {
    let tree: Value = serde_json::from_str(&records(FileName::Tree)).unwrap();
    let scale = tree["scaleImage"].as_f64().unwrap();
    let pob = tree["groups"].as_array().unwrap();
    let exported = exported();
    let groups = exported["groups"].as_array().unwrap();
    assert_eq!(groups.len(), pob.len());
    for ((id, want), group) in (1..).zip(pob).zip(groups) {
        assert_eq!(group["id"], json!(id));
        for axis in ["x", "y"] {
            let scaled = want[axis].as_f64().unwrap() * scale;
            assert_eq!(
                group[axis].as_f64().unwrap().to_bits(),
                scaled.to_bits(),
                "group {id} {axis}"
            );
        }
    }
}

#[test]
fn tree_json_writes_its_version_then_nodes_groups_and_the_geometrys_edges_in_field_order() {
    let json = tree_json(&DATA);
    let exported = exported();
    let first = &exported["nodes"][0];
    let fields = [
        "id",
        "x",
        "y",
        "angle",
        "group",
        "kind",
        "name",
        "ascendancy",
        "icon",
        "nodeOverlay",
        "activeEffectImage",
        "unlockConstraint",
        "classesStart",
        "variants",
        "variantRequirement",
        "stats",
    ];
    let node: Vec<String> = fields
        .iter()
        .map(|field| format!("\"{field}\":{}", first[field]))
        .collect();
    let prefix = format!(
        "{{\"version\":{TREE_VERSION},\"nodes\":[{{{}}},",
        node.join(",")
    );
    assert!(json.starts_with(&prefix), "{}", &json[..prefix.len()]);
    let groups = json.find("],\"groups\":[{").unwrap();
    let edges = json.find("],\"edges\":[{").unwrap();
    assert!(groups < edges);
    let geometry: Value = serde_json::from_str(&tree_geometry_json(DATA.tree_geometry())).unwrap();
    assert_eq!(exported["edges"], geometry["edges"]);
}
