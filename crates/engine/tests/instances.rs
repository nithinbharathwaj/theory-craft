//! Checkpoint instances: what `Schedule::run_captured` captures, and, for every row of
//! `meta/checkpoint_map.toml`, the match between PoB's capture instances on the M1 slice and
//! pass-validation fixtures and the instances of production's schedule (docs/design/crosscheck.md
//! §7.3).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use tc_build::{Build, Limits};
use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_core::canon::{self, CanonValue};
use tc_crosscheck::attribution::{
    CheckpointMap, Instance, InstanceKey, Side, parse_instances, parse_trace_captures,
};
use tc_engine::perform::{DEFAULT_MAIN_SKILL, PerformStages};
use tc_engine::setup::resolve;
use tc_engine::{
    ActorRef, CalcEnv, CalcError, Capture, Envs, InvocationId, OutFamily, OutStat, PassEnv,
    PassKind, Pipeline, Schedule, Stage, StageCtx, StageId, State, Step, instances_json,
};
use tc_moddb::Precision;

use common::DATA;

/// A stage that sets the player's `Str` to `value`, or does nothing.
struct Stub {
    id: &'static str,
    value: Option<f64>,
}

impl Stage for Stub {
    fn id(&self) -> StageId {
        StageId::new(self.id)
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Attributes]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        self.value.map_or(Ok(()), |value| {
            ctx.set_stat(ActorRef::Player, OutStat::Str, value)
        })
    }
}

const fn stub(id: &'static str) -> Stub {
    Stub { id, value: None }
}

/// Stubs under the stage ids the checkpoint map names.
const STUBS: [Stub; 12] = [
    stub("perform.keystones"),
    stub("perform.attributes"),
    stub("perform.keystones_after_buffs"),
    stub("perform.charges"),
    stub("perform.misc_buffs"),
    stub("defence.armour_items"),
    stub("defence.pools"),
    stub("defence.resists"),
    stub("defence.block"),
    stub("defence.base_defences"),
    stub("defence.mitigation"),
    stub("defence.speed"),
];

fn stages(stubs: &[Stub; 12]) -> PerformStages<'_> {
    PerformStages {
        keystones: &stubs[0],
        attributes: &stubs[1],
        keystones_after_buffs: &stubs[2],
        charges: &stubs[3],
        misc_buffs: &stubs[4],
        armour_items: &stubs[5],
        pools: &stubs[6],
        resistances: &stubs[7],
        block: &stubs[8],
        base_defences: &stubs[9],
        mitigation: &stubs[10],
        speed: &stubs[11],
    }
}

/// A state with the player, the enemy and the default main skill, and that skill.
fn state(budget: &mut RequestBudget) -> (State, tc_engine::SkillRef) {
    let mut state = State::new(Precision::new(2).unwrap());
    for actor in [ActorRef::Player, ActorRef::Enemy] {
        state.add_actor(actor, budget).unwrap();
    }
    let id = tc_engine::SkillId::new(DEFAULT_MAIN_SKILL).unwrap();
    let main = state.add_skill(ActorRef::Player, id, budget).unwrap();
    (state, main)
}

/// The M1 main pass: the perform steps of `stages`.
fn schedule<'s>(
    stages: &PerformStages<'s>,
    main: &tc_engine::SkillRef,
    budget: &mut RequestBudget,
) -> Schedule<'s> {
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, budget)
        .unwrap();
    stages.push(&mut schedule, main, budget).unwrap();
    schedule.end_pass(budget).unwrap();
    schedule
}

fn captured(stubs: &[Stub; 12], budget: &mut RequestBudget) -> Result<Vec<Capture>, CalcError> {
    let (state, main) = state(&mut RequestBudget::default());
    let stages = stages(stubs);
    let schedule = schedule(&stages, &main, &mut RequestBudget::default());
    let captures = schedule.run_captured(&mut Envs::new(state), budget)?;
    Ok(captures.as_slice().to_vec())
}

#[test]
fn run_captured_takes_each_checkpoint_output_when_its_step_runs() {
    let stubs = [
        Stub {
            id: "a",
            value: Some(3.0),
        },
        stub("b"),
        stub("c"),
        stub("d"),
        stub("e"),
        stub("f"),
        stub("g"),
        stub("h"),
        stub("i"),
        stub("j"),
        stub("k"),
        stub("l"),
    ];
    let captures = captured(&stubs, &mut RequestBudget::default()).unwrap();
    let keys: Vec<String> = captures.iter().map(|c| c.instance.to_string()).collect();
    assert_eq!(keys, ["AfterDefence|player|MeleeUnarmedPlayer|-|main|1"]);
    assert_eq!(
        canon::encode_flat(&captures[0].output).unwrap(),
        r#"{"/Str":3}"#
    );

    let empty = captured(&STUBS, &mut RequestBudget::default()).unwrap();
    assert_eq!(empty[0].output, CanonValue::Empty);
}

#[test]
fn run_captured_charges_each_capture_and_run_captures_nothing() {
    let no_memory = || RequestBudget::new(BudgetLimits::default().with(Counter::Memory, 0));
    let err = captured(&STUBS, &mut no_memory()).unwrap_err();
    assert!(
        matches!(err, CalcError::BudgetExceeded(exceeded) if exceeded.counter == Counter::Memory)
    );

    let (state, main) = state(&mut RequestBudget::default());
    let stages = stages(&STUBS);
    let schedule = schedule(&stages, &main, &mut RequestBudget::default());
    schedule
        .run(&mut Envs::new(state), &mut no_memory())
        .unwrap();
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read_toml(rel: &str) -> toml::Table {
    toml::from_str(&fs::read_to_string(root().join(rel)).unwrap()).unwrap()
}

/// The fixtures of the M1 slices and the pass-validation fixtures.
fn fixtures() -> BTreeSet<String> {
    let dir = root().join("tests/crosscheck/fixtures-inventory/slices");
    let mut fixtures = BTreeSet::new();
    for entry in fs::read_dir(dir).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if !name.starts_with("M1-") {
            continue;
        }
        let slice = read_toml(&format!(
            "tests/crosscheck/fixtures-inventory/slices/{name}"
        ));
        let ids = slice.get("fixtures").and_then(toml::Value::as_array);
        fixtures.extend(
            ids.into_iter()
                .flatten()
                .map(|id| id.as_str().unwrap().to_owned()),
        );
    }
    assert!(fixtures.len() >= 20, "{} M1 fixtures", fixtures.len());
    let golden = fs::read_dir(root().join("tests/crosscheck/golden/L4")).unwrap();
    let names = golden.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let passes: Vec<String> = names.filter(|name| name.starts_with("pass-")).collect();
    assert_eq!(passes.len(), 4, "{passes:?}");
    fixtures.extend(passes);
    fixtures
}

/// `captures` in the instance form the engine writes, read back as the crosscheck reads it.
fn instances(captures: &[Capture]) -> Vec<Instance> {
    parse_instances(instances_json(captures).unwrap().as_bytes()).unwrap()
}

/// The key on `to` that `key` on `from` corresponds to, if `key` is on `from`: the same skill,
/// hand and occurrence (docs/design/crosscheck.md §7.3).
fn mapped(from: &Side, to: &Side, key: &InstanceKey) -> Option<InstanceKey> {
    let on = key.point == from.point && key.actor == from.actor && key.pass == from.pass;
    on.then(|| InstanceKey {
        point: to.point.clone(),
        actor: to.actor.clone(),
        pass: to.pass.clone(),
        ..key.clone()
    })
}

/// How many instances of `from` are on the row's side `from_side`, and the keys of those whose
/// key is not among `to`.
fn every_mapped(
    from: &[Instance],
    from_side: &Side,
    to_side: &Side,
    to: &[Instance],
) -> (usize, Vec<InstanceKey>) {
    let to: BTreeSet<&InstanceKey> = to.iter().map(|instance| &instance.key).collect();
    let keys: Vec<InstanceKey> = (from.iter())
        .filter_map(|i| mapped(from_side, to_side, &i.key))
        .collect();
    let count = keys.len();
    (
        count,
        keys.into_iter().filter(|key| !to.contains(key)).collect(),
    )
}

/// The stages the schedule runs before the first step of `checkpoint` and after the previous
/// checkpoint of the same pass, each once, in the order they first run.
fn stages_before(schedule: &Schedule<'_>, checkpoint: &str) -> Vec<String> {
    let mut since: Vec<String> = Vec::new();
    for step in schedule.steps() {
        match step {
            Step::Run { id, .. } if !since.iter().any(|stage| stage == id.stage.name()) => {
                since.push(id.stage.name().to_owned());
            }
            Step::Checkpoint { instance } if instance.checkpoint.name() == checkpoint => {
                return since;
            }
            Step::Checkpoint { .. } | Step::PassBegin { .. } => since.clear(),
            _ => {}
        }
    }
    panic!("no {checkpoint} step")
}

/// Our instances of fixture `id` as production runs it, the schedule's stages before each row's
/// checkpoint, and whether the main skill is disabled.
fn production(id: &str, map: &CheckpointMap) -> (Vec<Instance>, Vec<Vec<String>>, bool) {
    let budget = &mut RequestBudget::default();
    let xml = fs::read(root().join(format!("tests/crosscheck/golden/L4/{id}/build.xml")));
    let build = Build::from_xml(&xml.unwrap(), &Limits::default(), budget).unwrap();
    let resolved = resolve(&build, &DATA, DATA.oracle(), budget).unwrap();
    let env = CalcEnv::new(&build, &DATA, &resolved);
    let pipeline = Pipeline::new(&build, &DATA, &resolved, &env, DATA.oracle()).unwrap();
    let run = pipeline.run(budget).unwrap();
    let rows = map.rows().iter();
    let stages = rows.map(|row| stages_before(&run.schedule, row.ours.point.as_str()));
    let state = run.envs.get(PassEnv::Main);
    let main = state.main_skill(ActorRef::Player).unwrap().unwrap();
    let disabled = state.skill_calc(main).unwrap().flags.contains("disable");
    (
        instances(run.captures.as_slice()),
        stages.collect(),
        disabled,
    )
}

#[test]
fn every_mapped_pob_instance_on_the_m1_and_pass_fixtures_has_our_instance_with_the_same_key() {
    let map = CheckpointMap::from_toml(
        &fs::read_to_string(root().join("tests/crosscheck/meta/checkpoint_map.toml")).unwrap(),
    )
    .unwrap();
    let points: Vec<&str> = map
        .rows()
        .iter()
        .map(|row| row.ours.point.as_str())
        .collect();
    assert_eq!(points, ["AfterDefence", "AfterOffence"]);
    let want: Vec<Vec<String>> = (map.rows().iter())
        .map(|row| row.stages.iter().map(ToString::to_string).collect())
        .collect();
    let mut disabled_skills = 0;
    let mut diverging = Vec::new();
    for id in fixtures() {
        let (ours, stages, disabled) = production(&id, &map);
        if disabled {
            disabled_skills += 1;
            assert_eq!(stages[0], want[0], "{id}");
            assert_eq!(stages[1], ["offence.skill_data"], "{id}");
        } else {
            assert_eq!(stages, want, "{id}");
        }
        let trace = fs::read(root().join(format!("tests/crosscheck/golden/L4/{id}/trace.json")));
        let pob = parse_trace_captures(&trace.unwrap()).unwrap();
        for row in map.rows() {
            let (matched, ours_missing) = every_mapped(&pob, &row.pob, &row.ours, &ours);
            assert_eq!(matched, 1, "{id}: PoB instances at {}", row.pob.point);
            let (_, pob_missing) = every_mapped(&ours, &row.ours, &row.pob, &pob);
            let missing = ours_missing.iter().chain(&pob_missing);
            diverging.extend(missing.map(|key| format!("{id} no instance {key}")));
        }
    }
    assert!(disabled_skills > 0);
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    if let Err(drift) = known.check("instances.m1").unwrap().verify(diverging) {
        panic!("{drift}");
    }
}
