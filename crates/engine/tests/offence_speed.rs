//! `offence.hit_chance_speed` and `offence.combine_speed` injected at every L4 fixture's offence
//! calls: each call's `offence.entry` state with the actor output of the loop's entry point, then
//! loop A against the `offence.combine_speed` point and combine A against the next point.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use tc_core::RequestBudget;
use tc_core::canon::{self, CanonValue, TypedPath};
use tc_core::model::OutputName;
use tc_crosscheck::attribution::{Instance, InstanceKey, parse_trace_captures};
use tc_crosscheck::compare::{Applicable, ClosedPrefixes, Scope, Verdict, compare};
use tc_crosscheck::data::load_dir;
use tc_crosscheck::injected::checkpoint_with;
use tc_crosscheck::tolerance::{Level, Tolerance};
use tc_data::GameData;
use tc_engine::offence::speed::{CombineSpeed, HitChanceSpeed, RepeatMode};
use tc_engine::offence::{BuffMode, OffencePass, PassList};
use tc_engine::testkit::{Checkpoint, Injected, ctx_from_checkpoint};
use tc_engine::{
    ActorRef, CalcError, Hand, InvocationId, OutFamily, PassKind, Stage, StageCtx, StageId,
};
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

const OWNED: [&str; 27] = [
    "Accuracy",
    "AccuracyHitChance",
    "AccuracyHitChanceUncapped",
    "HitChance",
    "enemyBlockChance",
    "AverageBurstHits",
    "Repeats",
    "Speed",
    "CastRate",
    "Time",
    "Cooldown",
    "TriggerTime",
    "ChannelTime",
    "ChannelSpeed",
    "TotemActionSpeed",
    "FiringRate",
    "BoltCount",
    "EffectiveBoltCount",
    "ChanceToNotConsumeAmmo",
    "ChanceToReloadInstantly",
    "TotalFiringTime",
    "ReloadRate",
    "ReloadTime",
    "EffectiveReloadTime",
    "HitTime",
    "HitSpeed",
    "BrandTicks",
];

const OWNED_ACTOR: [&str; 5] = [
    "SustainableTrauma",
    "QuantityMultiplier",
    "MovementSpeedWhileUsingSkill",
    "MovementSpeedWhileUsingSkillPercent",
    "enemyHasSpellBlock",
];

struct PassListProbe;

impl Stage for PassListProbe {
    fn id(&self) -> StageId {
        StageId::new("offence.pass_list")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::HandOffence]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let skill = invocation.skill.clone().unwrap();
        let actor = invocation.actor;
        let passes = PassList::from(&ctx.skill_calc(&skill)?.flags);
        for &hand in passes.tables() {
            ctx.add_hand(actor, hand)?;
        }
        let mut sources = [None, None];
        for pass in passes.passes() {
            if let OffencePass::Hand(hand) = pass {
                let index = usize::from(hand == Hand::OffHand);
                sources[index] = ctx.weapon(actor, hand)?.cloned();
            }
        }
        ctx.set_passes(actor, &skill, passes, sources)
    }
}

struct Call {
    entry: InstanceKey,
    captures: Vec<Instance>,
}

fn calls(bytes: &[u8]) -> Vec<Call> {
    let mut calls: Vec<Call> = Vec::new();
    let mut open: Option<Call> = None;
    for instance in parse_trace_captures(bytes).unwrap() {
        let key = &instance.key;
        if !key.point.as_str().starts_with("offence.") {
            continue;
        }
        if key.point.as_str() == "offence.entry" {
            calls.extend(open.take());
            open = Some(Call {
                entry: key.clone(),
                captures: Vec::new(),
            });
        } else if let Some(call) = open.as_mut()
            && key.actor == call.entry.actor
            && key.skill == call.entry.skill
            && key.pass == call.entry.pass
        {
            call.captures.push(instance);
        }
    }
    calls.extend(open);
    calls
}

impl Call {
    fn first(&self, point: &str) -> Option<&Instance> {
        self.captures.iter().find(|c| c.key.point.as_str() == point)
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

fn injected(bytes: &[u8], call: &Call, at: &Instance) -> Result<Injected, String> {
    let mut checkpoint: Checkpoint =
        checkpoint_with(bytes, &call.entry, &DATA).map_err(|err| err.to_string())?;
    let actor = actor_of(call.entry.actor.as_str());
    let output = at.output.as_ref().unwrap();
    let stats: Vec<(OutputName, f64)> = output
        .iter()
        .filter_map(|(path, value)| {
            let text = path.to_string();
            let name = text.strip_prefix('/')?;
            match value {
                CanonValue::Number(n) if !name.contains('/') => {
                    Some((OutputName::from_pob(name), *n))
                }
                _ => None,
            }
        })
        .collect();
    let entry = checkpoint
        .actors
        .iter_mut()
        .find(|a| a.actor == actor)
        .unwrap();
    entry.stats = stats;
    Ok(ctx_from_checkpoint(&checkpoint.canonical(), Precision::new(2).unwrap()).unwrap())
}

fn run(injected: &mut Injected, stage: &dyn Stage, actor: ActorRef, hand: Option<Hand>) {
    let invocation = InvocationId {
        stage: stage.id(),
        actor,
        skill: injected.skill().cloned(),
        hand,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let mut ctx = injected.ctx(stage, &invocation);
    stage
        .run(&mut ctx, &invocation)
        .unwrap_or_else(|err| panic!("{}: {err}", stage.id().name()));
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
    let mut exact = Vec::new();
    let mut absent = Vec::new();
    let actor_paths = OWNED.iter().chain(&OWNED_ACTOR).map(|n| format!("/{n}"));
    let hand_paths = ["MainHand", "OffHand"]
        .iter()
        .flat_map(|hand| OWNED.iter().map(move |n| format!("/{hand}/{n}")));
    for path in actor_paths.chain(hand_paths) {
        let held = expected.keys().any(|key| key.to_string() == path);
        if held { &mut exact } else { &mut absent }.push(path);
    }
    let exact: Vec<&str> = exact.iter().map(String::as_str).collect();
    let absent: Vec<&str> = absent.iter().map(String::as_str).collect();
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

fn run_call(bytes: &[u8], call: &Call) -> Outcome {
    match points(call) {
        Some((entry_at, combine_at, exit_at)) => match injected(bytes, call, entry_at) {
            Ok(injected) => Outcome::Ran(run_loops(injected, call, combine_at, exit_at)),
            Err(err) => Outcome::Undecodable(err),
        },
        None => Outcome::Skipped,
    }
}

fn points(call: &Call) -> Option<(&Instance, &Instance, &Instance)> {
    let combine_at = call.first("offence.combine_speed")?;
    let entry_at = call.first("offence.hit_chance_speed").unwrap_or(combine_at);
    let exit_at = call
        .captures
        .iter()
        .skip_while(|c| c.key.point.as_str() != "offence.combine_speed")
        .nth(1)?;
    Some((entry_at, combine_at, exit_at))
}

fn run_loops(
    mut injected: Injected,
    call: &Call,
    combine_at: &Instance,
    exit_at: &Instance,
) -> Vec<String> {
    let actor = actor_of(call.entry.actor.as_str());
    run(&mut injected, &PassListProbe, actor, None);
    let hit_chance_speed = HitChanceSpeed::new(&DATA, BuffMode::Effective);
    let passes = {
        let skill = injected.skill().unwrap();
        PassList::from(&injected.state().skill_calc(skill).unwrap().flags)
    };
    for pass in passes.passes() {
        let hand = match pass {
            OffencePass::Skill => None,
            OffencePass::Hand(hand) => Some(hand),
        };
        run(&mut injected, &hit_chance_speed, actor, hand);
    }
    let mut found: Vec<String> = failures(&injected, actor, combine_at)
        .into_iter()
        .map(|f| format!("loop A {f}"))
        .collect();
    run(
        &mut injected,
        &CombineSpeed::new(&DATA, RepeatMode::None),
        actor,
        None,
    );
    found.extend(
        failures(&injected, actor, exit_at)
            .into_iter()
            .map(|f| format!("combine A at {} {f}", exit_at.key.point)),
    );
    found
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

const BLOCKED_BY_SKILL_DATA_STATE: [&str; 5] = [
    "port-attacks-integrated-efficiency-speed-mercenary-l50 player|FallingThunderPlayer|skill|1",
    "port-attacks-integrated-efficiency-speed-mercenary-l50 player|MeleeQuarterstaffPlayer|main|1",
    "port-offence-armour-break-fulldps-witch-l50 player|BonestormPlayer|fulldps|1",
    "port-offence-armour-break-fulldps-witch-l50 player|BonestormPlayer|main|1",
    "port-skills-flicker-strike-power-charges-monk-l50 player|FlickerStrikePlayer|main|1",
];

#[test]
fn every_l4_offence_call_matches_pob_after_loop_a_and_combine_a() {
    let root = repo().join("tests/crosscheck/golden/L4");
    let mut fixtures: Vec<PathBuf> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    fixtures.sort();
    let (mut passed, mut total) = (0, 0);
    let mut report = Vec::new();
    let mut blocked = Vec::new();
    let mut prelude_blocked = Vec::new();
    let mut without_state = 0;
    for fixture in fixtures {
        let bytes = fs::read(fixture.join("trace.json")).unwrap();
        let id = fixture.file_name().unwrap().to_str().unwrap().to_owned();
        if !bytes.windows(10).any(|window| window == b"\"trace.v2\"") {
            without_state += 1;
            continue;
        }
        for call in calls(&bytes) {
            match run_call(&bytes, &call) {
                Outcome::Skipped => {}
                Outcome::Undecodable(err) if err.contains("sourceSlot") => {
                    if !blocked.contains(&id) {
                        blocked.push(id.clone());
                    }
                }
                Outcome::Undecodable(err) => report.push(format!("{id} {}: {err}", call.label())),
                Outcome::Ran(found) => {
                    total += 1;
                    let label = format!("{id} {}", call.label());
                    if found.is_empty() {
                        passed += 1;
                    } else if BLOCKED_BY_SKILL_DATA_STATE.contains(&label.as_str()) {
                        prelude_blocked.push(label);
                    } else {
                        report.push(format!("{label}: {found:?}"));
                    }
                }
            }
        }
    }
    eprintln!(
        "offence speed: {passed}/{total} calls match, {} of the others blocked by skill data \
         state; {} fixtures blocked by sourceSlot; {without_state} fixtures without state",
        prelude_blocked.len(),
        blocked.len()
    );
    assert!(report.is_empty(), "{}", report.join("\n"));
    prelude_blocked.sort();
    assert_eq!(
        prelude_blocked, BLOCKED_BY_SKILL_DATA_STATE,
        "the calls blocked by skill data state changed"
    );
    assert_eq!(
        blocked, BLOCKED_BY_SOURCE_SLOT,
        "the fixtures blocked by sourceSlot changed"
    );
}
