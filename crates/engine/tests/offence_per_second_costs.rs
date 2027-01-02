//! `offence.per_second_costs` in production `calculate`: every cost per second of the player on
//! the trace.v2 fixtures against its golden.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::fs;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{CanonKey, CanonValue};
use tc_engine::calculate;

use common::DATA;
use common::traced::{fixture_xml, golden, traced_fixtures};

/// Fixtures whose speed differs from PoB's before costs per second read it.
const WRONG_SPEED: [&str; 2] = [
    "port-attacks-dual-wield-alternating-warrior-l50",
    "port-skills-flicker-strike-power-charges-monk-l50",
];

/// The player's golden output of fixture `id`.
fn golden_output(id: &str) -> serde_json::Map<String, serde_json::Value> {
    let bytes = fs::read(golden().join(id).join("golden.json")).unwrap();
    let golden: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    golden["actors"]["player"]["output"]
        .as_object()
        .unwrap()
        .clone()
}

fn same(got: Option<&CanonValue>, want: &serde_json::Value) -> bool {
    match (got, want) {
        (Some(CanonValue::Number(got)), serde_json::Value::Number(want)) => {
            want.as_f64() == Some(*got)
        }
        (Some(CanonValue::Bool(got)), serde_json::Value::Bool(want)) => got == want,
        _ => false,
    }
}

#[test]
fn costs_per_second_match_every_golden_where_the_speed_matches() {
    let ids = traced_fixtures();
    assert_eq!(ids.len(), 53);
    let mut mismatched = Vec::new();
    let mut checked = 0;
    for id in &ids {
        let build = Build::from_xml(
            fixture_xml(id).as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default(),
        )
        .unwrap();
        let calculation =
            calculate(&build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap();
        let CanonValue::Object(output) = calculation.output() else {
            panic!("{id}: {:?}", calculation.output());
        };
        let got = |key: &str| output.get(&CanonKey::Str(key.trim_start_matches('/').into()));
        let want = golden_output(id);
        let diffs: Vec<String> = want
            .iter()
            .filter(|(key, _)| key.contains("PerSecond") && !key.ends_with("Raw"))
            .inspect(|_| checked += 1)
            .filter(|(key, want)| !same(got(key), want))
            .map(|(key, want)| format!("{key}: want {want}, got {:?}", got(key)))
            .collect();
        if !diffs.is_empty() {
            mismatched.push(id.as_str());
            assert!(!same(got("/Speed"), &want["/Speed"]), "{id}: {diffs:?}");
        }
    }
    let (wrong_speed, at_pin): (Vec<&str>, Vec<&str>) =
        (mismatched.iter()).partition(|id| WRONG_SPEED.contains(id));
    assert_eq!(wrong_speed, WRONG_SPEED);
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    if let Err(drift) = known
        .check("offence.per_second_costs")
        .unwrap()
        .verify(at_pin)
    {
        panic!("{drift}");
    }
    // offence-corrupted-blood-cry-warrior-l50's golden has no costs per second.
    assert_eq!(checked, 52 * 14);
}
