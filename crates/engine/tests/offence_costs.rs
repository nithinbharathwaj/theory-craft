//! PLAN M3-10: `offence.costs` from PoB's state, on every trace.v2 fixture whose trace has the
//! stage's entry and exit points (`offence.costs`, `offence.pass_list`), against the exit's
//! outputs.
//!
//! Line points capture output only, so the injected state is the skill's `offence.entry`
//! checkpoint with the actor's output numbers of its `offence.costs` capture.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use tc_core::RequestBudget;
use tc_core::canon::{self, CanonValue, TypedPath};
use tc_core::model::OutputName;
use tc_crosscheck::attribution::{Instance, InstanceKey, parse_trace_captures};
use tc_crosscheck::compare::{Applicable, ClosedPrefixes, Scope, Verdict, compare};
use tc_crosscheck::injected::checkpoint_with;
use tc_crosscheck::tolerance::{Level, Tolerance};
use tc_engine::offence::costs::Costs;
use tc_engine::testkit::ctx_from_checkpoint;
use tc_engine::{ActorRef, InvocationId, OutFamily, OutStat, PassKind, Stage};
use tc_moddb::Precision;

use common::DATA;

const ENTRY: &str = "offence.costs";
const EXIT: &str = "offence.pass_list";

/// Fixtures whose costs exercise cost efficiency, increases, life costs and life paying for
/// mana, each of which must pass.
const COSTED: [&str; 8] = [
    "port-skills-contagion-cost-efficiency-witch-l50",
    "port-skills-cost-efficiency-increased-cost-sorceress-l50",
    "port-skills-cost-efficiency-stacked-sorceress-l50",
    "port-skills-full-life-cost-added-sorceress-l50",
    "port-skills-full-life-cost-reduced-sorceress-l50",
    "port-skills-partial-life-cost-added-sorceress-l50",
    "port-skills-partial-life-cost-reduced-sorceress-l50",
    "port-skills-life-instead-of-mana-added-sorceress-l50",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck")
}

/// Each trace.v2 fixture with an `offence.costs` capture, by id, with its trace.
fn fixtures() -> Vec<(String, Vec<u8>)> {
    let needle = format!("\"{ENTRY}\"");
    let mut fixtures: Vec<(String, Vec<u8>)> = fs::read_dir(root().join("golden/L4"))
        .unwrap()
        .filter_map(|entry| {
            let dir = entry.unwrap().path();
            let bytes = fs::read(dir.join("trace.json")).ok()?;
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]).into_owned();
            let has_entry = bytes
                .windows(needle.len())
                .any(|window| window == needle.as_bytes());
            let id = dir.file_name()?.to_str()?.to_owned();
            (head.contains("\"trace.v2\"") && has_entry).then_some((id, bytes))
        })
        .collect();
    fixtures.sort();
    fixtures
}

fn at_point(key: &InstanceKey, point: &str) -> InstanceKey {
    InstanceKey {
        point: point.parse().unwrap(),
        ..key.clone()
    }
}

/// The output of the capture `key` among `captures`.
fn output<'c>(captures: &'c [Instance], key: &InstanceKey) -> &'c BTreeMap<TypedPath, CanonValue> {
    let capture = captures.iter().find(|capture| capture.key == *key);
    let capture = capture.unwrap_or_else(|| panic!("no capture {key}"));
    capture.output.as_ref().unwrap()
}

/// The actor's own numbers in an output: its top-level number paths.
fn numbers(output: &BTreeMap<TypedPath, CanonValue>) -> Vec<(OutputName, f64)> {
    output
        .iter()
        .filter_map(|(path, value)| {
            let name = path.as_str().strip_prefix('/')?;
            match value {
                CanonValue::Number(n) if !name.contains('/') => {
                    Some((OutputName::from_pob(name), *n))
                }
                _ => None,
            }
        })
        .collect()
}

fn actor(key: &InstanceKey) -> ActorRef {
    match key.actor.as_str() {
        "player" => ActorRef::Player,
        "minion" => ActorRef::Minion,
        other => panic!("offence actor {other}"),
    }
}

/// How one instance ran.
enum Outcome {
    /// Every `OffenceCosts` key equals the exit's, or is absent with it.
    Pass,
    /// Anything else.
    Fail(String),
}

/// Runs the stage on the `offence.costs` instance `key` and compares its family with the exit's
/// output.
fn run(bytes: &[u8], captures: &[Instance], key: &InstanceKey) -> Outcome {
    let entry = at_point(key, "offence.entry");
    let mut checkpoint = match checkpoint_with(bytes, &entry, &DATA) {
        Ok(checkpoint) => checkpoint,
        Err(err) => return Outcome::Fail(format!("{err}")),
    };
    let actor = actor(key);
    let state = checkpoint
        .actors
        .iter_mut()
        .find(|entry| entry.actor == actor);
    state.unwrap().stats = numbers(output(captures, key));
    let mut injected = ctx_from_checkpoint(&checkpoint, Precision::new(2).unwrap()).unwrap();
    let stage = Costs::new(&DATA);
    let invocation = InvocationId {
        stage: stage.id(),
        actor,
        skill: injected.skill().cloned(),
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let mut ctx = injected.ctx(&stage, &invocation);
    if let Err(err) = stage.run(&mut ctx, &invocation) {
        return Outcome::Fail(format!("{err}"));
    }
    let stats = injected.state().stats(actor).unwrap();
    let ours = stats.project(&mut RequestBudget::default()).unwrap();
    let failures = compare_family(output(captures, &at_point(key, EXIT)), &ours);
    if failures.is_empty() {
        Outcome::Pass
    } else {
        Outcome::Fail(failures.join(", "))
    }
}

/// Every `OffenceCosts` path that fails the project's comparison rule: present and equal where
/// PoB writes it, absent where it does not.
fn compare_family(theirs: &BTreeMap<TypedPath, CanonValue>, ours: &CanonValue) -> Vec<String> {
    let expected: BTreeMap<TypedPath, &CanonValue> = theirs
        .iter()
        .map(|(path, value)| (path.clone(), value))
        .collect();
    let actual = canon::flatten(ours).unwrap();
    let paths: Vec<String> = OutStat::ALL
        .iter()
        .filter(|stat| stat.family() == OutFamily::OffenceCosts)
        .map(|stat| format!("/{}", stat.pob_name()))
        .collect();
    let written = |path: &&str| expected.keys().any(|at| at.as_str() == *path);
    let (keys, absent): (Vec<&str>, Vec<&str>) =
        paths.iter().map(String::as_str).partition(written);
    let applicable = Applicable::new(&keys, &[], &absent).unwrap();
    let rule = fs::read_to_string(root().join("tolerance.toml")).unwrap();
    let tolerance = Tolerance::from_toml(&rule).unwrap();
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
        .map(|(path, verdict)| format!("{path:?}: {verdict:?}"))
        .collect()
}

fn at_pin(test: &str, body: fn()) {
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    if let Err(drift) = known.run(&format!("{}::{test}", file!()), body) {
        panic!("{drift}");
    }
}

#[test]
fn injected_costs_match_the_pass_list_entry_on_every_trace_v2_fixture() {
    at_pin(
        "injected_costs_match_the_pass_list_entry_on_every_trace_v2_fixture",
        injected_costs_match_the_pass_list_entry_on_every_trace_v2_fixture_at_pin,
    );
}

fn injected_costs_match_the_pass_list_entry_on_every_trace_v2_fixture_at_pin() {
    let mut passed = BTreeMap::new();
    let mut failures = Vec::new();
    for (id, bytes) in fixtures() {
        let captures = parse_trace_captures(&bytes).unwrap();
        let keys = captures.iter().map(|capture| &capture.key);
        for key in keys.filter(|key| key.point.as_str() == ENTRY) {
            match run(&bytes, &captures, key) {
                Outcome::Pass => *passed.entry(id.clone()).or_insert(0) += 1,
                Outcome::Fail(why) => failures.push(format!("{key} ({id}): {why}")),
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    assert_eq!(passed.values().sum::<usize>(), 70, "{passed:#?}");
    for costed in COSTED {
        assert!(passed.contains_key(costed), "{costed}: {passed:#?}");
    }
}
