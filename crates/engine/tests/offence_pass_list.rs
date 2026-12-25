//! `offence.pass_list` injected at every L4 fixture's offence calls: each call's `offence.entry`
//! state, the stage, then the hand tables and `PreciseTechnique` against the next point, and the
//! passes and sources against the passes PoB's loop A ran.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use tc_core::RequestBudget;
use tc_core::canon::{self, CanonValue, TypedPath};
use tc_crosscheck::attribution::{Instance, InstanceKey, parse_trace_captures};
use tc_crosscheck::compare::{Applicable, ClosedPrefixes, Scope, Verdict, compare};
use tc_crosscheck::data::load_dir;
use tc_crosscheck::injected::checkpoint_with;
use tc_crosscheck::tolerance::{Level, Tolerance};
use tc_data::GameData;
use tc_engine::offence::OffencePass;
use tc_engine::offence::pass_list::ConfigurePasses;
use tc_engine::testkit::{Injected, ctx_from_checkpoint};
use tc_engine::{ActorRef, Hand, InvocationId, PassKind, Stage};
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

const OWNED: [&str; 3] = ["/MainHand", "/OffHand", "/PreciseTechnique"];

/// One offence call of a trace: its entry key and the offence points it passes, in order.
struct Call {
    entry: InstanceKey,
    captures: Vec<Instance>,
}

fn calls(bytes: &[u8]) -> Vec<Call> {
    let mut calls: Vec<Call> = Vec::new();
    for instance in parse_trace_captures(bytes).unwrap() {
        let key = &instance.key;
        if key.point.as_str() == "offence.entry" {
            calls.push(Call {
                entry: key.clone(),
                captures: Vec::new(),
            });
        } else if let Some(call) = calls.last_mut()
            && key.point.as_str().starts_with("offence.")
            && key.actor == call.entry.actor
            && key.skill == call.entry.skill
            && key.pass == call.entry.pass
        {
            call.captures.push(instance);
        }
    }
    calls
}

impl Call {
    /// The point after `offence.pass_list`, where loop A or combine A opens.
    fn exit(&self) -> Option<&Instance> {
        self.captures
            .iter()
            .skip_while(|c| c.key.point.as_str() != "offence.pass_list")
            .nth(1)
    }

    /// The passes PoB's loop A ran, from the hands of its per-pass points.
    fn loop_a_passes(&self) -> Vec<OffencePass> {
        self.captures
            .iter()
            .filter(|c| c.key.point.as_str() == "offence.hit_chance_speed")
            .map(|c| match c.key.hand.as_ref().map(|hand| hand.as_str()) {
                None => OffencePass::Skill,
                Some("MainHand") => OffencePass::Hand(Hand::MainHand),
                Some("OffHand") => OffencePass::Hand(Hand::OffHand),
                Some(other) => panic!("hand {other}"),
            })
            .collect()
    }

    fn label(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.entry.actor,
            self.entry.skill.as_ref().map_or("-", |s| s.as_str()),
            self.entry.pass,
            self.entry.occurrence
        )
    }
}

fn actor_of(name: &str) -> ActorRef {
    match name {
        "player" => ActorRef::Player,
        "minion" => ActorRef::Minion,
        "enemy" => ActorRef::Enemy,
        other => panic!("actor {other}"),
    }
}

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

fn failures(injected: &Injected, actor: ActorRef, expected: &Instance) -> Vec<String> {
    let mut budget = RequestBudget::default();
    let ours = injected
        .state()
        .stats(actor)
        .unwrap()
        .project(&mut budget)
        .unwrap();
    let actual = canon::flatten(&ours).unwrap();
    let expected: BTreeMap<TypedPath, &CanonValue> = expected
        .output
        .as_ref()
        .unwrap()
        .iter()
        .map(|(path, value)| (path.clone(), value))
        .collect();
    let (exact, absent): (Vec<&str>, Vec<&str>) = OWNED
        .iter()
        .partition(|path| expected.keys().any(|key| key.to_string() == **path));
    let applicable = Applicable::new(&[], &exact, &absent).unwrap();
    let tolerance =
        Tolerance::from_toml("schema = \"tolerance.v1\"\n[default]\nulps = 0\n").unwrap();
    let closed = ClosedPrefixes::new(&[]).unwrap();
    let scope = Scope {
        level: Level::L4,
        applicable: &applicable,
        closed: &closed,
    };
    let comparison = compare(&tolerance, &scope, &expected, &actual).unwrap();
    comparison
        .gate
        .iter()
        .filter(|(_, verdict)| **verdict != Verdict::Pass)
        .map(|(path, verdict)| {
            let (ours, pob) = (actual.get(path), expected.get(path));
            format!("{path}: {verdict:?}, ours {ours:?}, PoB {pob:?}")
        })
        .collect()
}

enum Outcome {
    Skipped,
    Undecodable(String),
    Ran(Vec<String>),
}

fn run_call(bytes: &[u8], call: &Call, stage: &ConfigurePasses<'_>) -> Outcome {
    let Some(exit) = call.exit() else {
        return Outcome::Skipped;
    };
    let checkpoint = match checkpoint_with(bytes, &call.entry, &DATA) {
        Ok(checkpoint) => checkpoint,
        Err(err) => return Outcome::Undecodable(err.to_string()),
    };
    let actor = actor_of(call.entry.actor.as_str());
    let mut injected =
        ctx_from_checkpoint(&checkpoint.canonical(), Precision::new(2).unwrap()).unwrap();
    let skill = injected.skill().cloned().unwrap();
    let invocation = InvocationId {
        stage: stage.id(),
        actor,
        skill: Some(skill.clone()),
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let mut ctx = injected.ctx(stage, &invocation);
    if let Err(err) = stage.run(&mut ctx, &invocation) {
        return Outcome::Ran(vec![format!("stage: {err}")]);
    }
    let mut found = failures(&injected, actor, exit);
    let state = injected.state();
    let call_state = state.offence_call(actor).unwrap().unwrap();
    if call_state.skill() != Some(&skill) {
        found.push(format!("pass list skill {:?}", call_state.skill()));
    }
    let ours: Vec<OffencePass> = call_state.passes().passes().collect();
    let pob = call.loop_a_passes();
    if ours != pob {
        found.push(format!("passes {ours:?}, PoB's loop A {pob:?}"));
    }
    for (hand, source) in Hand::ALL.into_iter().zip(call_state.sources()) {
        if source.is_some() != pob.contains(&OffencePass::Hand(hand)) {
            found.push(format!("{hand:?} source {}", source.is_some()));
        }
    }
    Outcome::Ran(found)
}

const BLOCKED_BY_SOURCE_SLOT: [&str; 14] = [
    "port-attacks-crit-damage-ranger-l50",
    "port-attacks-crit-damage-static-ranger-l50",
    "port-attacks-drillneck-pierce-ranger-l50",
    "port-attacks-garukhan-bifurcated-monk-l50",
    "port-attacks-garukhan-normal-monk-l50",
    "port-attacks-heavy-bow-crit-damage-ranger-l50",
    "port-attacks-inevitable-crit-bifurcated-ranger-l50",
    "port-attacks-inevitable-crit-ranger-l50",
    "port-attacks-inevitable-crit-zero-chance-ranger-l50",
    "port-attacks-life-added-chaos-warrior-l50",
    "port-attacks-local-crit-spell-local-monk-l50",
    "port-attacks-spell-damage-to-attacks-witch-l50",
    "port-offence-conversion-fractional-sorceress-l50",
    "port-offence-conversion-rounding-sorceress-l50",
];

#[test]
fn every_l4_offence_call_matches_pob_after_the_pass_list() {
    let root = repo().join("tests/crosscheck/golden/L4");
    let mut fixtures: Vec<PathBuf> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    fixtures.sort();
    let (mut passed, mut total) = (0, 0);
    let mut report = Vec::new();
    let mut blocked = Vec::new();
    for fixture in fixtures {
        let bytes = fs::read(fixture.join("trace.json")).unwrap();
        if !bytes.windows(10).any(|window| window == b"\"trace.v2\"") {
            continue;
        }
        let id = fixture.file_name().unwrap().to_str().unwrap().to_owned();
        let stage = ConfigurePasses::new(&DATA, class_of(&fixture));
        for call in calls(&bytes) {
            match run_call(&bytes, &call, &stage) {
                Outcome::Skipped => {}
                Outcome::Undecodable(err) if err.contains("sourceSlot") => {
                    if !blocked.contains(&id) {
                        blocked.push(id.clone());
                    }
                }
                Outcome::Undecodable(err) => report.push(format!("{id} {}: {err}", call.label())),
                Outcome::Ran(found) => {
                    total += 1;
                    if found.is_empty() {
                        passed += 1;
                    } else {
                        report.push(format!("{id} {}: {found:?}", call.label()));
                    }
                }
            }
        }
    }
    eprintln!(
        "offence pass list: {passed}/{total} calls match; {} fixtures blocked by sourceSlot",
        blocked.len()
    );
    assert!(report.is_empty(), "{}", report.join("\n"));
    assert!(total > 0, "no offence call ran");
    assert_eq!(
        blocked, BLOCKED_BY_SOURCE_SLOT,
        "the fixtures blocked by sourceSlot changed"
    );
}
