//! The `Engine` class as JavaScript calls it, on `wasm32` (Node): loading the data, the result
//! object and the thrown payloads.

#![cfg(target_arch = "wasm32")]
// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use js_sys::{JSON, Map, Uint8Array};
use serde_json::Value;
use tc_core::RequestBudget;
use tc_data::Manifest;
use tc_wasm::{BuildInput, Engine, calculate, calculation_json, items_json, read_items, tree_json};
use wasm_bindgen::JsValue;
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, build_xml, data_dir, read};

/// The manifest's bytes, and its files by path as the worker passes them.
fn data_files() -> (Vec<u8>, Map) {
    let dir = data_dir();
    let manifest = read(&format!("{dir}/manifest.json"));
    let files = Map::new();
    for entry in Manifest::parse(&manifest).unwrap().files {
        let bytes = Uint8Array::from(read(&format!("{dir}/{}", entry.path)).as_slice());
        files.set(&JsValue::from_str(&entry.path), &bytes);
    }
    (manifest, files)
}

fn stringify(value: &JsValue) -> String {
    JSON::stringify(value).unwrap().as_string().unwrap()
}

#[test]
fn load_then_calculate_xml_returns_the_object_calculation_json_writes() {
    let (manifest, files) = data_files();
    let engine = Engine::load(&manifest, &files).unwrap();
    assert_eq!(engine.pob_commit(), DATA.manifest().pob_commit);
    assert_eq!(engine.tree_version(), "1_0");
    let xml = build_xml("tree-life-witch-l90");
    let object = engine.calculate_xml(&xml).unwrap();
    let rust = calculate(
        &DATA,
        DATA.oracle(),
        BuildInput::Xml(&xml),
        &mut RequestBudget::default(),
    )
    .unwrap();
    let expected: Value = serde_json::from_str(&calculation_json(&rust)).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&stringify(&object)).unwrap(),
        expected
    );
}

#[test]
fn tree_returns_the_object_tree_json_writes() {
    let (manifest, files) = data_files();
    let engine = Engine::load(&manifest, &files).unwrap();
    let object = engine.tree().unwrap();
    let expected: Value = serde_json::from_str(&tree_json(&DATA)).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&stringify(&object)).unwrap(),
        expected
    );
}

#[test]
fn calculate_code_that_is_not_a_build_throws_a_build_payload() {
    let (manifest, files) = data_files();
    let engine = Engine::load(&manifest, &files).unwrap();
    let thrown = engine.calculate_code("!!!!").unwrap_err();
    assert_eq!(
        stringify(&thrown),
        r#"{"source":"build","error":{"kind":"Truncated"}}"#
    );
}

#[test]
fn read_items_returns_the_array_items_json_writes() {
    let (manifest, files) = data_files();
    let engine = Engine::load(&manifest, &files).unwrap();
    let texts = vec!["Rarity: Magic\nRuby Ring".to_owned(), "nothing".to_owned()];
    let object = engine.read_items(texts.clone()).unwrap();
    assert_eq!(stringify(&object), items_json(&read_items(&DATA, &texts)));
}

#[test]
fn load_without_the_listed_files_throws_a_data_payload() {
    let (manifest, _) = data_files();
    let Err(thrown) = Engine::load(&manifest, &Map::new()) else {
        panic!("loaded without files");
    };
    assert_eq!(
        stringify(&thrown),
        r#"{"source":"data","error":{"kind":"MissingFile","message":"constants file is missing"}}"#
    );
}

#[test]
fn load_with_a_file_that_is_not_a_uint8_array_throws_not_bytes() {
    let (manifest, files) = data_files();
    let path = Manifest::parse(&manifest).unwrap().files.remove(0).path;
    files.set(&JsValue::from_str(&path), &JsValue::from_str("text"));
    let Err(thrown) = Engine::load(&manifest, &files) else {
        panic!("loaded a string as a data file");
    };
    assert_eq!(
        stringify(&thrown),
        format!(r#"{{"source":"data","error":{{"kind":"NotBytes","path":"{path}"}}}}"#)
    );
}
