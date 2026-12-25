//! `offence.skill_data` from PoB's `offence.entry` state: on every L4 fixture whose trace
//! captures that state, the stage's outputs equal PoB's at `offence.costs`, the next stage's
//! entry, exactly, and no stage output PoB leaves unset is written.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde_json::Value;
use tc_core::canon::{self, CanonValue};
use tc_crosscheck::attribution::{InstanceKey, Name, parse_trace_captures};
use tc_crosscheck::compare::{Applicable, ClosedPrefixes, Scope, Verdict, compare};
use tc_crosscheck::data::load_dir;
use tc_crosscheck::injected::{InjectedPoints, checkpoint_with, instance_pairs};
use tc_crosscheck::tolerance::{Level, Tolerance};
use tc_data::GameData;
use tc_engine::offence::skill_data::SkillStats;
use tc_engine::testkit::ctx_from_checkpoint;
use tc_engine::{ActorRef, DiagnosticKind, InvocationId, OutFamily, OutStat, PassKind, Stage};
use tc_moddb::Precision;

/// The fixtures whose entry state holds a weapon mod with `sourceSlot`, which the mod model does
/// not read yet, so their checkpoints do not decode.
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

/// The runs blocked by what the stage cannot read, each with its problems: the minion data
/// of a summoning skill, the support colours of Integrated Efficiency, and a `Multiplier` tag
/// with `scalar` on Barrage's mods, which the mod model does not evaluate yet.
const BLOCKED: [&str; 14] = [
    "pass-minion-enemy-witch-l50 RaiseZombiePlayer main: Unsupported offence.minion_data",
    "pass-minion-enemy-witch-l50 RaiseZombiePlayer main: /ActiveMinionLimit: Missing",
    "pass-minion-fulldps-witch-l50 RaiseZombiePlayer fulldps: Unsupported offence.minion_data",
    "pass-minion-fulldps-witch-l50 RaiseZombiePlayer fulldps: /ActiveMinionLimit: Missing",
    "pass-minion-fulldps-witch-l50 RaiseZombiePlayer skill: Unsupported offence.minion_data",
    "pass-minion-fulldps-witch-l50 RaiseZombiePlayer skill: /ActiveMinionLimit: Missing",
    "port-attacks-integrated-efficiency-crit-chance-mercenary-l50 MeleeQuarterstaffPlayer main: Unsupported offence.skill_mod_conversion",
    "port-attacks-integrated-efficiency-crit-chance-mercenary-l50 FallingThunderPlayer skill: Unsupported offence.skill_mod_conversion",
    "port-attacks-integrated-efficiency-damage-mercenary-l50 MeleeQuarterstaffPlayer main: Unsupported offence.skill_mod_conversion",
    "port-attacks-integrated-efficiency-damage-mercenary-l50 FallingThunderPlayer skill: Unsupported offence.skill_mod_conversion",
    "port-attacks-integrated-efficiency-speed-mercenary-l50 MeleeQuarterstaffPlayer main: Unsupported offence.skill_mod_conversion",
    "port-attacks-integrated-efficiency-speed-mercenary-l50 FallingThunderPlayer skill: Unsupported offence.skill_mod_conversion",
    "port-skills-barrage-ice-shot-ranger-l50 IceShotPlayer main: ModDb { stage: Some(StageId(\"offence.skill_data\")), source: UnknownTag { problem: UnexpectedShape } }",
    "port-skills-barrage-spiral-volley-ranger-l50 SpiralVolleyPlayer main: ModDb { stage: Some(StageId(\"offence.skill_data\")), source: UnknownTag { problem: UnexpectedShape } }",
];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

static DATA: LazyLock<GameData> = LazyLock::new(|| {
    let dir = fs::read_dir(repo().join("data"))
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

/// The stage's outputs: its own family, and the `Offence` stats it writes at actor level.
fn stage_outputs() -> Vec<&'static str> {
    let own = OutStat::ALL
        .into_iter()
        .filter(|stat| stat.family() == OutFamily::OffenceSkill);
    own.chain([OutStat::Repeats, OutStat::Cooldown])
        .map(OutStat::pob_name)
        .collect()
}

/// The top-level paths of a flattened output, without the string outputs (`…String`), which
/// the engine does not model yet, even where PoB stores a number in them.
fn numbers(output: &Value) -> BTreeMap<String, Value> {
    let entries = output.as_object().unwrap();
    entries
        .iter()
        .filter(|(path, value)| {
            path.matches('/').count() == 1 && !value.is_string() && !path.ends_with("String")
        })
        .map(|(path, value)| (path.clone(), value.clone()))
        .collect()
}

fn pass_kind(name: &str) -> PassKind {
    [PassKind::Main, PassKind::FullDps, PassKind::Skill]
        .into_iter()
        .find(|pass| pass.name() == name)
        .unwrap()
}

fn actor(name: &str) -> ActorRef {
    [ActorRef::Player, ActorRef::Minion]
        .into_iter()
        .find(|actor| actor.name() == name)
        .unwrap()
}

/// The capture `key`'s output.
fn output<'d>(doc: &'d Value, key: &InstanceKey) -> &'d Value {
    let id = key.to_string();
    let captures = doc["captures"].as_array().unwrap();
    let capture = captures.iter().find(|capture| {
        let point = capture["point"].as_str().unwrap();
        id.starts_with(point) && capture_key(capture) == id
    });
    &capture.unwrap()["output"]
}

fn capture_key(capture: &Value) -> String {
    let field = |name: &str| {
        capture[name]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("-")
    };
    format!(
        "{}|{}|{}|{}|{}|{}",
        capture["point"].as_str().unwrap(),
        capture["actor"].as_str().unwrap(),
        field("skill"),
        field("hand"),
        capture["pass"].as_str().unwrap(),
        capture["occurrence"]
    )
}

/// One injected run: the stage's mismatches against the exit capture and its diagnostics, or
/// `None` when the entry state holds a mod with `sourceSlot`, which the mod model does not read
/// yet.
fn run_pair(
    bytes: &[u8],
    doc: &Value,
    entry: &InstanceKey,
    exit: &InstanceKey,
) -> Option<Vec<String>> {
    let checkpoint = match checkpoint_with(bytes, entry, &DATA) {
        Ok(checkpoint) => checkpoint,
        Err(err) if err.to_string().contains("sourceSlot") => return None,
        Err(err) => panic!("{entry}: {err}"),
    };
    let mut injected = ctx_from_checkpoint(&checkpoint, Precision::new(2).unwrap()).unwrap();
    let stage = SkillStats::new(&DATA);
    let invocation = InvocationId {
        stage: stage.id(),
        actor: actor(entry.actor.as_str()),
        skill: injected.skill().cloned(),
        hand: None,
        pass: pass_kind(entry.pass.as_str()),
        occurrence: entry.occurrence,
    };
    let mut ctx = injected.ctx(&stage, &invocation);
    if let Err(err) = stage.run(&mut ctx, &invocation) {
        return Some(vec![format!("{err:?}")]);
    }
    let mut problems: Vec<String> = injected
        .state()
        .diagnostics()
        .iter()
        .map(|diagnostic| match &diagnostic.kind {
            DiagnosticKind::Unsupported { mechanic } => format!("Unsupported {mechanic}"),
            other => format!("{other:?}"),
        })
        .collect();
    let after = injected.checkpoint().unwrap();
    let ours = after
        .actors
        .iter()
        .find(|a| a.actor == invocation.actor)
        .unwrap();
    let actual: serde_json::Map<String, Value> = ours
        .stats
        .iter()
        .map(|(name, value)| (format!("/{}", name.pob_name()), Value::from(*value)))
        .collect();
    let before = numbers(output(doc, entry));
    let expected = numbers(output(doc, exit));
    let written: Vec<&str> = expected
        .iter()
        .filter(|(path, value)| before.get(*path) != Some(value))
        .map(|(path, _)| path.as_str())
        .collect();
    let absent: Vec<String> = stage_outputs()
        .into_iter()
        .map(|name| format!("/{name}"))
        .filter(|path| !expected.contains_key(path))
        .collect();
    let absent: Vec<&str> = absent.iter().map(String::as_str).collect();
    let applicable = Applicable::new(&[], &written, &absent).unwrap();
    problems.extend(verdicts(&applicable, &expected, &actual));
    Some(problems)
}

/// The failed verdicts of `applicable` comparing `actual` with `expected`, exactly.
fn verdicts(
    applicable: &Applicable,
    expected: &BTreeMap<String, Value>,
    actual: &serde_json::Map<String, Value>,
) -> Vec<String> {
    let flat = |map: serde_json::Map<String, Value>| {
        canon::decode_flat(&serde_json::to_vec(&Value::Object(map)).unwrap()).unwrap()
    };
    let expected: CanonValue = flat(expected.clone().into_iter().collect());
    let actual: CanonValue = flat(actual.clone());
    let tolerance =
        Tolerance::from_toml("schema = \"tolerance.v1\"\n[default]\nulps = 0\n").unwrap();
    let closed = ClosedPrefixes::new(&[]).unwrap();
    let scope = Scope {
        level: Level::L4,
        applicable,
        closed: &closed,
    };
    let comparison = compare(
        &tolerance,
        &scope,
        &canon::flatten(&expected).unwrap(),
        &canon::flatten(&actual).unwrap(),
    )
    .unwrap();
    comparison
        .gate
        .iter()
        .filter(|(_, verdict)| **verdict != Verdict::Pass)
        .map(|(path, verdict)| format!("{}: {verdict:?}", path.as_str()))
        .collect()
}

/// Each `(entry, exit)` pair of a trace, for every pass and actor with a stateful entry.
fn pairs(bytes: &[u8], doc: &Value) -> Vec<(InstanceKey, InstanceKey)> {
    let groups: BTreeSet<(String, String)> = parse_trace_captures(bytes)
        .unwrap()
        .into_iter()
        .map(|instance| instance.key)
        .filter(|key| key.point.as_str() == "offence.entry")
        .filter(|key| has_state(doc, key))
        .map(|key| (key.pass.as_str().to_owned(), key.actor.as_str().to_owned()))
        .collect();
    let mut all = Vec::new();
    for (pass, actor) in groups {
        let points = InjectedPoints {
            entry: "offence.entry".parse().unwrap(),
            exit: vec!["offence.costs".parse().unwrap()],
            pass: pass.parse().unwrap(),
            hand: None,
        };
        all.extend(instance_pairs(bytes, &points, &actor.parse::<Name>().unwrap()).unwrap());
    }
    all
}

fn has_state(doc: &Value, key: &InstanceKey) -> bool {
    let id = key.to_string();
    doc["captures"]
        .as_array()
        .unwrap()
        .iter()
        .any(|capture| capture_key(capture) == id && capture.get("state").is_some())
}

#[test]
fn skill_data_outputs_match_offence_costs_on_every_stateful_fixture() {
    let root = repo().join("tests/crosscheck/golden/L4");
    let mut fixtures: Vec<PathBuf> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path().join("trace.json"))
        .filter(|path| path.exists())
        .collect();
    fixtures.sort();
    let mut report = Vec::new();
    let mut failures = Vec::new();
    let mut source_slot = Vec::new();
    for path in fixtures {
        let bytes = fs::read(&path).unwrap();
        let doc: Value = serde_json::from_slice(&bytes).unwrap();
        if doc["schema"] != "trace.v2" {
            continue;
        }
        let id = path
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let pairs = pairs(&bytes, &doc);
        let mut passed = 0;
        for (entry, exit) in &pairs {
            match run_pair(&bytes, &doc, entry, exit) {
                None => source_slot.push(id.clone()),
                Some(problems) if problems.is_empty() => passed += 1,
                Some(problems) => {
                    let at = format!(
                        "{id} {} {}",
                        entry.skill.as_ref().unwrap().as_str(),
                        entry.pass
                    );
                    failures.extend(
                        problems
                            .into_iter()
                            .map(|problem| format!("{at}: {problem}")),
                    );
                }
            }
        }
        report.push(format!("{id}: {passed}/{}", pairs.len()));
    }
    source_slot.dedup();
    assert_eq!(
        source_slot, BLOCKED_BY_SOURCE_SLOT,
        "fixtures blocked by sourceSlot"
    );
    assert_eq!(failures, BLOCKED, "{report:#?}");
}
