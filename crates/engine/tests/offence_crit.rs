//! The crit stage on PoB's state: every `offence.crit` capture of the L4 traces that record the
//! skill's state, run from the state and compared with PoB's outputs at `offence.damage_effects`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use tc_core::calc::crit::RepeatMode;
use tc_core::canon::CanonValue;
use tc_core::model::OutputName;
use tc_crosscheck::attribution::{Instance, InstanceKey, parse_trace_captures};
use tc_crosscheck::compare::ulp_distance;
use tc_crosscheck::injected::checkpoint_with;
use tc_engine::offence::crit::Crit;
use tc_engine::offence::{BuffMode, PassList};
use tc_engine::testkit::ctx_from_checkpoint;
use tc_engine::{
    ActorRef, Hand, HandStat, InvocationId, OffenceAt, OutStat, PassKind, Stage, State,
};
use tc_moddb::Precision;

use common::DATA;

/// The outputs the stage writes.
const OUTPUTS: [HandStat; 9] = [
    HandStat::PreEffectiveCritChance,
    HandStat::PreBifurcateCritChance,
    HandStat::CritChance,
    HandStat::CritBifurcates,
    HandStat::PreEffectiveCritMultiplier,
    HandStat::CritMultiplier,
    HandStat::CritEffect,
    HandStat::BonusCritDotMultiplier,
    HandStat::ScaledDamageEffect,
];

/// The project's comparison rule (`tests/crosscheck/tolerance.toml`).
const ULPS: u128 = 4;

/// One `offence.crit` capture: the offence call's entry state, the capture and PoB's outputs at
/// the next point.
struct Case<'t> {
    entry: InstanceKey,
    crit: &'t Instance,
    exit: &'t Instance,
}

fn traces() -> Vec<(String, Vec<u8>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4");
    let mut traces: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter_map(|dir| {
            let bytes = fs::read(dir.join("trace.json")).ok()?;
            let name = dir.file_name()?.to_str()?.to_owned();
            Some((name, bytes))
        })
        .collect();
    traces.sort();
    traces
}

fn same_call(a: &InstanceKey, b: &InstanceKey) -> bool {
    (&a.actor, &a.skill, &a.hand, &a.pass, a.occurrence)
        == (&b.actor, &b.skill, &b.hand, &b.pass, b.occurrence)
}

/// Every crit capture in an offence call whose entry holds state.
fn cases<'t>(instances: &'t [Instance], stateful: &[InstanceKey]) -> Vec<Case<'t>> {
    let mut entry = None;
    let mut cases = Vec::new();
    for (at, instance) in instances.iter().enumerate() {
        match instance.key.point.as_str() {
            "offence.entry" => entry = stateful.contains(&instance.key).then_some(&instance.key),
            "offence.crit" => {
                let Some(entry) = entry else { continue };
                let exit = &instances[at + 1];
                assert_eq!(exit.key.point.as_str(), "offence.damage_effects");
                assert!(same_call(&instance.key, &exit.key), "{}", exit.key);
                cases.push(Case {
                    entry: entry.clone(),
                    crit: instance,
                    exit,
                });
            }
            _ => {}
        }
    }
    cases
}

/// The `offence.entry` keys whose capture holds state.
fn stateful(bytes: &[u8]) -> Vec<InstanceKey> {
    let doc: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    if doc["schema"] != "trace.v2" {
        return Vec::new();
    }
    let keys: Vec<InstanceKey> = parse_trace_captures(bytes)
        .unwrap()
        .into_iter()
        .map(|instance| instance.key)
        .collect();
    let captures = doc["captures"].as_array().unwrap();
    keys.into_iter()
        .zip(captures)
        .filter(|(key, capture)| {
            key.point.as_str() == "offence.entry" && capture.get("state").is_some()
        })
        .map(|(key, _)| key)
        .collect()
}

fn actor(name: &str) -> ActorRef {
    match name {
        "player" => ActorRef::Player,
        "minion" => ActorRef::Minion,
        other => panic!("offence actor {other}"),
    }
}

fn pass_kind(name: &str) -> PassKind {
    match name {
        "main" => PassKind::Main,
        "fulldps" => PassKind::FullDps,
        "skill" => PassKind::Skill,
        other => panic!("pass {other}"),
    }
}

fn hand(name: &str) -> Hand {
    Hand::ALL
        .into_iter()
        .find(|hand| hand.pob_name() == name)
        .unwrap()
}

/// The numbers of `output` under `prefix` (`/` for the actor's own), by name.
fn numbers(output: &BTreeMap<impl AsRef<str>, CanonValue>, prefix: &str) -> BTreeMap<String, f64> {
    output
        .iter()
        .filter_map(|(path, value)| {
            let name = path.as_ref().strip_prefix(prefix)?;
            match value {
                CanonValue::Number(n) if !name.contains('/') => Some((name.to_owned(), *n)),
                _ => None,
            }
        })
        .collect()
}

fn output_of(instance: &Instance) -> BTreeMap<String, CanonValue> {
    instance
        .output
        .iter()
        .flatten()
        .map(|(path, value)| (path.as_str().to_owned(), value.clone()))
        .collect()
}

/// Runs the stage from `case`'s state; the outputs that differ from PoB's.
fn run(bytes: &[u8], case: &Case<'_>, stage: &Crit) -> Vec<String> {
    let key = &case.crit.key;
    let actor = actor(key.actor.as_str());
    let hand = key.hand.as_ref().map(|name| hand(name.as_str()));
    let crit_output = output_of(case.crit);
    let mut checkpoint = match checkpoint_with(bytes, &case.entry, &DATA) {
        Ok(checkpoint) => checkpoint,
        Err(err) => return vec![format!("entry state: {err}")],
    };
    let entry = checkpoint
        .actors
        .iter_mut()
        .find(|entry| entry.actor == actor)
        .unwrap();
    entry.stats = numbers(&crit_output, "/")
        .into_iter()
        .map(|(name, value)| (OutputName::from_pob(&name), value))
        .collect();
    let mut injected = ctx_from_checkpoint(&checkpoint, Precision::new(2).unwrap()).unwrap();
    let skill = injected.skill().unwrap().clone();
    let invocation = InvocationId {
        stage: stage.id(),
        actor,
        skill: Some(skill.clone()),
        hand,
        pass: pass_kind(key.pass.as_str()),
        occurrence: key.occurrence,
    };
    let at = OffenceAt::of(&invocation).unwrap();
    let mut ctx = injected.ctx(stage, &invocation);
    let flags = ctx.skill_calc(&skill).unwrap().flags.clone();
    let passes = PassList::from(&flags);
    if let PassList::Attack(_) = passes {
        let sources = Hand::ALL.map(|hand| ctx.weapon(actor, hand).unwrap().cloned());
        ctx.set_passes(actor, &skill, passes, sources).unwrap();
    }
    if let Some(hand) = hand {
        for (name, value) in numbers(&crit_output, &format!("/{}/", hand.pob_name())) {
            if let Some(stat) = HandStat::from_pob(&name) {
                ctx.set_pass_stat(&at, stat, value).unwrap();
            }
        }
    }
    if let Err(err) = stage.run(&mut ctx, &invocation) {
        return vec![format!("run: {err}")];
    }
    let prefix = hand.map_or("/".to_owned(), |hand| format!("/{}/", hand.pob_name()));
    let theirs = numbers(&output_of(case.exit), &prefix);
    differences(injected.state(), &at, &theirs)
}

fn differences(state: &State, at: &OffenceAt, theirs: &BTreeMap<String, f64>) -> Vec<String> {
    let stats = state.stats(at.actor).unwrap();
    OUTPUTS
        .into_iter()
        .filter_map(|stat| {
            let ours = match at.hand {
                Some(hand) => stats.hand(hand, stat),
                None => stats.get(OutStat::from_pob(stat.pob_name()).unwrap()),
            };
            let pob = theirs.get(stat.pob_name()).copied();
            let agree = match (ours, pob) {
                (Some(ours), Some(pob)) => ulp_distance(ours, pob) <= ULPS,
                (None, None) => true,
                _ => false,
            };
            (!agree).then(|| format!("{}: ours {ours:?}, PoB {pob:?}", stat.pob_name()))
        })
        .collect()
}

/// Why a fixture's crit captures cannot match yet.
#[derive(Clone, Copy, Debug)]
enum Blocker {
    /// The entry state does not decode: its weapon mods carry `sourceSlot`, which the mod model
    /// does not read yet.
    SourceSlot,
    /// The skill-data prelude adds the Integrated Efficiency `CritChance` INC mod
    /// (CalcOffence.lua:1014) after the `offence.entry` state the case starts from.
    PreludeMod,
}

impl Blocker {
    fn holds(self, diffs: &[String]) -> bool {
        match self {
            Self::SourceSlot => diffs
                .iter()
                .any(|diff| diff.starts_with("entry state") && diff.contains("sourceSlot")),
            Self::PreludeMod => !diffs.is_empty(),
        }
    }
}

const BLOCKED: [(&str, Blocker); 15] = [
    ("port-attacks-crit-damage-ranger-l50", Blocker::SourceSlot),
    (
        "port-attacks-crit-damage-static-ranger-l50",
        Blocker::SourceSlot,
    ),
    (
        "port-attacks-drillneck-pierce-ranger-l50",
        Blocker::SourceSlot,
    ),
    (
        "port-attacks-garukhan-bifurcated-monk-l50",
        Blocker::SourceSlot,
    ),
    ("port-attacks-garukhan-normal-monk-l50", Blocker::SourceSlot),
    (
        "port-attacks-heavy-bow-crit-damage-ranger-l50",
        Blocker::SourceSlot,
    ),
    (
        "port-attacks-inevitable-crit-bifurcated-ranger-l50",
        Blocker::SourceSlot,
    ),
    (
        "port-attacks-inevitable-crit-ranger-l50",
        Blocker::SourceSlot,
    ),
    (
        "port-attacks-inevitable-crit-zero-chance-ranger-l50",
        Blocker::SourceSlot,
    ),
    (
        "port-attacks-life-added-chaos-warrior-l50",
        Blocker::SourceSlot,
    ),
    (
        "port-attacks-local-crit-spell-local-monk-l50",
        Blocker::SourceSlot,
    ),
    (
        "port-attacks-spell-damage-to-attacks-witch-l50",
        Blocker::SourceSlot,
    ),
    (
        "port-offence-conversion-fractional-sorceress-l50",
        Blocker::SourceSlot,
    ),
    (
        "port-offence-conversion-rounding-sorceress-l50",
        Blocker::SourceSlot,
    ),
    (
        "port-attacks-integrated-efficiency-crit-chance-mercenary-l50",
        Blocker::PreludeMod,
    ),
];

fn blocker(fixture: &str) -> Option<Blocker> {
    BLOCKED
        .iter()
        .find(|(name, _)| *name == fixture)
        .map(|(_, blocker)| *blocker)
}

#[test]
fn crit_matches_pob_at_every_stateful_l4_capture() {
    let stage = Crit::new(
        &DATA,
        BuffMode::Effective,
        RepeatMode::from_input(Some("AVERAGE")),
    )
    .unwrap();
    let (mut passed, mut blocked) = (0, 0);
    let mut failures = Vec::new();
    for (name, bytes) in traces() {
        let stateful = stateful(&bytes);
        if stateful.is_empty() {
            continue;
        }
        let instances = parse_trace_captures(&bytes).unwrap();
        for case in cases(&instances, &stateful) {
            let diffs = run(&bytes, &case, &stage);
            let key = &case.crit.key;
            match blocker(&name) {
                Some(blocker) if blocker.holds(&diffs) => blocked += 1,
                Some(blocker) => failures.push(format!("{name} {key}: no longer {blocker:?}")),
                None if diffs.is_empty() => passed += 1,
                None => failures.push(format!("{name} {key}: {}", diffs.join("; "))),
            }
        }
    }
    println!("offence.crit: {passed} passed, {blocked} blocked");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!((passed, blocked), (61, 16));
}
