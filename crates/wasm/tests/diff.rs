//! `BaseCache::diff` and the JSON it writes for JavaScript, on native and on `wasm32` (Node).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::BTreeSet;

use serde_json::{Map, Value};
use tc_core::budget::RequestBudget;
use tc_data::{NodeId, NodeKind};
use tc_wasm::{BaseCache, BuildInput, Error, calculate, calculation_json, comparison_json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, build_xml};

const FIXTURE: &str = "tree-life-witch-l90";

/// The fixture's build XML, and the same build without an allocated leaf: a node other than the
/// class start with exactly one allocated neighbour, whose removal disconnects nothing else.
fn with_and_without_a_leaf() -> (String, String) {
    let full = build_xml(FIXTURE);
    let list = full
        .split(" nodes=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let allocated: Vec<u32> = list.split(',').map(|id| id.parse().unwrap()).collect();
    let is_allocated = |id: &NodeId| allocated.iter().any(|&own| NodeId::new(own) == *id);
    let leaf = allocated
        .iter()
        .find(|&&id| {
            let node = DATA.node(NodeId::new(id)).unwrap();
            node.kind != NodeKind::ClassStart
                && node.linked.iter().filter(|id| is_allocated(id)).count() == 1
        })
        .unwrap();
    let rest: Vec<String> = (allocated.iter())
        .filter(|&id| id != leaf)
        .map(u32::to_string)
        .collect();
    let without = full.replace(
        &format!(" nodes=\"{list}\""),
        &format!(" nodes=\"{}\"", rest.join(",")),
    );
    (without, full)
}

fn diff(cache: &mut BaseCache, base: &str, candidate: &str) -> Value {
    let comparison = cache.diff(&DATA, DATA.oracle(), base, candidate).unwrap();
    serde_json::from_str(&comparison_json(&comparison)).unwrap()
}

fn calculated(xml: &str) -> Value {
    let budget = &mut RequestBudget::default();
    let calculation = calculate(&DATA, DATA.oracle(), BuildInput::Xml(xml), budget).unwrap();
    serde_json::from_str(&calculation_json(&calculation)).unwrap()
}

fn numbers(output: &Value) -> Map<String, Value> {
    let numbers = output.as_object().unwrap().iter();
    (numbers.filter(|(_, value)| value.is_number()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// The stats whose numbers differ by more than 0.001 between the outputs of two separate full
/// calculations, keyed by stat, each as `[base, compare]`.
fn expected_deltas(base: &Value, compare: &Value) -> Map<String, Value> {
    let (base, compare) = (numbers(&base["output"]), numbers(&compare["output"]));
    let value = |table: &Map<String, Value>, key: &str| {
        table.get(key).and_then(Value::as_f64).unwrap_or(0.0)
    };
    let keys: BTreeSet<&String> = base.keys().chain(compare.keys()).collect();
    keys.into_iter()
        .filter(|key| (value(&compare, key) - value(&base, key)).abs() > 0.001)
        .map(|key| {
            let pair = [value(&base, key), value(&compare, key)];
            (key.clone(), Value::from(pair.to_vec()))
        })
        .collect()
}

fn deltas(reply: &Value) -> Map<String, Value> {
    let rows = reply["deltas"].as_array().unwrap().iter();
    rows.map(|row| {
        let pair = vec![
            row["base"].as_f64().unwrap(),
            row["compare"].as_f64().unwrap(),
        ];
        (row["stat"].as_str().unwrap().to_owned(), Value::from(pair))
    })
    .collect()
}

#[test]
fn diff_of_allocating_a_node_equals_the_change_between_two_full_calculations() {
    let (without, with) = with_and_without_a_leaf();
    let reply = diff(&mut BaseCache::default(), &without, &with);
    let (base, candidate) = (calculated(&without), calculated(&with));
    let expected = expected_deltas(&base, &candidate);

    assert!(!expected.is_empty());
    assert_eq!(deltas(&reply), expected);
    assert_eq!(reply["output"], candidate["output"]);
    assert_eq!(reply["diagnostics"], candidate["diagnostics"]);
}

#[test]
fn diff_recalculates_the_base_when_it_changes() {
    let (without, with) = with_and_without_a_leaf();
    let cache = &mut BaseCache::default();
    let allocate = deltas(&diff(cache, &without, &with));
    let again = deltas(&diff(cache, &without, &with));
    let deallocate = deltas(&diff(cache, &with, &without));

    let swapped: Map<String, Value> = (allocate.iter())
        .map(|(stat, pair)| {
            let pair = pair.as_array().unwrap();
            (
                stat.clone(),
                Value::from(vec![pair[1].clone(), pair[0].clone()]),
            )
        })
        .collect();
    assert_eq!(again, allocate);
    assert_eq!(deallocate, swapped);
}

#[test]
fn diff_of_the_same_build_lists_no_delta() {
    let xml = build_xml(FIXTURE);
    let reply = diff(&mut BaseCache::default(), &xml, &xml);
    assert_eq!(reply["deltas"], Value::Array(Vec::new()));
}

#[test]
fn diff_gives_the_build_error_of_a_rejected_base_or_candidate_and_recovers() {
    let xml = build_xml(FIXTURE);
    let cache = &mut BaseCache::default();
    let rejected = |result| matches!(result, Err(Error::Build(_)));

    assert!(rejected(cache.diff(
        &DATA,
        DATA.oracle(),
        &xml,
        "<PathOfBuilding2>"
    )));
    assert!(rejected(cache.diff(
        &DATA,
        DATA.oracle(),
        "<PathOfBuilding2>",
        &xml
    )));
    assert!(cache.diff(&DATA, DATA.oracle(), &xml, &xml).is_ok());
}
