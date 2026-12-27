//! PLAN M5-09: the leech stages on PoB's state (design note 0025 §7). `offence.leech` runs from
//! every `offence.average_dps` entry instance of the committed M3-15 slices and the leech
//! fixtures, where PoB's leech section has just written the pass's leech outputs from the same
//! inputs, with those outputs removed first; `offence.combine_leech` runs after average DPS and
//! combine B from each last pass's entry, against `offence.exit`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use tc_core::RequestBudget;
use tc_core::canon::{self, CanonValue};
use tc_crosscheck::attribution::{InstanceKey, Name, parse_trace_captures};
use tc_crosscheck::compare::ulp_distance;
use tc_crosscheck::injected::{InjectedPoints, SliceHand, checkpoint_with, instance_pairs};
use tc_engine::offence::average_dps::{AverageDps, CombineDps};
use tc_engine::offence::leech::{CombineLeech, Leech};
use tc_engine::testkit::{Checkpoint, ctx_from_checkpoint};
use tc_engine::{ActorRef, CalcEnv, Hand, InvocationId, PassKind, Stage};
use tc_moddb::Precision;

use common::DATA;

/// The project's comparison rule (`tests/crosscheck/tolerance.toml`).
const ULPS: u128 = 4;

const RESOURCES: [&str; 3] = ["Life", "Mana", "EnergyShield"];
const TYPES: [&str; 5] = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];

/// The pass outputs of `offence.leech`, after a resource.
const PASS_KEYS: [&str; 18] = [
    "LeechAmountHitAvg",
    "LeechAmountHitMin",
    "LeechAmountHitMax",
    "LeechAmountCritAvg",
    "LeechAmountCritMin",
    "LeechAmountCritMax",
    "LeechInstantProportion",
    "LeechDuration",
    "LeechInstances",
    "LeechAmountAvg",
    "LeechActiveInstances",
    "LeechCritActiveChance",
    "LeechBaseEffective",
    "LeechBaseMin",
    "LeechBaseMax",
    "OnHit",
    "OnHitRate",
    "OnKill",
];

/// The outputs of `offence.combine_leech`, after a resource.
const COMBINED_KEYS: [&str; 12] = [
    "LeechInstantProportion",
    "LeechAmountAvg",
    "LeechDuration",
    "LeechInstances",
    "LeechAmountInstant",
    "LeechRateInstant",
    "LeechRateOverTime",
    "LeechAmountTotal",
    "LeechRateTotal",
    "LeechAmountPerHit",
    "LeechGainRate",
    "LeechGainPerHit",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck")
}

fn name(text: &str) -> Name {
    text.parse().unwrap()
}

/// The leech fixtures and the hands of their passes.
const LEECH_FIXTURES: [(&str, &[&str]); 4] = [
    (
        "offence-leech-alternating-warrior-l50",
        &["main-hand", "off-hand"],
    ),
    ("offence-leech-crit-bow-ranger-l50", &["main-hand"]),
    (
        "offence-leech-double-warrior-l50",
        &["main-hand", "off-hand"],
    ),
    ("offence-leech-spell-sorceress-l50", &["skill"]),
];

/// One average DPS slice of M3-15, or a leech fixture's pass: its fixtures, actor and points.
struct Slice {
    fixtures: Vec<String>,
    actor: Name,
    points: InjectedPoints,
}

fn slices() -> Vec<Slice> {
    let dir = root().join("fixtures-inventory/slices");
    let mut slices = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let slice: toml::Table = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let injected = slice.get("injected").and_then(toml::Value::as_table);
        let Some(injected) =
            injected.filter(|i| i["entry"].as_str() == Some("offence.average_dps"))
        else {
            continue;
        };
        let strings = |value: &toml::Value| -> Vec<String> {
            let items = value.as_array().unwrap().iter();
            items
                .map(|item| item.as_str().unwrap().to_owned())
                .collect()
        };
        let [actor] = &strings(&slice["actors"])[..] else {
            panic!("{}: one actor", path.display());
        };
        slices.push(Slice {
            fixtures: strings(&slice["fixtures"]),
            actor: name(actor),
            points: InjectedPoints {
                entry: name("offence.average_dps"),
                exit: strings(&injected["exit"]).iter().map(|e| name(e)).collect(),
                pass: name(injected["pass"].as_str().unwrap()),
                hand: injected
                    .get("hand")
                    .map(|hand| hand.as_str().unwrap().parse::<SliceHand>().unwrap()),
            },
        });
    }
    for (fixture, hands) in LEECH_FIXTURES {
        for hand in hands {
            slices.push(Slice {
                fixtures: vec![fixture.to_owned()],
                actor: name("player"),
                points: InjectedPoints {
                    entry: name("offence.average_dps"),
                    exit: vec![name("offence.hand_buffs"), name("offence.combine_leech")],
                    pass: name("main"),
                    hand: Some(hand.parse::<SliceHand>().unwrap()),
                },
            });
        }
    }
    slices
}

/// `checkpoint` without the outputs named in `omit` in the actor's output and hand tables, so a
/// stage that does not write one leaves it absent.
fn without(mut checkpoint: Checkpoint, actor: ActorRef, omit: &BTreeSet<String>) -> Checkpoint {
    let held = checkpoint
        .actors
        .iter_mut()
        .find(|held| held.actor == actor);
    let held = held.unwrap();
    held.stats.retain(|(name, _)| {
        let stat = name.out_stat();
        !stat.is_some_and(|stat| omit.contains(stat.pob_name()))
    });
    for table in held.hands.iter_mut().flatten() {
        table.retain(|(stat, _)| !omit.contains(stat.pob_name()));
    }
    checkpoint
}

fn actor(name: &Name) -> ActorRef {
    match name.as_str() {
        "player" => ActorRef::Player,
        "minion" => ActorRef::Minion,
        other => panic!("offence actor {other}"),
    }
}

fn pass_kind(name: &Name) -> PassKind {
    match name.as_str() {
        "main" => PassKind::Main,
        "fulldps" => PassKind::FullDps,
        "skill" => PassKind::Skill,
        other => panic!("pass {other}"),
    }
}

fn hand(name: &Name) -> Hand {
    Hand::ALL
        .into_iter()
        .find(|hand| hand.pob_name() == name.as_str())
        .unwrap()
}

/// The numbers of a capture's output, by path.
fn capture_numbers(bytes: &[u8], key: &InstanceKey) -> BTreeMap<String, f64> {
    let captures = parse_trace_captures(bytes).unwrap();
    let capture = captures.into_iter().find(|capture| capture.key == *key);
    let output = capture.unwrap().output.unwrap();
    numbers(output.iter().map(|(path, value)| (path.as_str(), value)))
}

fn numbers<'v>(entries: impl Iterator<Item = (&'v str, &'v CanonValue)>) -> BTreeMap<String, f64> {
    entries
        .filter_map(|(path, value)| match value {
            CanonValue::Number(n) => Some((path.to_owned(), *n)),
            _ => None,
        })
        .collect()
}

/// The `offence.exit` capture of `entry`'s actor, skill and pass.
fn offence_exit(bytes: &[u8], entry: &InstanceKey) -> InstanceKey {
    let captures = parse_trace_captures(bytes).unwrap();
    let exit = captures.into_iter().map(|capture| capture.key).find(|key| {
        key.point.as_str() == "offence.exit"
            && key.actor == entry.actor
            && key.skill == entry.skill
            && key.pass == entry.pass
            && key.occurrence == entry.occurrence
    });
    exit.unwrap()
}

/// Where a stage of a run runs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Runs {
    InPass,
    AtSkill,
}

/// Runs `stages` from `entry`'s state without the outputs `omit` names; the keys of `keys` that
/// differ from PoB's at `exit`, and every diagnostic.
fn run(
    bytes: &[u8],
    slice: &Slice,
    entry: &InstanceKey,
    exit: &InstanceKey,
    stages: &[(&dyn Stage, Runs)],
    keys: &[String],
    omit: &BTreeSet<String>,
) -> Vec<String> {
    let actor = actor(&slice.actor);
    let checkpoint = without(checkpoint_with(bytes, entry, &DATA).unwrap(), actor, omit);
    let mut injected = ctx_from_checkpoint(&checkpoint, Precision::new(2).unwrap()).unwrap();
    for &(stage, runs) in stages {
        let invocation = InvocationId {
            stage: stage.id(),
            actor,
            skill: injected.skill().cloned(),
            hand: entry
                .hand
                .as_ref()
                .map(hand)
                .filter(|_| runs == Runs::InPass),
            pass: pass_kind(&entry.pass),
            occurrence: entry.occurrence,
        };
        let mut ctx = injected.ctx(stage, &invocation);
        if let Err(err) = stage.run(&mut ctx, &invocation) {
            return vec![format!("run {}: {err}", stage.id())];
        }
    }
    let state = injected.state();
    let ours = state.stats(actor).unwrap();
    let ours = ours.project(&mut RequestBudget::default()).unwrap();
    let ours = canon::flatten(&ours).unwrap();
    let ours = numbers(ours.iter().map(|(path, value)| (path.as_str(), *value)));
    let theirs = capture_numbers(bytes, exit);
    let mut diffs: Vec<String> = keys
        .iter()
        .filter_map(|key| {
            let (ours, pob) = (ours.get(key).copied(), theirs.get(key).copied());
            let agree = match (ours, pob) {
                (Some(ours), Some(pob)) => ulp_distance(ours, pob) <= ULPS,
                (None, None) => true,
                _ => false,
            };
            (!agree).then(|| format!("{key}: ours {ours:?}, PoB {pob:?}"))
        })
        .collect();
    diffs.extend(state.diagnostics().iter().map(|d| format!("{d:?}")));
    diffs
}

/// Each `(fixture, slice, entry, exit)` of the average DPS slices, once per entry.
fn pairs() -> Vec<(String, usize, InstanceKey, InstanceKey)> {
    let mut seen = BTreeSet::new();
    let mut pairs = Vec::new();
    for (at, slice) in slices().iter().enumerate() {
        for fixture in &slice.fixtures {
            let bytes = trace(fixture);
            for (entry, exit) in instance_pairs(&bytes, &slice.points, &slice.actor).unwrap() {
                if seen.insert((fixture.clone(), entry.to_string())) {
                    pairs.push((fixture.clone(), at, entry, exit));
                }
            }
        }
    }
    pairs
}

fn trace(id: &str) -> Vec<u8> {
    fs::read(root().join(format!("golden/L4/{id}/trace.json"))).unwrap()
}

fn prefixed(prefix: &str, resource: &str, suffix: &str) -> String {
    format!("{prefix}/{resource}{suffix}")
}

#[test]
fn leech_matches_the_pass_outputs_at_every_average_dps_entry() {
    let slices = slices();
    let stage = Leech::new(&DATA).unwrap();
    let mut failures = Vec::new();
    let mut ran = 0;
    for (fixture, at, entry, _) in pairs() {
        let bytes = trace(&fixture);
        let prefix = entry
            .hand
            .as_ref()
            .map_or_else(String::new, |h| format!("/{h}"));
        let mut names = BTreeSet::new();
        for resource in RESOURCES {
            names.extend(PASS_KEYS.map(|suffix| format!("{resource}{suffix}")));
            names.extend(TYPES.map(|kind| format!("{resource}LeechFrom{kind}")));
            names.insert(format!("Enemy{resource}Regen"));
        }
        let keys: Vec<String> = names
            .iter()
            .map(|name| format!("{prefix}/{name}"))
            .collect();
        let stages: [(&dyn Stage, Runs); 1] = [(&stage, Runs::InPass)];
        let diffs = run(&bytes, &slices[at], &entry, &entry, &stages, &keys, &names);
        if !diffs.is_empty() {
            failures.push(format!("{fixture} {entry}: {}", diffs.join("; ")));
        }
        ran += 1;
    }
    println!("offence.leech: {ran} entry instances");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(ran, 58);
}

#[test]
fn combine_leech_matches_offence_exit_after_every_last_pass() {
    let slices = slices();
    let mut failures = Vec::new();
    let mut ran = 0;
    for (fixture, at, entry, exit) in pairs() {
        if exit.point.as_str() != "offence.combine_leech" {
            continue;
        }
        let bytes = trace(&fixture);
        let checkpoint = checkpoint_with(&bytes, &entry, &DATA).unwrap();
        let env = CalcEnv::try_from(checkpoint.env.as_ref().unwrap()).unwrap();
        let average = AverageDps::new(env.offence.pvp);
        let combine = CombineDps::new(&DATA);
        let leech = CombineLeech::new(&DATA, env.enemy_level).unwrap();
        let stages: [(&dyn Stage, Runs); 3] = [
            (&average, Runs::InPass),
            (&combine, Runs::AtSkill),
            (&leech, Runs::AtSkill),
        ];
        let keys: Vec<String> = RESOURCES
            .iter()
            .flat_map(|resource| COMBINED_KEYS.map(|suffix| prefixed("", resource, suffix)))
            .collect();
        let exit = offence_exit(&bytes, &entry);
        let diffs = run(
            &bytes,
            &slices[at],
            &entry,
            &exit,
            &stages,
            &keys,
            &BTreeSet::new(),
        );
        if !diffs.is_empty() {
            failures.push(format!("{fixture} {entry}: {}", diffs.join("; ")));
        }
        ran += 1;
    }
    println!("offence.combine_leech: {ran} last passes");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(ran, 53);
}
