//! PLAN M4-02 on native and on `wasm32` (Node): the tree geometry JavaScript receives equals
//! PoB's bit for bit. Node positions are checked against PoB's `x`, `y` and `angle` in the
//! committed node data, and edges against the connectors `harness/lua/gen_geometry.lua`
//! recorded in `tests/crosscheck/golden/geometry/edges.jsonl`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::f64::consts::FRAC_PI_2;

use serde_json::Value;
use tc_data::FileName;
use tc_wasm::tree_geometry_json;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, data_dir, read, text};

const EDGES: &str = "tests/crosscheck/golden/geometry/edges.jsonl";

/// The geometry as JavaScript receives it.
fn exported() -> Value {
    serde_json::from_str(&tree_geometry_json(DATA.tree_geometry())).unwrap()
}

fn bits(value: &Value) -> u64 {
    value.as_f64().unwrap().to_bits()
}

#[test]
fn tree_geometry_places_every_node_where_pob_does() {
    let path = &DATA.manifest().file(FileName::Nodes).unwrap().path;
    let nodes = read(&format!("{}/{path}", data_dir()));
    let pob: BTreeMap<u64, Value> = String::from_utf8(nodes)
        .unwrap()
        .lines()
        .map(|line| {
            let node: Value = serde_json::from_str(line).unwrap();
            (node["id"].as_u64().unwrap(), node)
        })
        .collect();
    let exported = exported();
    let ours = exported["nodes"].as_array().unwrap();
    assert_eq!(ours.len(), pob.len());
    for node in ours {
        let id = node["id"].as_u64().unwrap();
        let want = &pob[&id];
        for field in ["x", "y", "angle"] {
            assert_eq!(bits(&node[field]), bits(&want[field]), "node {id} {field}");
        }
    }
}

#[test]
fn tree_geometry_draws_every_edge_as_pob_does() {
    let exported = exported();
    let ours = exported["edges"].as_array().unwrap();
    let pob: Vec<Value> = text(EDGES)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(ours.len(), pob.len());
    for (edge, want) in ours.iter().zip(&pob) {
        let id = format!("{}:{}", want["from"], want["to"]);
        for field in ["from", "to", "shape"] {
            assert_eq!(edge[field], want[field], "edge {id} {field}");
        }
        if want["shape"] != "arc" {
            continue;
        }
        assert_eq!(edge["orbit"], want["orbit"], "edge {id} orbit");
        for i in 0..2 {
            assert_eq!(
                bits(&edge["centre"][i]),
                bits(&want["centre"][i]),
                "edge {id} centre"
            );
        }
        assert_eq!(
            bits(&edge["start"]),
            bits(&want["angle"]),
            "edge {id} start"
        );
        let sweep = edge["sweep"].as_f64().unwrap();
        let mirrored = sweep > FRAC_PI_2;
        assert_eq!(
            Value::Bool(mirrored),
            want["mirrored"],
            "edge {id} mirrored"
        );
        let quad = if mirrored { sweep / 2.0 } else { sweep };
        assert_eq!(quad.to_bits(), bits(&want["arcAngle"]), "edge {id} sweep");
    }
}
