//! `offence.skill_dot` and `offence.combined_dps` in production `calculate`: the skill DoT and
//! combined DPS outputs of the player on the trace.v2 fixtures against their goldens.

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

const TYPES: [&str; 5] = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];

const KEYS: [&str; 14] = [
    "/TotalDot",
    "/TotalDotInstance",
    "/TotalDotCalcSection",
    "/CorruptingBloodDPS",
    "/TotalDotDPS",
    "/showTotalDotDPS",
    "/CombinedDPS",
    "/CombinedAvg",
    "/WithDotDPS",
    "/WithBleedDPS",
    "/WithPoisonDPS",
    "/WithIgniteDPS",
    "/CullingDPS",
    "/ReservationDPS",
];

const INPUTS: [&str; 13] = [
    "/TotalDPS",
    "/AverageDamage",
    "/CullMultiplier",
    "/ReservationDpsMultiplier",
    "/BurningGroundDPS",
    "/BleedDPS",
    "/TotalBleedDPS",
    "/PoisonDPS",
    "/TotalPoisonDPS",
    "/IgniteDPS",
    "/TotalIgniteDPS",
    "/IgniteDamage",
    "/BleedDamage",
];

/// The fixture whose skill deals damage over time of its own.
const SKILL_DOT: &str = "port-skills-contagion-cost-efficiency-witch-l50";

fn golden_output(id: &str) -> serde_json::Map<String, serde_json::Value> {
    let bytes = fs::read(golden().join(id).join("golden.json")).unwrap();
    let golden: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    golden["actors"]["player"]["output"]
        .as_object()
        .unwrap()
        .clone()
}

fn same(got: Option<&CanonValue>, want: Option<&serde_json::Value>) -> bool {
    match (got, want) {
        (None, None) => true,
        (Some(CanonValue::Number(got)), Some(serde_json::Value::Number(want))) => {
            want.as_f64() == Some(*got)
        }
        (Some(CanonValue::Bool(got)), Some(serde_json::Value::Bool(want))) => got == want,
        _ => false,
    }
}

#[test]
fn dot_and_combined_dps_match_every_golden_where_their_inputs_match() {
    let ids = traced_fixtures();
    assert_eq!(ids.len(), 52);
    let type_keys: Vec<String> = TYPES
        .iter()
        .flat_map(|kind| [format!("/{kind}Dot"), format!("/{kind}DotEffMult")])
        .collect();
    let keys: Vec<&str> = KEYS
        .iter()
        .copied()
        .chain(type_keys.iter().map(String::as_str))
        .collect();
    let mut matched = Vec::new();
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
        let differ = |key: &str| !same(got(key), want.get(key));
        let diffs: Vec<String> = (keys.iter().filter(|key| differ(key)))
            .map(|key| format!("{key}: want {:?}, got {:?}", want.get(*key), got(key)))
            .collect();
        if diffs.is_empty() {
            matched.push(id.as_str());
        } else {
            let inputs: Vec<&str> = INPUTS.iter().copied().filter(|key| differ(key)).collect();
            assert!(!inputs.is_empty(), "{id}: {diffs:?}");
        }
    }
    assert!(matched.contains(&SKILL_DOT), "{matched:?}");
    assert_eq!(matched.len(), 43, "{matched:?}");
}
