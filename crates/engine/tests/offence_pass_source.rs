//! `offence.pass_list`'s hand sources against PoB's: each L4 offence call's `offence.entry` state,
//! the stage, then each hand's source key by key against the `pass.source` local captured at
//! that hand's first per-pass point, `offence.hit_chance_speed`. Traces without that capture are
//! counted and skipped.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde_json::Value;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::ModValue;
use tc_crosscheck::attribution::{InstanceKey, parse_trace_captures};
use tc_crosscheck::data::load_dir;
use tc_crosscheck::injected::checkpoint_with;
use tc_crosscheck::pin_divergences::PinDivergences;
use tc_data::GameData;
use tc_engine::offence::pass_list::ConfigurePasses;
use tc_engine::testkit::ctx_from_checkpoint;
use tc_engine::{ActorRef, Hand, InvocationId, PassKind, Stage, WeaponSource};
use tc_moddb::Precision;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

static DATA: LazyLock<GameData> = LazyLock::new(|| {
    let data = repo().join("data");
    let dir = fs::read_dir(&data)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("pob-")
        })
        .unwrap();
    load_dir(&dir).unwrap()
});

/// The class id of the fixture's build, PoB's `env.classId`.
fn class_of(fixture: &Path) -> u32 {
    let build = fs::read_to_string(fixture.join("build.xml")).unwrap();
    let name = build.split("className=\"").nth(1).unwrap();
    let name = &name[..name.find('"').unwrap()];
    DATA.classes()
        .iter()
        .find(|class| &*class.name == name)
        .unwrap()
        .id
}

fn actor_of(name: &str) -> ActorRef {
    match name {
        "player" => ActorRef::Player,
        "minion" => ActorRef::Minion,
        "enemy" => ActorRef::Enemy,
        other => panic!("actor {other}"),
    }
}

fn hand_of(name: &str) -> Hand {
    Hand::ALL
        .into_iter()
        .find(|hand| hand.pob_name() == name)
        .unwrap_or_else(|| panic!("hand {name}"))
}

/// One offence call: its entry key and, per hand, the trace's capture at the hand's first
/// `offence.hit_chance_speed` point.
struct Call<'t> {
    entry: InstanceKey,
    hands: Vec<(Hand, &'t Value)>,
}

fn calls<'t>(bytes: &[u8], trace: &'t Value) -> Vec<Call<'t>> {
    let raw = trace["captures"].as_array().unwrap();
    let keys = parse_trace_captures(bytes).unwrap();
    assert_eq!(keys.len(), raw.len(), "one key per capture");
    let mut calls: Vec<Call<'t>> = Vec::new();
    for (instance, capture) in keys.into_iter().zip(raw) {
        let key = instance.key;
        if key.point.as_str() == "offence.entry" {
            calls.push(Call {
                entry: key,
                hands: Vec::new(),
            });
        } else if let Some(call) = calls.last_mut()
            && key.point.as_str() == "offence.hit_chance_speed"
            && key.actor == call.entry.actor
            && key.skill == call.entry.skill
            && key.pass == call.entry.pass
            && let Some(hand) = key.hand.as_ref().map(|hand| hand_of(hand.as_str()))
            && call.hands.iter().all(|(held, _)| *held != hand)
        {
            call.hands.push((hand, capture));
        }
    }
    calls
}

/// The `pass.source` local of a per-pass capture, inline or through the objects pool.
fn captured_source<'t>(trace: &'t Value, capture: &'t Value) -> Option<&'t Value> {
    let state = capture.get("state")?;
    let reference = state["refs"]
        .get("/locals/pass/source")
        .and_then(Value::as_str);
    match reference {
        Some(reference) => {
            let id = reference
                .strip_prefix("object:")
                .unwrap_or_else(|| panic!("pass.source refers to {reference}"));
            Some(&trace["objects"][id]["data"])
        }
        None => state["data"].get("locals")?.get("pass")?.get("source"),
    }
}

/// Every key of `ours` that PoB's source should hold.
fn keys(ours: &WeaponSource) -> BTreeSet<String> {
    let typed = [
        ("type", ours.weapon_type.is_some()),
        ("AttackRate", ours.attack_rate.is_some()),
        ("AttackSpeedInc", ours.attack_speed_inc.is_some()),
        ("CritChance", ours.crit_chance.is_some()),
        ("ReloadTime", ours.reload_time.is_some()),
        ("range", ours.range.is_some()),
    ];
    let damage = tc_core::calc::damage::DamageType::ALL
        .into_iter()
        .flat_map(|kind| {
            let range = ours.damage[kind];
            [
                (format!("{}Min", kind.name()), range.min.is_some()),
                (format!("{}Max", kind.name()), range.max.is_some()),
            ]
        });
    typed
        .into_iter()
        .map(|(key, held)| (key.to_owned(), held))
        .chain(damage)
        .filter(|(_, held)| *held)
        .map(|(key, _)| key)
        .chain(ours.extra.keys().map(|key| key.to_string()))
        .collect()
}

/// The differences between our source and PoB's, key by key.
fn differences(ours: &WeaponSource, pob: &Value) -> Vec<String> {
    let pob = canon::decode(&serde_json::to_vec(pob).unwrap()).unwrap();
    let entries = match pob {
        CanonValue::Object(entries) => entries,
        CanonValue::Empty => Default::default(),
        other => return vec![format!("PoB's source is {other:?}")],
    };
    let mut found = Vec::new();
    let mut theirs = BTreeSet::new();
    for (key, value) in &entries {
        let CanonKey::Str(key) = key else {
            found.push(format!("key {key:?}"));
            continue;
        };
        theirs.insert(key.clone());
        let pob = ModValue::try_from(value).ok();
        let ours = ours.get(key).map(std::borrow::Cow::into_owned);
        if ours != pob {
            found.push(format!("{key}: ours {ours:?}, PoB {pob:?}"));
        }
    }
    for key in keys(ours).difference(&theirs) {
        found.push(format!("{key}: ours {:?}, PoB none", ours.get(key)));
    }
    found
}

enum Outcome {
    NotCaptured,
    Undecodable(String),
    Compared(Vec<String>),
}

fn run_call(bytes: &[u8], trace: &Value, call: &Call<'_>, stage: &ConfigurePasses<'_>) -> Outcome {
    let sources: Vec<(Hand, &Value)> = call
        .hands
        .iter()
        .filter_map(|(hand, capture)| Some((*hand, captured_source(trace, capture)?)))
        .collect();
    if sources.is_empty() {
        return Outcome::NotCaptured;
    }
    let checkpoint = match checkpoint_with(bytes, &call.entry, &DATA) {
        Ok(checkpoint) => checkpoint,
        Err(err) => return Outcome::Undecodable(err.to_string()),
    };
    let actor = actor_of(call.entry.actor.as_str());
    let mut injected =
        ctx_from_checkpoint(&checkpoint.canonical(), Precision::new(2).unwrap()).unwrap();
    let invocation = InvocationId {
        stage: stage.id(),
        actor,
        skill: injected.skill().cloned(),
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let mut ctx = injected.ctx(stage, &invocation);
    if let Err(err) = stage.run(&mut ctx, &invocation) {
        return Outcome::Compared(vec![format!("stage: {err}")]);
    }
    let call_state = injected.state().offence_call(actor).unwrap().unwrap();
    let mut found = Vec::new();
    for (hand, pob) in sources {
        let [main, off] = call_state.sources();
        let ours = match hand {
            Hand::MainHand => main,
            Hand::OffHand => off,
        };
        match ours {
            Some(ours) => found.extend(
                differences(ours, pob)
                    .into_iter()
                    .map(|f| format!("{hand:?} {f}")),
            ),
            None => found.push(format!("{hand:?}: no source, PoB has one")),
        }
    }
    Outcome::Compared(found)
}

#[test]
fn every_captured_hand_source_matches_pobs() {
    let root = repo().join("tests/crosscheck/golden/L4");
    let mut fixtures: Vec<PathBuf> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    fixtures.sort();
    let (mut passed, mut compared, mut not_captured) = (0, 0, 0);
    let mut compared_fixtures = BTreeSet::new();
    let mut undecodable = BTreeSet::new();
    let mut report = Vec::new();
    for fixture in fixtures {
        let bytes = fs::read(fixture.join("trace.json")).unwrap();
        if !bytes.windows(10).any(|window| window == b"\"trace.v2\"") {
            continue;
        }
        let trace: Value = serde_json::from_slice(&bytes).unwrap();
        let id = fixture.file_name().unwrap().to_str().unwrap().to_owned();
        let stage = ConfigurePasses::new(&DATA, class_of(&fixture));
        for call in calls(&bytes, &trace) {
            if call.hands.is_empty() {
                continue;
            }
            match run_call(&bytes, &trace, &call, &stage) {
                Outcome::NotCaptured => not_captured += 1,
                Outcome::Undecodable(err) if err.contains("sourceSlot") => {
                    undecodable.insert(id.clone());
                }
                Outcome::Undecodable(err) => report.push(format!("{id}: {err}")),
                Outcome::Compared(found) => {
                    compared += 1;
                    compared_fixtures.insert(id.clone());
                    if found.is_empty() {
                        passed += 1;
                    } else {
                        report.push(format!("{id} {:?}: {found:?}", call.entry));
                    }
                }
            }
        }
    }
    eprintln!(
        "offence pass sources: {passed}/{compared} attack calls match in {} fixtures; \
         {not_captured} attack calls have no captured pass.source; {} fixtures blocked by sourceSlot",
        compared_fixtures.len(),
        undecodable.len()
    );
    if compared == 0 {
        eprintln!(
            "WARNING: offence pass sources compared ZERO fixtures: no L4 trace captures \
             locals.pass.source at offence.hit_chance_speed yet (M3-24); this test checks nothing \
             until those captures land"
        );
    }
    let known = PinDivergences::committed().unwrap();
    if let Err(drift) = known.check("offence.pass_source").unwrap().verify(&report) {
        panic!("{drift}");
    }
}

fn mace() -> WeaponSource {
    let mut weapon = WeaponSource::default();
    weapon.weapon_type = Some("One Hand Mace".into());
    weapon.attack_rate = Some(1.45);
    weapon.crit_chance = Some(ModValue::Str("100".into()));
    weapon.damage[tc_core::calc::damage::DamageType::Physical].min = Some(6.0);
    weapon
        .extra
        .insert("name".into(), ModValue::Str("Club".into()));
    weapon
}

#[test]
fn a_source_matches_pobs_key_by_key_and_lua_type() {
    let pob = serde_json::json!({
        "type": "One Hand Mace", "AttackRate": 1.45, "CritChance": "100", "PhysicalMin": 6,
        "name": "Club"
    });
    assert_eq!(differences(&mace(), &pob), Vec::<String>::new());
    let pob = serde_json::json!({
        "type": "One Hand Mace", "AttackRate": 1.5, "CritChance": 100, "name": "Club",
        "FireMin": 1
    });
    let found = differences(&mace(), &pob);
    assert_eq!(found.len(), 4, "{found:?}");
    for key in ["AttackRate", "CritChance", "FireMin", "PhysicalMin"] {
        assert!(found.iter().any(|f| f.starts_with(key)), "{key}: {found:?}");
    }
}

#[test]
fn the_captured_source_is_read_inline_or_through_the_objects_pool() {
    let source = serde_json::json!({"AttackRate": 1.2});
    let inline = serde_json::json!({
        "state": {"refs": {}, "data": {"locals": {"pass": {"source": source}}}}
    });
    let empty = serde_json::json!({});
    assert_eq!(captured_source(&empty, &inline), Some(&source));
    let pooled = serde_json::json!({
        "state": {"refs": {"/locals/pass/source": "object:ab"}, "data": {"locals": {"pass": {}}}}
    });
    let trace = serde_json::json!({"objects": {"ab": {"class": "table", "data": source}}});
    assert_eq!(captured_source(&trace, &pooled), Some(&source));
    let output_only = serde_json::json!({"output": {}});
    assert_eq!(captured_source(&empty, &output_only), None);
}
