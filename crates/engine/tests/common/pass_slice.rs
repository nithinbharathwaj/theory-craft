#![allow(clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use tc_core::RequestBudget;
use tc_core::canon::{self, CanonValue, TypedPath};
use tc_core::model::OutputName;
use tc_crosscheck::attribution::{Instance, InstanceKey, parse_trace_captures};
use tc_crosscheck::compare::{Applicable, ClosedPrefixes, Scope, Verdict, compare};
use tc_crosscheck::injected::checkpoint_with;
use tc_crosscheck::tolerance::{Level, Tolerance};
use tc_engine::offence::PassList;
use tc_engine::testkit::ctx_from_checkpoint;
use tc_engine::{ActorRef, Hand, HandStat, InvocationId, OffenceAt, PassKind, Stage};
use tc_moddb::Precision;

use super::DATA;

pub struct PassSlice<'a> {
    pub entry: &'a str,
    pub exit: &'a str,
    pub pass: &'a [&'a str],
    pub actor: &'a [&'a str],
}

#[derive(Debug)]
pub enum Outcome {
    Passed,
    Undecodable(String),
    Failed(Vec<String>),
}

#[derive(Debug)]
pub struct Case {
    pub fixture: String,
    pub label: String,
    pub outcome: Outcome,
}

pub fn run(slice: &PassSlice<'_>, stage: &dyn Stage) -> Vec<Case> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4");
    let mut fixtures: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    fixtures.sort();
    let mut cases = Vec::new();
    for dir in fixtures {
        let Ok(bytes) = fs::read(dir.join("trace.json")) else {
            continue;
        };
        let fixture = dir.file_name().unwrap().to_str().unwrap().to_owned();
        let instances = parse_trace_captures(&bytes).unwrap();
        for (entry, at) in captures(&bytes, &instances, slice) {
            let (Some(at), Some(exit)) = (instances.get(at), instances.get(at + 1)) else {
                continue;
            };
            let label = format!(
                "{}|{}|{}|{}|{}",
                at.key.actor,
                at.key.skill.as_ref().map_or("-", |s| s.as_str()),
                at.key.pass,
                at.key.occurrence,
                at.key.hand.as_ref().map_or("-", |h| h.as_str()),
            );
            let outcome = run_capture(&bytes, &entry, at, exit, slice, stage);
            cases.push(Case {
                fixture: fixture.clone(),
                label,
                outcome,
            });
        }
    }
    cases
}

fn same_call(a: &InstanceKey, b: &InstanceKey) -> bool {
    (&a.actor, &a.skill, &a.pass, a.occurrence) == (&b.actor, &b.skill, &b.pass, b.occurrence)
}

fn captures(
    bytes: &[u8],
    instances: &[Instance],
    slice: &PassSlice<'_>,
) -> Vec<(InstanceKey, usize)> {
    let doc: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    if doc["schema"] != "trace.v2" {
        return Vec::new();
    }
    let raw = doc["captures"].as_array().unwrap();
    let mut found = Vec::new();
    let mut entry = None;
    for (at, instance) in instances.iter().enumerate() {
        let point = instance.key.point.as_str();
        if point == "offence.entry" {
            entry = raw[at].get("state").is_some().then(|| instance.key.clone());
        } else if point == slice.entry
            && let Some(entry) = entry.as_ref()
            && same_call(entry, &instance.key)
        {
            let exit = &instances[at + 1];
            assert_eq!(exit.key.point.as_str(), slice.exit, "{}", exit.key);
            assert_eq!(exit.key.hand, instance.key.hand, "{}", exit.key);
            found.push((entry.clone(), at));
        }
    }
    found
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

fn numbers(instance: &Instance, prefix: &str) -> Vec<(String, f64)> {
    instance
        .output
        .iter()
        .flatten()
        .filter_map(|(path, value)| {
            let path = path.to_string();
            let name = path.strip_prefix(prefix)?;
            match value {
                CanonValue::Number(n) if !name.contains('/') => Some((name.to_owned(), *n)),
                _ => None,
            }
        })
        .collect()
}

fn run_capture(
    bytes: &[u8],
    entry: &InstanceKey,
    at: &Instance,
    exit: &Instance,
    slice: &PassSlice<'_>,
    stage: &dyn Stage,
) -> Outcome {
    let actor = actor_of(at.key.actor.as_str());
    let hand = at.key.hand.as_ref().map(|name| {
        Hand::ALL
            .into_iter()
            .find(|hand| hand.pob_name() == name.as_str())
            .unwrap()
    });
    let mut checkpoint = match checkpoint_with(bytes, entry, &DATA) {
        Ok(checkpoint) => checkpoint,
        Err(err) => return Outcome::Undecodable(err.to_string()),
    };
    let held = checkpoint
        .actors
        .iter_mut()
        .find(|held| held.actor == actor)
        .unwrap();
    held.stats = numbers(at, "/")
        .into_iter()
        .map(|(name, value)| (OutputName::from_pob(&name), value))
        .collect();
    let mut injected =
        ctx_from_checkpoint(&checkpoint.canonical(), Precision::new(2).unwrap()).unwrap();
    let skill = injected.skill().unwrap().clone();
    let invocation = InvocationId {
        stage: stage.id(),
        actor,
        skill: Some(skill.clone()),
        hand,
        pass: pass_kind(at.key.pass.as_str()),
        occurrence: at.key.occurrence,
    };
    let pass = OffenceAt::of(&invocation).unwrap();
    let mut ctx = injected.ctx(stage, &invocation);
    let passes = PassList::from(&ctx.skill_calc(&skill).unwrap().flags);
    if let PassList::Attack(_) = passes {
        let sources = Hand::ALL.map(|hand| ctx.weapon(actor, hand).unwrap().cloned());
        ctx.set_passes(actor, &skill, passes, sources).unwrap();
        for hand in Hand::ALL {
            for (name, value) in numbers(at, &format!("/{}/", hand.pob_name())) {
                if let Some(stat) = HandStat::from_pob(&name) {
                    ctx.set_hand_stat(actor, hand, stat, value).unwrap();
                }
            }
        }
    }
    if let Err(err) = stage.run(&mut ctx, &invocation) {
        return Outcome::Failed(vec![format!("run: {err}")]);
    }
    let failures = differences(injected.state(), &pass, exit, slice);
    if failures.is_empty() {
        Outcome::Passed
    } else {
        Outcome::Failed(failures)
    }
}

fn differences(
    state: &tc_engine::State,
    pass: &OffenceAt,
    exit: &Instance,
    slice: &PassSlice<'_>,
) -> Vec<String> {
    let mut budget = RequestBudget::default();
    let ours = state
        .stats(pass.actor)
        .unwrap()
        .project(&mut budget)
        .unwrap();
    let actual = canon::flatten(&ours).unwrap();
    let expected: BTreeMap<TypedPath, &CanonValue> = exit
        .output
        .as_ref()
        .unwrap()
        .iter()
        .map(|(path, value)| (path.clone(), value))
        .collect();
    let prefix = pass
        .hand
        .map_or("/".to_owned(), |hand| format!("/{}/", hand.pob_name()));
    let owned = slice
        .pass
        .iter()
        .map(|name| format!("{prefix}{name}"))
        .chain(slice.actor.iter().map(|name| format!("/{name}")));
    let (mut exact, mut absent) = (Vec::new(), Vec::new());
    for path in owned {
        let held = expected.keys().any(|key| key.to_string() == path);
        if held { &mut exact } else { &mut absent }.push(path);
    }
    let exact: Vec<&str> = exact.iter().map(String::as_str).collect();
    let absent: Vec<&str> = absent.iter().map(String::as_str).collect();
    let applicable = Applicable::new(&[], &exact, &absent).unwrap();
    let tolerance = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/tolerance.toml"),
    )
    .unwrap();
    let tolerance = Tolerance::from_toml(&tolerance).unwrap();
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
