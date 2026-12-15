//! PLAN M3-02: the injected state of an `offence.entry` capture, re-projected, equals the
//! capture, on three pass-validation fixtures (a dual wield, Full DPS with two skills, and a
//! minion with the enemy).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_crosscheck::Error;
use tc_crosscheck::attribution::{InstanceKey, parse_trace_captures};
use tc_crosscheck::injected::{InjectedPoints, checkpoint, instance_pairs};
use tc_engine::ActorRef;
use tc_engine::testkit::{Layer, ctx_from_checkpoint};
use tc_moddb::Precision;

const FIXTURES: [&str; 3] = [
    "pass-dual-wield-maces-warrior-l50",
    "pass-fulldps-two-skills-sorceress-l50",
    "pass-minion-enemy-witch-l50",
];

fn trace(id: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path: PathBuf = root.join(format!("tests/crosscheck/golden/L4/{id}/trace.json"));
    fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

/// The `offence.entry` keys of a trace, in capture order.
fn entry_keys(bytes: &[u8]) -> Vec<InstanceKey> {
    let captures = parse_trace_captures(bytes).unwrap();
    captures
        .into_iter()
        .map(|instance| instance.key)
        .filter(|key| key.point.as_str() == "offence.entry")
        .collect()
}

/// The `mods` of the actor's ModDb object and of each parent in the capture `key`, as the trace
/// holds them.
fn captured_mods(doc: &Value, key: &InstanceKey, actor: &str) -> Vec<CanonValue> {
    let capture = doc["captures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|capture| {
            capture["point"] == key.point.as_str()
                && capture["pass"] == key.pass.as_str()
                && capture["actor"] == key.actor.as_str()
                && capture["skill"] == key.skill.as_ref().map_or("", |s| s.as_str())
                && capture["occurrence"] == key.occurrence.get()
        })
        .unwrap();
    let mut layers = Vec::new();
    let mut at = capture["state"]["refs"][format!("/layers/{actor}")].as_str();
    while let Some(reference) = at {
        let object = &doc["objects"][reference.strip_prefix("object:").unwrap()];
        let mods = object["data"]["mods"].to_string();
        layers.push(canon::decode(mods.as_bytes()).unwrap());
        at = object["refs"]["/parent"].as_str();
    }
    layers
}

/// A ModDb layer's mods as PoB's `modDB.mods` holds them: a list per name.
fn projected_mods(layer: &Layer) -> String {
    let mut by_name: BTreeMap<CanonKey, Vec<CanonValue>> = BTreeMap::new();
    for modifier in &layer.mods {
        let name = CanonKey::Str(modifier.name.to_pob());
        by_name.entry(name).or_default().push(modifier.into());
    }
    let projected = if by_name.is_empty() {
        CanonValue::Empty
    } else {
        let lists = by_name.into_iter().map(|(k, v)| (k, CanonValue::Array(v)));
        CanonValue::Object(lists.collect())
    };
    canon::encode(&projected)
}

#[test]
fn injected_offence_entry_state_re_projects_to_the_capture() {
    let mut checked = 0;
    for id in FIXTURES {
        let bytes = trace(id);
        let doc: Value = serde_json::from_slice(&bytes).unwrap();
        let keys = entry_keys(&bytes);
        assert!(!keys.is_empty(), "{id}: no offence.entry capture");
        for key in keys {
            let wanted = checkpoint(&bytes, &key).unwrap_or_else(|err| panic!("{key}: {err}"));
            assert!(wanted.skill.is_some(), "{key}: no skill");
            let injected = ctx_from_checkpoint(&wanted, Precision::new(2).unwrap()).unwrap();
            let got = injected.checkpoint().unwrap();
            assert_eq!(got, wanted, "{key}");
            for actor in &got.actors {
                let name = actor.actor.name();
                let projected: Vec<String> = actor.layers.iter().map(projected_mods).collect();
                let captured = captured_mods(&doc, &key, name);
                let captured: Vec<String> = captured.iter().map(canon::encode).collect();
                assert_eq!(projected, captured, "{key}: {name} mods");
            }
            checked += 1;
        }
    }
    assert!(checked >= FIXTURES.len(), "{checked}");
}

#[test]
fn a_minion_entry_injects_the_minion_with_its_skill_on_its_own_mod_db() {
    let bytes = trace("pass-minion-enemy-witch-l50");
    let key = entry_keys(&bytes)
        .into_iter()
        .find(|key| key.actor.as_str() == "minion")
        .expect("a minion offence.entry");
    let state = checkpoint(&bytes, &key).unwrap();
    let actors: Vec<ActorRef> = state.actors.iter().map(|actor| actor.actor).collect();
    assert_eq!(
        actors,
        [ActorRef::Player, ActorRef::Enemy, ActorRef::Minion]
    );
    assert_eq!(state.skill.as_ref().unwrap().actor, ActorRef::Minion);
}

#[test]
fn checkpoint_refuses_a_missing_key_and_a_trace_v1() {
    let bytes = trace(FIXTURES[0]);
    let mut key = entry_keys(&bytes).remove(0);
    key.occurrence = key.occurrence.saturating_add(9);
    assert!(matches!(
        checkpoint(&bytes, &key),
        Err(Error::Invalid {
            field: "capture",
            ..
        })
    ));
    let v1 = trace("empty-warrior-l1");
    let key = parse_trace_captures(&v1).unwrap().remove(0).key;
    assert!(matches!(
        checkpoint(&v1, &key),
        Err(Error::Invalid {
            field: "trace.v2 schema",
            ..
        })
    ));
}

fn points(entry: &str, exit: &str, pass: &str) -> InjectedPoints {
    InjectedPoints {
        entry: entry.parse().unwrap(),
        exit: exit.parse().unwrap(),
        pass: pass.parse().unwrap(),
    }
}

#[test]
fn offence_entry_and_exit_pair_on_every_skill_of_the_round_trip_fixtures() {
    let offence = points("offence.entry", "offence.exit", "main");
    for id in FIXTURES {
        let pairs = instance_pairs(&trace(id), &offence, &"player".parse().unwrap()).unwrap();
        assert!(!pairs.is_empty(), "{id}");
        for (entry, exit) in pairs {
            assert_eq!(
                (entry.point.as_str(), exit.point.as_str()),
                ("offence.entry", "offence.exit")
            );
            assert_eq!(
                (entry.skill, entry.hand, entry.occurrence),
                (exit.skill, exit.hand, exit.occurrence)
            );
        }
    }
}

#[test]
fn a_slice_whose_entry_or_exit_point_lacks_an_instance_is_rejected() {
    let bytes = trace(FIXTURES[0]);
    let player = "player".parse().unwrap();
    let cases = [
        (
            points("offence.entry", "buildDefenceEstimations.exit", "fulldps"),
            "injected exit",
        ),
        (
            points("buildDefenceEstimations.entry", "offence.exit", "fulldps"),
            "injected entry",
        ),
        (
            points("offence.entry", "offence.exit", "nopass"),
            "injected entry",
        ),
    ];
    for (points, field) in cases {
        let err = instance_pairs(&bytes, &points, &player).unwrap_err();
        assert!(
            matches!(err, Error::Invalid { field: f, .. } if f == field),
            "{points:?}: {err}"
        );
    }
}
