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
use tc_core::model::{ModValue, OutputName};
use tc_crosscheck::Error;
use tc_crosscheck::attribution::{Instance, InstanceKey, parse_trace_captures};
use tc_crosscheck::compare::{Applicable, ClosedPrefixes, Scope, Verdict, compare};
use tc_crosscheck::injected::checkpoint_with;
use tc_crosscheck::tolerance::{Level, Tolerance};
use tc_data::{Interpolation, Skill, StatSet};
use tc_engine::offence::costs::Costs;
use tc_engine::testkit::{Checkpoint, ctx_from_checkpoint};
use tc_engine::{ActorRef, CalcError, InvocationId, OutFamily, OutStat, PassKind, Stage};
use tc_moddb::Precision;

use common::DATA;

const ENTRY: &str = "offence.costs";
const EXIT: &str = "offence.pass_list";

/// The fixtures whose entry state holds a weapon mod with `sourceSlot`, which the mod model does
/// not read yet. Each decodes once the model reads it, and must then leave this list.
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

/// The instances whose skill's cost depends on its level, which trace v2 does not capture, and
/// whose captured state does not confirm the gem level of the fixture's build.
const BLOCKED_BY_LEVEL: usize = 17;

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
    /// The stage needs the active effect's level, which trace v2 does not capture.
    NoLevel,
    /// The entry state holds a mod with `sourceSlot`, which the mod model does not read yet.
    SourceSlot,
    /// Anything else.
    Fail(String),
}

/// Runs the stage on the `offence.costs` instance `key` and compares its family with the exit's
/// output.
fn run(id: &str, bytes: &[u8], captures: &[Instance], key: &InstanceKey) -> Outcome {
    let entry = at_point(key, "offence.entry");
    let mut checkpoint = match checkpoint_with(bytes, &entry, &DATA) {
        Ok(checkpoint) => checkpoint,
        Err(Error::Invalid {
            field: "mod",
            value,
        }) if value.contains("sourceSlot") => {
            return Outcome::SourceSlot;
        }
        Err(err) => return Outcome::Fail(format!("{err}")),
    };
    let actor = actor(key);
    let state = checkpoint
        .actors
        .iter_mut()
        .find(|entry| entry.actor == actor);
    state.unwrap().stats = numbers(output(captures, key));
    let mut injected = ctx_from_checkpoint(&checkpoint, Precision::new(2).unwrap()).unwrap();
    let level = confirmed_level(id, &checkpoint);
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
    if let (Some(level), Some(skill)) = (level, invocation.skill.as_ref()) {
        let mut calc = ctx.skill_calc(skill).unwrap().clone();
        calc.level = Some(level);
        ctx.set_skill_calc(skill, calc).unwrap();
    }
    match stage.run(&mut ctx, &invocation) {
        Ok(()) => {}
        Err(CalcError::NoSkillLevel) => return Outcome::NoLevel,
        Err(err) => return Outcome::Fail(format!("{err}")),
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

/// The level of the entry skill's gem in fixture `id`'s build, when the captured skill state
/// confirms it: trace v2 does not capture the active effect's level, and an effect that adds
/// levels makes it differ from the gem's.
///
/// The level is confirmed when, for a stat set of the skill at that level, every fixed stat value
/// is among the captured skill data and skill mod values (as is, or divided by 60, 100 or 1000,
/// as PoB's stat maps scale them), and those of each neighbouring level are not.
fn confirmed_level(id: &str, checkpoint: &Checkpoint) -> Option<u32> {
    let skill = checkpoint.skill.as_ref()?;
    let level = gem_level(id, skill.id.as_str())?;
    let data = DATA.skill(skill.id.as_str()).unwrap()?;
    let mut captured: Vec<f64> = skill
        .layers
        .iter()
        .flat_map(|layer| &layer.mods)
        .filter_map(|modifier| match modifier.value {
            ModValue::Number(value) => Some(value),
            _ => None,
        })
        .collect();
    let calc = skill.calc.as_ref()?;
    captured.extend(calc.data.iter().filter_map(|(_, value)| match value {
        ModValue::Number(value) => Some(*value),
        _ => None,
    }));
    let seen = |value: f64| {
        [1.0, 60.0, 100.0, 1000.0].iter().any(|scale| {
            captured
                .iter()
                .any(|held| held.total_cmp(&(value / scale)).is_eq())
        })
    };
    confirms(&data, level, seen).then_some(level)
}

/// Whether a stat set of `skill` has its fixed values at `level` all `seen`, and not at either
/// neighbouring level.
fn confirms(skill: &Skill, level: u32, seen: impl Fn(f64) -> bool) -> bool {
    let all_seen = |set: &StatSet, level: u32| -> Option<bool> {
        let at = set.levels.get(level)?;
        let mut fixed = at.values.iter().enumerate().filter(|(index, _)| {
            at.interpolation
                .get(*index)
                .is_none_or(|i| *i == Interpolation::Fixed)
        });
        let first = fixed.next()?;
        Some(seen(*first.1) && fixed.all(|(_, value)| seen(*value)))
    };
    skill.stat_sets.iter().any(|set| {
        let neighbours = [level.checked_sub(1), level.checked_add(1)];
        all_seen(set, level) == Some(true)
            && neighbours
                .into_iter()
                .flatten()
                .all(|other| all_seen(set, other) != Some(true))
    })
}

/// The `level` of the first gem of fixture `id`'s build whose `skillId` is `skill`.
fn gem_level(id: &str, skill: &str) -> Option<u32> {
    let xml = fs::read_to_string(root().join("golden/L4").join(id).join("build.xml")).ok()?;
    let tag = format!("skillId=\"{skill}\"");
    let gem = xml.split("<Gem ").skip(1).find(|gem| {
        let attributes = gem.split('>').next().unwrap_or("");
        attributes.contains(&tag)
    })?;
    let level = gem.split('>').next()?.split(" level=\"").nth(1)?;
    level.split('"').next()?.parse().ok()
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

#[test]
fn injected_costs_match_the_pass_list_entry_on_every_trace_v2_fixture() {
    let mut passed = BTreeMap::new();
    let mut no_level = BTreeMap::new();
    let mut source_slot = BTreeMap::new();
    let mut failures = Vec::new();
    for (id, bytes) in fixtures() {
        let captures = parse_trace_captures(&bytes).unwrap();
        let keys = captures.iter().map(|capture| &capture.key);
        for key in keys.filter(|key| key.point.as_str() == ENTRY) {
            match run(&id, &bytes, &captures, key) {
                Outcome::Pass => *passed.entry(id.clone()).or_insert(0) += 1,
                Outcome::NoLevel => *no_level.entry(id.clone()).or_insert(0) += 1,
                Outcome::SourceSlot => *source_slot.entry(id.clone()).or_insert(0) += 1,
                Outcome::Fail(why) => failures.push(format!("{key} ({id}): {why}")),
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    let blocked: Vec<&str> = source_slot.keys().map(String::as_str).collect();
    assert_eq!(blocked, BLOCKED_BY_SOURCE_SLOT);
    let total = |counts: &BTreeMap<String, usize>| counts.values().sum::<usize>();
    assert_eq!(total(&no_level), BLOCKED_BY_LEVEL, "{no_level:#?}");
    assert_eq!(total(&passed), 39, "{passed:#?}");
    for costed in COSTED {
        assert!(passed.contains_key(costed), "{costed}: {no_level:#?}");
    }
}
