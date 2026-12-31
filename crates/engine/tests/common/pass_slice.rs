#![allow(clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tc_core::RequestBudget;
use tc_core::canon::{self, CanonValue, TypedPath};
use tc_crosscheck::attribution::{InstanceKey, Name, parse_trace_captures};
use tc_crosscheck::compare::{Applicable, ClosedPrefixes, Scope, Verdict, compare};
use tc_crosscheck::injected::{InjectedPoints, SliceHand, checkpoint_with, instance_pairs};
use tc_crosscheck::tolerance::{Level, Tolerance};
use tc_engine::offence::BuffMode;
use tc_engine::testkit::{Checkpoint, EnvCheckpoint, Injected, ctx_from_checkpoint};
use tc_engine::{ActorRef, Hand, InvocationId, PassKind, Stage};
use tc_moddb::Precision;

use super::DATA;

#[derive(Debug)]
pub enum Outcome {
    Passed,
    Undecodable(String),
    Failed(Vec<String>),
}

#[derive(Debug)]
pub struct Case {
    pub slice: String,
    pub fixture: String,
    pub entry: InstanceKey,
    pub outcome: Outcome,
}

struct Slice {
    name: String,
    fixtures: Vec<String>,
    actors: Vec<String>,
    keys: Vec<String>,
    exact_keys: Vec<String>,
    absent_keys: Vec<String>,
    points: InjectedPoints,
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck")
}

fn name(text: &str) -> Name {
    text.parse().unwrap()
}

fn strings(table: &toml::Table, key: &str) -> Vec<String> {
    let items = table.get(key).and_then(toml::Value::as_array);
    items
        .into_iter()
        .flatten()
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

fn slices(select: &impl Fn(&str) -> bool) -> Vec<Slice> {
    let mut slices = Vec::new();
    for entry in fs::read_dir(root().join("fixtures-inventory/slices")).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        let table: toml::Table = toml::from_str(&text).unwrap();
        let slice_name = table["name"].as_str().unwrap();
        let Some(injected) = table.get("injected").and_then(toml::Value::as_table) else {
            continue;
        };
        if !select(slice_name) {
            continue;
        }
        slices.push(Slice {
            name: slice_name.to_owned(),
            fixtures: strings(&table, "fixtures"),
            actors: strings(&table, "actors"),
            keys: strings(&table, "keys"),
            exact_keys: strings(&table, "exact_keys"),
            absent_keys: strings(&table, "absent_keys"),
            points: InjectedPoints {
                entry: name(injected["entry"].as_str().unwrap()),
                exit: strings(injected, "exit").iter().map(|e| name(e)).collect(),
                pass: name(injected["pass"].as_str().unwrap()),
                hand: injected
                    .get("hand")
                    .map(|hand| hand.as_str().unwrap().parse::<SliceHand>().unwrap()),
            },
        });
    }
    slices.sort_by(|a, b| a.name.cmp(&b.name));
    slices
}

pub fn buff_mode(env: Option<&EnvCheckpoint>) -> BuffMode {
    match env {
        Some(env) if env.mode_effective => BuffMode::Effective,
        Some(env) if env.mode_combat => BuffMode::Combat,
        Some(env) if env.mode_buffs => BuffMode::Buffed,
        Some(_) => BuffMode::Unbuffed,
        None => panic!("the entry state has no env"),
    }
}

/// Runs one stage from each entry instance of the slices named with `prefix`.
pub fn run<S: Stage + 'static>(
    prefix: &str,
    make: impl Fn(Option<&EnvCheckpoint>) -> S,
) -> Vec<Case> {
    run_stages(
        |slice| slice.starts_with(prefix),
        |env, _| vec![Box::new(make(env)) as Box<dyn Stage>],
    )
}

/// Runs the stages `make` gives for each entry instance's env and exit point, of the slices
/// `select` names: the first in the entry's pass, each later one at the skill level.
pub fn run_stages(
    select: impl Fn(&str) -> bool,
    make: impl Fn(Option<&EnvCheckpoint>, &Name) -> Vec<Box<dyn Stage>>,
) -> Vec<Case> {
    let mut cases = Vec::new();
    let slices = slices(&select);
    assert!(!slices.is_empty(), "no slice selected");
    for slice in &slices {
        for fixture in &slice.fixtures {
            let path = root().join("golden/L4").join(fixture).join("trace.json");
            let bytes = fs::read(&path).unwrap();
            for actor in &slice.actors {
                let pairs = instance_pairs(&bytes, &slice.points, &name(actor)).unwrap();
                for (entry, exit) in pairs {
                    let outcome = run_pair(&bytes, &entry, &exit, slice, &make);
                    cases.push(Case {
                        slice: slice.name.clone(),
                        fixture: fixture.clone(),
                        entry,
                        outcome,
                    });
                }
            }
        }
    }
    assert!(!cases.is_empty(), "no slice instance");
    cases
}

fn actor_of(name: &str) -> ActorRef {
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

fn run_pair(
    bytes: &[u8],
    entry: &InstanceKey,
    exit: &InstanceKey,
    slice: &Slice,
    make: &impl Fn(Option<&EnvCheckpoint>, &Name) -> Vec<Box<dyn Stage>>,
) -> Outcome {
    let checkpoint = match checkpoint_with(bytes, entry, &DATA) {
        Ok(checkpoint) => checkpoint,
        Err(err) => return Outcome::Undecodable(err.to_string()),
    };
    let stages = make(checkpoint.env.as_ref(), &exit.point);
    let mut injected = match ctx_from_checkpoint(&checkpoint, Precision::new(2).unwrap()) {
        Ok(injected) => injected,
        Err(err) => return Outcome::Undecodable(err.to_string()),
    };
    let actor = actor_of(entry.actor.as_str());
    let hand = entry.hand.as_ref().map(|name| {
        Hand::ALL
            .into_iter()
            .find(|hand| hand.pob_name() == name.as_str())
            .unwrap()
    });
    for (at, stage) in stages.iter().enumerate() {
        let invocation = InvocationId {
            stage: stage.id(),
            actor,
            skill: injected.skill().cloned(),
            hand: hand.filter(|_| at == 0),
            pass: pass_kind(entry.pass.as_str()),
            occurrence: entry.occurrence,
        };
        let mut ctx = injected.ctx(stage.as_ref(), &invocation);
        if let Err(err) = stage.run(&mut ctx, &invocation) {
            return Outcome::Failed(vec![format!("run {}: {err}", stage.id())]);
        }
    }
    let mut failures = skill_mods_differ(&injected, bytes, exit);
    let mut budget = RequestBudget::default();
    let stats = injected.state().stats(actor).unwrap();
    let projected = stats.project(&mut budget).unwrap();
    let ours = canon::flatten(&projected).unwrap();
    let captures = parse_trace_captures(bytes).unwrap();
    let theirs = captures
        .iter()
        .find(|capture| capture.key == *exit)
        .unwrap();
    failures.extend(differences(&ours, theirs.output.as_ref().unwrap(), slice));
    if failures.is_empty() {
        Outcome::Passed
    } else {
        Outcome::Failed(failures)
    }
}

/// Whether the capture `key` carries state; a skill-level point such as `offence.combine_leech`
/// captures only the output.
fn has_state(bytes: &[u8], key: &InstanceKey) -> bool {
    let trace: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    let raw = trace["captures"].as_array().unwrap();
    let captures = parse_trace_captures(bytes).unwrap();
    captures
        .iter()
        .zip(raw)
        .any(|(capture, raw)| capture.key == *key && raw.get("state").is_some())
}

/// The skill mods the run added, against PoB's at the exit, when the exit carries state.
fn skill_mods_differ(injected: &Injected, bytes: &[u8], exit: &InstanceKey) -> Vec<String> {
    if !has_state(bytes, exit) {
        return Vec::new();
    }
    let ours = injected.checkpoint().unwrap().canonical();
    let theirs = match checkpoint_with(bytes, exit, &DATA) {
        Ok(theirs) => theirs.canonical(),
        Err(err) => return vec![format!("exit state: {err}")],
    };
    let mods = |checkpoint: &Checkpoint| {
        let skill = checkpoint.skill.as_ref().unwrap();
        skill.layers.first().map(|layer| layer.mods.clone())
    };
    let (ours, theirs) = (mods(&ours), mods(&theirs));
    if ours == theirs {
        Vec::new()
    } else {
        vec![format!("skill mods: ours {ours:?}, PoB {theirs:?}")]
    }
}

fn refs(list: &[String]) -> Vec<&str> {
    list.iter().map(String::as_str).collect()
}

fn differences<'v>(
    actual: &BTreeMap<TypedPath, &'v CanonValue>,
    theirs: &'v BTreeMap<TypedPath, CanonValue>,
    slice: &Slice,
) -> Vec<String> {
    let expected: BTreeMap<TypedPath, &CanonValue> = theirs
        .iter()
        .map(|(path, value)| (path.clone(), value))
        .collect();
    let applicable = Applicable::new(
        &refs(&slice.keys),
        &refs(&slice.exact_keys),
        &refs(&slice.absent_keys),
    )
    .unwrap();
    let tolerance = fs::read_to_string(root().join("tolerance.toml")).unwrap();
    let tolerance = Tolerance::from_toml(&tolerance).unwrap();
    let closed = ClosedPrefixes::new(&[]).unwrap();
    let scope = Scope {
        level: Level::L4,
        applicable: &applicable,
        closed: &closed,
    };
    let comparison = compare(&tolerance, &scope, &expected, actual).unwrap();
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
