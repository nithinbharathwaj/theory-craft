//! The ailment stages in production `calculate`: every damaging ailment output of the player on
//! the trace.v2 fixtures against its golden, both where PoB writes it and where it does not. The
//! keys compared are the golden's and ours, so a write the engine omits fails as surely as one
//! it adds; the fixtures where PoB deals each ailment are pinned by name.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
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

/// The fixtures on which PoB deals bleed or poison, by the golden key holding a DPS above 0.
const DEALING: [(&str, &[&str]); 3] = [
    (
        "/BleedDPS",
        &[
            "offence-bleed-base-duration-warrior-l50",
            "offence-bleed-crit-magnitude-warrior-l50",
        ],
    ),
    (
        "/PoisonDPS",
        &[
            "offence-poison-chaos-doubled-warrior-l50",
            "offence-poison-single-chaos-warrior-l50",
            "offence-poison-stack-warrior-l50",
        ],
    ),
    (
        "/TotalPoisonDPS",
        &[
            "offence-poison-chaos-doubled-warrior-l50",
            "offence-poison-stack-warrior-l50",
        ],
    ),
];

/// The outputs the ailment stages write whole, without a hand prefix.
const WHOLE: [&str; 9] = [
    "EnemyAilmentThreshold",
    "BurningGroundDPS",
    "BurningGroundFromIgnite",
    "CausticGroundDPS",
    "CausticGroundFromPoison",
    "ChaosPoisonChance",
    "TotalBleedDPS",
    "TotalPoisonDPS",
    "TotalIgniteDPS",
];

/// The damaging ailments, which prefix the rest of their outputs.
const AILMENTS: [&str; 3] = ["Bleed", "Poison", "Ignite"];

/// What follows an ailment's name in its outputs.
const PER_AILMENT: [&str; 14] = [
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
];

/// Whether the output `key` (`/Name` or `/MainHand/Name`) is one the ailment stages write.
fn is_ailment_output(key: &str) -> bool {
    let name = key.rsplit('/').next().unwrap();
    WHOLE.contains(&name)
        || AILMENTS
            .iter()
            .filter_map(|ailment| name.strip_prefix(ailment))
            .any(|rest| PER_AILMENT.contains(&rest) || is_range(rest))
}

/// Whether `rest` is a damage type's `Min` or `Max`, as in `IgniteFireMin`.
fn is_range(rest: &str) -> bool {
    ["Physical", "Lightning", "Cold", "Fire", "Chaos"]
        .iter()
        .filter_map(|kind| rest.strip_prefix(kind))
        .any(|end| end == "Min" || end == "Max")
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
    assert_eq!(ids.len(), 58);
    let mut mismatched = Vec::new();
    let mut igniting = 0;
    let mut dealing: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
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
        for (key, _) in DEALING {
            if want.get(key).and_then(serde_json::Value::as_f64) > Some(0.0) {
                dealing.entry(key).or_default().push(id.as_str());
            }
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
    for (key, fixtures) in DEALING {
        assert_eq!(dealing.get(key).map(Vec::as_slice), Some(fixtures), "{key}");
    }
}
