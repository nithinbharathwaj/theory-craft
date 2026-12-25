//! PLAN M3-12: `offence.hit_damage` on PoB's state. Every pair of the committed M3-12 slices runs
//! from its `offence.hit_damage` entry state, with the conversion table built from that state
//! (M3-11 has no trace boundary), and is compared with PoB's outputs at `offence.leech`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tc_core::RequestBudget;
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::hit_damage::IgnoreChanceMode;
use tc_core::canon::{self, CanonValue};
use tc_crosscheck::attribution::{InstanceKey, Name, parse_trace_captures};
use tc_crosscheck::compare::ulp_distance;
use tc_crosscheck::injected::{InjectedPoints, SliceHand, checkpoint_with, instance_pairs};
use tc_engine::offence::hit_damage::{Equilibrium, HitDamage, HitDamageConfig};
use tc_engine::offence::{BuffMode, Conversion};
use tc_engine::testkit::{ConfigValue, EnvCheckpoint, ctx_from_checkpoint};
use tc_engine::{ActorRef, CalcError, Hand, InvocationId, PassKind, Stage};
use tc_moddb::{Precision, TagProblem};

use common::DATA;

/// The project's comparison rule (`tests/crosscheck/tolerance.toml`).
const ULPS: u128 = 4;

/// The fixtures whose skill's `Damage` MORE mods carry a `Multiplier` or `MultiplierThreshold`
/// tag with a `scalar` (consumed charge effects), which the mod model does not read yet. Each
/// runs once the model reads it, and must then leave this list.
const BLOCKED_BY_TAG_SCALAR: [&str; 2] = [
    "port-skills-barrage-spiral-volley-ranger-l50",
    "port-skills-pinnacle-of-power-sorceress-l50",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck")
}

fn name(text: &str) -> Name {
    text.parse().unwrap()
}

/// One committed M3-12 slice.
struct Slice {
    name: String,
    fixtures: Vec<String>,
    actor: Name,
    keys: Vec<String>,
    points: InjectedPoints,
}

fn slices() -> Vec<Slice> {
    let dir = root().join("fixtures-inventory/slices");
    let mut slices = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let file = path.file_name().unwrap().to_str().unwrap();
        if !file.starts_with("M3-12-") {
            continue;
        }
        let slice: toml::Table = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let strings = |value: &toml::Value| -> Vec<String> {
            let items = value.as_array().unwrap().iter();
            items
                .map(|item| item.as_str().unwrap().to_owned())
                .collect()
        };
        let injected = &slice["injected"];
        let [actor] = &strings(&slice["actors"])[..] else {
            panic!("{file}: one actor");
        };
        slices.push(Slice {
            name: slice["name"].as_str().unwrap().to_owned(),
            fixtures: strings(&slice["fixtures"]),
            actor: name(actor),
            keys: strings(&slice["keys"]),
            points: InjectedPoints {
                entry: name(injected["entry"].as_str().unwrap()),
                exit: strings(&injected["exit"]).iter().map(|e| name(e)).collect(),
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

fn trace(id: &str) -> Vec<u8> {
    fs::read(root().join(format!("golden/L4/{id}/trace.json"))).unwrap()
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

/// The buff mode of the env's flags.
fn mode(env: &EnvCheckpoint) -> BuffMode {
    match (env.mode_effective, env.mode_combat, env.mode_buffs) {
        (true, _, _) => BuffMode::Effective,
        (false, true, _) => BuffMode::Combat,
        (false, false, true) => BuffMode::Buffed,
        (false, false, false) => BuffMode::Unbuffed,
    }
}

/// The config inputs hit damage reads, from the env's `configInput`.
fn config(env: &EnvCheckpoint) -> HitDamageConfig {
    let input = |key: &str| {
        env.config
            .iter()
            .find(|(name, _)| &**name == key)
            .map(|(_, v)| v)
    };
    let equilibrium = match input("EEIgnoreHitDamage") {
        Some(ConfigValue::Boolean(true)) => Equilibrium::IgnoresHitDamage,
        _ => Equilibrium::CountsHitDamage,
    };
    let ignore_chance_mode = match input("ChanceToIgnoreEnemyPhysicalDamageReductionMode") {
        Some(ConfigValue::Text(text)) => IgnoreChanceMode::from_input(Some(text)),
        _ => IgnoreChanceMode::from_input(None),
    };
    let enemy_resists =
        DamageTypeMap::from_fn(
            |kind: DamageType| match input(&format!("enemy{kind}Resist")) {
                Some(ConfigValue::Number(n)) => Some(*n),
                _ => None,
            },
        );
    HitDamageConfig {
        equilibrium,
        ignore_chance_mode,
        enemy_resists,
    }
}

/// The numbers of a capture's output, by path.
fn exit_numbers(bytes: &[u8], key: &InstanceKey) -> BTreeMap<String, f64> {
    let captures = parse_trace_captures(bytes).unwrap();
    let capture = captures.into_iter().find(|capture| capture.key == *key);
    let output = capture.unwrap().output.unwrap();
    numbers(
        output
            .iter()
            .map(|(path, value)| (path.as_str().to_owned(), value)),
    )
}

fn numbers<'v>(entries: impl Iterator<Item = (String, &'v CanonValue)>) -> BTreeMap<String, f64> {
    entries
        .filter_map(|(path, value)| match value {
            CanonValue::Number(n) => Some((path, *n)),
            _ => None,
        })
        .collect()
}

/// The index of the skill's active stat set, from 1, which trace v2 does not capture: as PoB's
/// `SkillsTab` loads it from the build (a gem's `StatSetIndex` child for the granted effect; a
/// minion skill's `MinionSkillIndexLookup`), 1 when the build does not set it (CalcSetup.lua line
/// 2372, CalcActiveSkill.lua line 1184).
fn stat_set_index(fixture: &str, skill: &str, actor: ActorRef) -> u32 {
    let xml = fs::read_to_string(root().join(format!("golden/L4/{fixture}/build.xml"))).unwrap();
    if actor == ActorRef::Minion {
        assert!(!xml.contains("<MinionSkillIndexLookup"), "{fixture}");
        return 1;
    }
    let tag = format!("<StatSetIndex grantedEffect=\"{skill}\"");
    let mut indexes = xml.split(&tag).skip(1).map(|rest| {
        let index = rest.split(" index=\"").nth(1).unwrap();
        index.split('"').next().unwrap().parse::<u32>().unwrap()
    });
    let index = indexes.next().unwrap_or(1);
    assert!(indexes.all(|other| other == index), "{fixture} {skill}");
    index
}

/// How one pair ran.
enum Outcome {
    Pass,
    TagScalar,
    Fail(String),
}

/// Runs conversion, then hit damage from the pair's entry state; the slice keys and the pass's
/// `<Type>EffMult` that differ from PoB's at the exit.
fn run(
    slice: &Slice,
    fixture: &str,
    bytes: &[u8],
    entry: &InstanceKey,
    exit: &InstanceKey,
) -> Outcome {
    let checkpoint = match checkpoint_with(bytes, entry, &DATA) {
        Ok(checkpoint) => checkpoint,
        Err(err) => return Outcome::Fail(format!("entry state: {err}")),
    };
    let env = checkpoint.env.as_ref().unwrap();
    let stage = HitDamage::new(&DATA, mode(env), config(env)).unwrap();
    let mut injected = ctx_from_checkpoint(&checkpoint, Precision::new(2).unwrap()).unwrap();
    let skill = injected.skill().cloned();
    let actor = actor(&slice.actor);
    let hand = entry.hand.as_ref().map(hand);
    let invocation = |stage: &dyn Stage, hand| InvocationId {
        stage: stage.id(),
        actor,
        skill: skill.clone(),
        hand,
        pass: pass_kind(&entry.pass),
        occurrence: entry.occurrence,
    };
    let conversion = invocation(&Conversion, None);
    let mut ctx = injected.ctx(&Conversion, &conversion);
    let skill_ref = skill.as_ref().unwrap();
    let mut calc = ctx.skill_calc(skill_ref).unwrap().clone();
    let id = checkpoint.skill.as_ref().unwrap().id.as_str();
    calc.stat_set = Some(stat_set_index(fixture, id, actor));
    ctx.set_skill_calc(skill_ref, calc).unwrap();
    if let Err(err) = Conversion.run(&mut ctx, &conversion) {
        return Outcome::Fail(format!("conversion: {err}"));
    }
    let call = invocation(&stage, hand);
    match stage.run(&mut injected.ctx(&stage, &call), &call) {
        Ok(()) => {}
        Err(CalcError::ModDb {
            source:
                tc_moddb::Error::UnknownTag {
                    problem: TagProblem::UnexpectedShape,
                },
            ..
        }) => return Outcome::TagScalar,
        Err(err) => return Outcome::Fail(format!("run: {err:?}")),
    }
    let state = injected.state();
    let ours = state.stats(actor).unwrap();
    let ours = ours.project(&mut RequestBudget::default()).unwrap();
    let ours = canon::flatten(&ours).unwrap();
    let ours = numbers(
        ours.iter()
            .map(|(path, value)| (path.as_str().to_owned(), *value)),
    );
    let theirs = exit_numbers(bytes, exit);
    let prefix = hand.map_or_else(String::new, |hand| format!("/{}", hand.pob_name()));
    let eff_mults = DamageType::ALL.map(|kind| format!("{prefix}/{kind}EffMult"));
    let mut diffs = Vec::new();
    for key in slice.keys.iter().chain(&eff_mults) {
        let (ours, pob) = (ours.get(key).copied(), theirs.get(key).copied());
        let agree = match (ours, pob) {
            (Some(ours), Some(pob)) => ulp_distance(ours, pob) <= ULPS,
            (None, None) => true,
            _ => false,
        };
        if !agree {
            diffs.push(format!("{key}: ours {ours:?}, PoB {pob:?}"));
        }
    }
    for diagnostic in state.diagnostics() {
        diffs.push(format!("{diagnostic:?}"));
    }
    if diffs.is_empty() {
        Outcome::Pass
    } else {
        Outcome::Fail(diffs.join("; "))
    }
}

#[test]
fn injected_hit_damage_matches_the_leech_entry_on_every_m3_12_slice_pair() {
    let mut passed = BTreeMap::new();
    let mut tag_scalar = BTreeMap::<String, usize>::new();
    let mut failures = Vec::new();
    for slice in slices() {
        for fixture in &slice.fixtures {
            let bytes = trace(fixture);
            let pairs = instance_pairs(&bytes, &slice.points, &slice.actor).unwrap();
            for (entry, exit) in pairs {
                match run(&slice, fixture, &bytes, &entry, &exit) {
                    Outcome::Pass => *passed.entry(slice.name.clone()).or_insert(0) += 1,
                    Outcome::TagScalar => *tag_scalar.entry(fixture.clone()).or_insert(0) += 1,
                    Outcome::Fail(why) => {
                        failures.push(format!("{} {fixture} {entry}: {why}", slice.name))
                    }
                }
            }
        }
    }
    println!("offence.hit_damage: {passed:?} passed, {tag_scalar:?} blocked");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let blocked: Vec<&str> = tag_scalar.keys().map(String::as_str).collect();
    assert_eq!(blocked, BLOCKED_BY_TAG_SCALAR);
    let counts: Vec<(&str, usize)> = passed.iter().map(|(s, n)| (s.as_str(), *n)).collect();
    let want = [
        ("M3-12-main-hand", 24),
        ("M3-12-minion", 1),
        ("M3-12-off-hand", 3),
        ("M3-12-skill", 22),
    ];
    assert_eq!(counts, want);
}
