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
    CheckpointMap, Instance, InstanceKey, Row, Side, parse_instances, parse_trace_captures,
};
use tc_engine::perform::{DEFAULT_MAIN_SKILL, EstimationStages, PerformOptions, PerformStages};
use tc_engine::setup::{SetupKey, Setups, resolve};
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
const STUBS: [Stub; 19] = [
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
    stub("defence.hit_avoidance"),
    stub("defence.mitigation"),
    stub("defence.speed"),
    stub("defence.damage_taken"),
    stub("defence.taken_from_hit"),
    stub("defence.stun"),
    stub("defence.ehp_pools"),
    stub("defence.hits_to_die"),
    stub("defence.maximum_hit"),
];

fn stages(stubs: &[Stub; 19]) -> PerformStages<'_> {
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
        hit_avoidance: &stubs[10],
        mitigation: &stubs[11],
        speed: &stubs[12],
        estimations: EstimationStages {
            damage_taken: &stubs[13],
            taken_from_hit: &stubs[14],
            stun: &stubs[15],
            ehp_pools: &stubs[16],
            hits_to_die: &stubs[17],
            maximum_hit: &stubs[18],
        },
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
    stages
        .push(&mut schedule, main, PerformOptions::default(), budget)
        .unwrap();
    schedule.end_pass(budget).unwrap();
    schedule
}

fn captured(stubs: &[Stub; 19], budget: &mut RequestBudget) -> Result<Vec<Capture>, CalcError> {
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
        stub("m"),
        stub("n"),
        stub("o"),
        stub("p"),
        stub("q"),
        stub("r"),
        stub("s"),
    ];
    let captures = captured(&stubs, &mut RequestBudget::default()).unwrap();
    let keys: Vec<String> = captures.iter().map(|c| c.instance.to_string()).collect();
    assert_eq!(
        keys,
        [
            "AfterDefence|player|MeleeUnarmedPlayer|-|main|1",
            "AfterDefenceEstimations|player|MeleeUnarmedPlayer|-|main|1",
        ]
    );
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

#[test]
fn perform_push_skip_ehp_drops_exactly_the_estimations_and_their_checkpoint() {
    let budget = &mut RequestBudget::default();
    let (_, main) = state(budget);
    let stages = stages(&STUBS);
    let mut steps = |options| {
        let mut schedule = Schedule::new();
        schedule
            .begin_pass(PassKind::Main, PassEnv::Main, budget)
            .unwrap();
        stages.push(&mut schedule, &main, options, budget).unwrap();
        schedule.end_pass(budget).unwrap();
        let steps = schedule.steps().iter().map(|step| format!("{step:?}"));
        steps.collect::<Vec<_>>()
    };
    let full = steps(PerformOptions::default());
    let skipped = steps(PerformOptions { skip_ehp: true });
    let estimations = STUBS[13..].iter().map(|stub| stub.id);
    let dropped: Vec<_> = (estimations
        .map(|id| format!("Run({id}|player|{DEFAULT_MAIN_SKILL}|-|main|1)")))
    .chain([format!(
        "Checkpoint(AfterDefenceEstimations|player|{DEFAULT_MAIN_SKILL}|-|main|1)"
    )])
    .collect();
    let (end, kept) = skipped.split_last().unwrap();
    assert_eq!(full, [kept, &dropped, std::slice::from_ref(end)].concat());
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

/// The stages the schedule runs in a pass of kind `pass` before the first step of `checkpoint`
/// there and after the previous checkpoint of that pass, each once, in the order they first run.
fn stages_before(schedule: &Schedule<'_>, pass: &str, checkpoint: &str) -> Vec<String> {
    let mut since: Vec<String> = Vec::new();
    let mut current = None;
    for step in schedule.steps() {
        match step {
            Step::PassBegin { kind, .. } => {
                current = Some(kind.name());
                since.clear();
            }
            Step::Run { id, .. } if !since.iter().any(|stage| stage == id.stage.name()) => {
                since.push(id.stage.name().to_owned());
            }
            Step::Checkpoint { instance }
                if instance.checkpoint.name() == checkpoint && current == Some(pass) =>
            {
                return since;
            }
            Step::Checkpoint { .. } => since.clear(),
            _ => {}
        }
    }
    panic!("no {checkpoint} step in {pass}")
}

/// The rows of the committed checkpoint map whose side of ours is in `pass`.
fn rows_in(pass: &str) -> Vec<Row> {
    let text = fs::read_to_string(root().join("tests/crosscheck/meta/checkpoint_map.toml"));
    let map = CheckpointMap::from_toml(&text.unwrap()).unwrap();
    let rows: Vec<Row> = (map.rows().iter())
        .filter(|row| row.ours.pass.as_str() == pass)
        .cloned()
        .collect();
    assert!(!rows.is_empty(), "no row in {pass}");
    rows
}

/// What production's run of a fixture gives the instance checks.
struct Production {
    /// Our instances.
    ours: Vec<Instance>,
    /// The stages before each row's checkpoint in its pass.
    stages: Vec<Vec<String>>,
    /// Whether the main skill is disabled.
    disabled: bool,
}

/// Production's run of fixture `id`, with the stages before the checkpoint of each of `rows`.
fn production(id: &str, rows: &[Row]) -> Production {
    let budget = &mut RequestBudget::default();
    let xml = fs::read(root().join(format!("tests/crosscheck/golden/L4/{id}/build.xml")));
    let build = Build::from_xml(&xml.unwrap(), &Limits::default(), budget).unwrap();
    let resolved = resolve(&build, &DATA, DATA.oracle(), budget).unwrap();
    let setups = Setups::new(resolved, budget).unwrap();
    let env = CalcEnv::new(&build, &DATA, setups.get(SetupKey::Main).unwrap());
    let pipeline = Pipeline::new(&build, &DATA, &setups, &env, DATA.oracle()).unwrap();
    let run = pipeline.run(budget).unwrap();
    let stages = (rows.iter())
        .map(|row| {
            stages_before(
                &run.schedule,
                row.ours.pass.as_str(),
                row.ours.point.as_str(),
            )
        })
        .collect();
    let state = run.envs.main();
    let main = state.main_skill(ActorRef::Player).unwrap().unwrap();
    let disabled = state.skill_calc(main).unwrap().flags.contains("disable");
    Production {
        ours: instances(run.captures.as_slice()),
        stages,
        disabled,
    }
}

#[test]
fn every_mapped_pob_instance_on_the_m1_and_pass_fixtures_has_our_instance_with_the_same_key() {
    let rows = rows_in("main");
    let want: Vec<Vec<String>> = (rows.iter())
        .map(|row| row.stages.iter().map(ToString::to_string).collect())
        .collect();
    let mut disabled_skills = 0;
    let mut diverging = Vec::new();
    for id in fixtures() {
        let Production {
            ours,
            stages,
            disabled,
        } = production(&id, &rows);
        for ((row, got), want) in rows.iter().zip(&stages).zip(&want) {
            let offence = row.ours.point.as_str() == "AfterOffence";
            if disabled && offence {
                assert_eq!(got, &["offence.skill_data"], "{id}");
            } else {
                assert_eq!(got, want, "{id}: stages before {}", row.ours.point);
            }
        }
        disabled_skills += usize::from(disabled);
        let trace = fs::read(root().join(format!("tests/crosscheck/golden/L4/{id}/trace.json")));
        let pob = parse_trace_captures(&trace.unwrap()).unwrap();
        for row in &rows {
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

/// The Full DPS pass on `pass-fulldps-two-skills-sorceress-l50`: PoB runs a round of Arc and
/// one of Spark with one rebuild between them, and every mapped instance of that pass is ours,
/// and every one of ours PoB's.
#[test]
fn every_mapped_pob_instance_of_the_two_skill_fixture_fulldps_pass_is_ours() {
    let id = "pass-fulldps-two-skills-sorceress-l50";
    let rows = rows_in("fulldps");
    let run = production(id, &rows);
    let trace = fs::read(root().join(format!("tests/crosscheck/golden/L4/{id}/trace.json")));
    let pob = parse_trace_captures(&trace.unwrap()).unwrap();
    for (row, got) in rows.iter().zip(&run.stages) {
        let want: Vec<String> = row.stages.iter().map(ToString::to_string).collect();
        assert_eq!(got, &want, "stages before {}", row.ours.point);
        let point = &row.pob.point;
        let count = if point.as_str() == "initEnv.exit" {
            1
        } else {
            2
        };
        for (from, from_side, to_side, to) in [
            (&pob, &row.pob, &row.ours, &run.ours),
            (&run.ours, &row.ours, &row.pob, &pob),
        ] {
            let (found, missing) = every_mapped(from, from_side, to_side, to);
            assert_eq!(found, count, "{id}: instances at {point}");
            if let Some(key) = missing.first() {
                panic!("{id}: no instance {key}");
            }
        }
    }
}
