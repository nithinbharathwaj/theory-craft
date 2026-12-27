//! The ailment stages in production `calculate`: every damaging ailment output of the player on
//! the trace.v2 fixtures against its golden, both where PoB writes it and where it does not.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::BTreeSet;
use std::fs;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{CanonKey, CanonValue};
use tc_engine::calculate;

use common::DATA;
use common::traced::{fixture_xml, golden, traced_fixtures};

/// Fixtures whose hit damage differs from PoB's before ignite reads it.
const WRONG_HIT_DAMAGE: [&str; 2] = [
    "port-skills-inverted-resist-frozen-sorceress-l50",
    "port-skills-pinnacle-of-power-sorceress-l50",
];

/// The pass and actor outputs the ailment stages write, without a hand prefix.
const STATS: [&str; 22] = [
    "EnemyAilmentThreshold",
    "BurningGroundDPS",
    "BurningGroundFromIgnite",
    "ChanceOnHit",
    "ChanceOnCrit",
    "Chance",
    "DPS",
    "Damage",
    "StacksMax",
    "ChancePerHit",
    "Duration",
    "StackPotential",
    "StackPotentialPercent",
    "RollAverage",
    "MagnitudeEffect",
    "EffMult",
    "UnmitigatedDamage",
    "TotalBleedDPS",
    "TotalPoisonDPS",
    "TotalIgniteDPS",
    "Min",
    "Max",
];

/// Whether the output `key` (`/Name` or `/MainHand/Name`) is one the ailment stages write.
fn is_ailment_output(key: &str) -> bool {
    let name = key.rsplit('/').next().unwrap();
    if STATS[..3].contains(&name) || STATS[17..20].contains(&name) {
        return true;
    }
    let ranged = ["Bleed", "Ignite"]
        .iter()
        .filter_map(|ailment| name.strip_prefix(ailment))
        .flat_map(|rest| {
            ["Physical", "Lightning", "Cold", "Fire", "Chaos"]
                .iter()
                .filter_map(move |kind| rest.strip_prefix(kind))
        })
        .any(|end| STATS[20..].contains(&end));
    ranged
        || ["Bleed", "Poison", "Ignite"]
            .iter()
            .filter_map(|ailment| name.strip_prefix(ailment))
            .any(|rest| STATS[3..17].contains(&rest))
}

/// Every leaf of `value` under `prefix`, keyed as the golden keys it.
fn leaves(prefix: &str, value: &CanonValue, out: &mut Vec<(String, CanonValue)>) {
    match value {
        CanonValue::Object(fields) => {
            for (key, field) in fields {
                if let CanonKey::Str(key) = key {
                    leaves(&format!("{prefix}/{key}"), field, out);
                }
            }
        }
        leaf => out.push((prefix.to_owned(), leaf.clone())),
    }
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
fn ailment_outputs_match_every_golden_where_the_hit_damage_matches() {
    let ids = traced_fixtures();
    assert_eq!(ids.len(), 52);
    let mut mismatched = Vec::new();
    let mut igniting = 0;
    for id in &ids {
        let build = Build::from_xml(
            fixture_xml(id).as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default(),
        )
        .unwrap();
        let calculation =
            calculate(&build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap();
        let mut got = Vec::new();
        leaves("", calculation.output(), &mut got);
        let got: Vec<_> = got
            .into_iter()
            .filter(|(key, _)| is_ailment_output(key))
            .collect();
        let bytes = fs::read(golden().join(id).join("golden.json")).unwrap();
        let golden: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let want = golden["actors"]["player"]["output"].as_object().unwrap();
        let keys: BTreeSet<&str> = want
            .keys()
            .map(String::as_str)
            .filter(|key| is_ailment_output(key))
            .chain(got.iter().map(|(key, _)| key.as_str()))
            .collect();
        if keys.contains("/IgniteDPS") {
            igniting += 1;
        }
        let value = |key: &str| got.iter().find(|(held, _)| held == key).map(|(_, v)| v);
        let diffs: Vec<String> = keys
            .iter()
            .filter(|key| !same(value(key), want.get(**key)))
            .map(|key| format!("{key}: want {:?}, got {:?}", want.get(*key), value(key)))
            .collect();
        if !diffs.is_empty() {
            mismatched.push(id.as_str());
            assert!(WRONG_HIT_DAMAGE.contains(&id.as_str()), "{id}: {diffs:?}");
        }
    }
    assert_eq!(mismatched, WRONG_HIT_DAMAGE);
    assert_eq!(igniting, 11);
}
