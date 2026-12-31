//! Checkpoint instances: what `Schedule::run_captured` captures, and, for every row of
//! `meta/checkpoint_map.toml`, the match between PoB's capture instances on the M1 slice fixtures
//! and the instances of the M1 perform steps (docs/design/crosscheck.md §7.3).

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
use tc_engine::setup::{SetupKey, SetupStages, Setups, new_state, resolve};
use tc_engine::{
    ActorRef, CalcError, Capture, EnvSetup, Envs, FullDpsRounds, InvocationId, OutFamily, OutStat,
    PassEnv, PassKind, Passes, PerformCall, Schedule, Stage, StageCtx, StageId, State, Step,
    instances_json,
};
use tc_moddb::Precision;

use common::{DATA, WITCH, Xml};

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
const STUBS: [Stub; 18] = [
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
    stub("defence.damage_taken"),
    stub("defence.taken_from_hit"),
    stub("defence.stun"),
    stub("defence.ehp_pools"),
    stub("defence.hits_to_die"),
    stub("defence.maximum_hit"),
];

fn stages(stubs: &[Stub; 18]) -> PerformStages<'_> {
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
        estimations: EstimationStages {
            damage_taken: &stubs[12],
            taken_from_hit: &stubs[13],
            stun: &stubs[14],
            ehp_pools: &stubs[15],
            hits_to_die: &stubs[16],
            maximum_hit: &stubs[17],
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

fn captured(stubs: &[Stub; 18], budget: &mut RequestBudget) -> Result<Vec<Capture>, CalcError> {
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
    let estimations = STUBS[12..].iter().map(|stub| stub.id);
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

/// The fixtures of the M1 slices, each checked to have no skill, so that PoB's main skill is
/// the default one; a fixture whose tree grants a skill, which PoB makes the main skill, is
/// left out.
fn m1_fixtures() -> BTreeSet<String> {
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
    fixtures.retain(|id| {
        let fixture = read_toml(&format!("tests/crosscheck/fixtures/L4/{id}.toml"));
        let skills = fixture.get("skills").and_then(toml::Value::as_array);
        assert!(skills.is_none_or(Vec::is_empty), "{id} has a skill");
        let mechanics = fixture.get("mechanics").and_then(toml::Value::as_array);
        let granted = toml::Value::from("tree.granted_skills");
        !mechanics.is_some_and(|mechanics| mechanics.contains(&granted))
    });
    assert!(fixtures.len() >= 20, "{} M1 fixtures", fixtures.len());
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
/// checkpoint of the same pass.
fn stages_before(schedule: &Schedule<'_>, checkpoint: &str) -> Vec<String> {
    let mut since = Vec::new();
    for step in schedule.steps() {
        match step {
            Step::Run { id, .. } => since.push(id.stage.name().to_owned()),
            Step::Checkpoint { instance } if instance.checkpoint.name() == checkpoint => {
                return since;
            }
            Step::Checkpoint { .. } | Step::PassBegin { .. } => since.clear(),
            _ => {}
        }
    }
    panic!("no {checkpoint} step")
}

/// The M1 main pass as one request builds it: the setup steps of `setup`, then the perform steps
/// of `stages`.
fn m1_schedule<'s>(
    setup: &'s SetupStages<'s>,
    stages: &PerformStages<'s>,
    main: &tc_engine::SkillRef,
    budget: &mut RequestBudget,
) -> Schedule<'s> {
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, budget)
        .unwrap();
    setup.push(&mut schedule, budget).unwrap();
    stages
        .push(&mut schedule, main, PerformOptions::default(), budget)
        .unwrap();
    schedule.end_pass(budget).unwrap();
    schedule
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

#[test]
fn every_mapped_pob_instance_on_the_m1_fixtures_has_our_instance_with_the_same_key() {
    let rows = rows_in("main");
    let budget = &mut RequestBudget::default();
    let build = Xml {
        spec: &format!(r#"{WITCH} nodes="""#),
        ..Xml::default()
    }
    .build();
    let resolved = resolve(&build, &DATA, DATA.oracle(), budget).unwrap();
    let setups = Setups::new(resolved, budget).unwrap();
    let setup = SetupStages::new(&build, &DATA, &setups, DATA.oracle());
    let mut state = new_state(&DATA, EnvSetup::MAIN, budget).unwrap();
    let id = tc_engine::SkillId::new(DEFAULT_MAIN_SKILL).unwrap();
    let main = state.add_skill(ActorRef::Player, id, budget).unwrap();
    let stages = stages(&STUBS);
    let schedule = m1_schedule(&setup, &stages, &main, budget);
    let mut budget = RequestBudget::default();
    let captures = schedule
        .run_captured(&mut Envs::new(state), &mut budget)
        .unwrap();
    let ours = instances(captures.as_slice());
    for Row {
        ours: side, stages, ..
    } in &rows
    {
        let stages: Vec<String> = stages.iter().map(ToString::to_string).collect();
        assert_eq!(stages_before(&schedule, side.point.as_str()), stages);
    }
    let mut diverging = Vec::new();
    for id in m1_fixtures() {
        let trace = fs::read(root().join(format!("tests/crosscheck/golden/L4/{id}/trace.json")));
        let pob = parse_trace_captures(&trace.unwrap()).unwrap();
        for row in &rows {
            let (matched, ours_missing) = every_mapped(&pob, &row.pob, &row.ours, &ours);
            assert!(matched > 0, "{id}: no PoB instance at {}", row.pob.point);
            let (_, pob_missing) = every_mapped(&ours, &row.ours, &row.pob, &pob);
            let missing = ours_missing.iter().chain(&pob_missing);
            diverging.extend(missing.map(|key| format!("{id} no instance {key}")));
        }
    }
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    if let Err(drift) = known.check("instances.m1").unwrap().verify(diverging) {
        panic!("{drift}");
    }
}

/// The main and Full DPS passes on `pass-fulldps-two-skills-sorceress-l50`, the perform stages
/// stubbed: PoB runs Arc in the main pass, then a round of Arc and one of Spark with one rebuild
/// between them, and every mapped instance of those passes is ours, and every one of ours PoB's.
#[test]
fn every_mapped_pob_instance_of_the_two_skill_fixture_main_and_fulldps_passes_is_ours() {
    let budget = &mut RequestBudget::default();
    let id = "pass-fulldps-two-skills-sorceress-l50";
    let xml = fs::read(root().join(format!("tests/crosscheck/golden/L4/{id}/build.xml")));
    let build = Build::from_xml(&xml.unwrap(), &Limits::default(), budget).unwrap();
    let resolved = resolve(&build, &DATA, DATA.oracle(), budget).unwrap();
    let main_skill = &resolved.skills().main_skill().unwrap().skill.id;
    let main_skill = tc_engine::SkillId::new(main_skill).unwrap();
    let setups = Setups::new(resolved, budget).unwrap();
    let setup = SetupStages::new(&build, &DATA, &setups, DATA.oracle());
    let mut state = new_state(&DATA, EnvSetup::MAIN, budget).unwrap();
    let main = state
        .add_skill(ActorRef::Player, main_skill, budget)
        .unwrap();
    let stages = stages(&STUBS);
    let mut passes = Passes::new(Envs::new(state));
    let push_setup = |schedule: &mut _, budget: &mut _| setup.push(schedule, budget);
    (passes.open(PassKind::Main, PassEnv::Main, push_setup, budget)).unwrap();
    let call = |skip_ehp| PerformCall::new(stages, PerformOptions { skip_ehp });
    call(false).run(&mut passes, &main, budget).unwrap();
    let skills = setups.get(SetupKey::Main).unwrap().skills();
    let rounds = FullDpsRounds::new(&setup, skills, call(true));
    assert_eq!(rounds.run(&mut passes, &DATA, budget).unwrap().len(), 2);
    passes.close(budget).unwrap();
    let run = passes.finish(budget).unwrap();
    let ours = instances(run.captures.as_slice());
    let trace = fs::read(root().join(format!("tests/crosscheck/golden/L4/{id}/trace.json")));
    let pob = parse_trace_captures(&trace.unwrap()).unwrap();
    for (pass, count) in [("main", 1), ("fulldps", 2)] {
        for row in rows_in(pass) {
            let stages: Vec<String> = row.stages.iter().map(ToString::to_string).collect();
            assert_eq!(
                stages_before(&run.schedule, row.ours.point.as_str()),
                stages
            );
            let point = &row.pob.point;
            let want = if point.as_str() == "initEnv.exit" {
                1
            } else {
                count
            };
            for (from, from_side, to_side, to) in [
                (&pob, &row.pob, &row.ours, &ours),
                (&ours, &row.ours, &row.pob, &pob),
            ] {
                let (found, missing) = every_mapped(from, from_side, to_side, to);
                assert_eq!(found, want, "{id}: instances at {point}");
                if let Some(key) = missing.first() {
                    panic!("{id}: no instance {key}");
                }
            }
        }
    }
}
