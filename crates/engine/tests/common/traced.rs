//! The committed trace.v2 fixtures and the setup of their builds.

use std::fs;
use std::path::{Path, PathBuf};

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_crosscheck::attribution::parse_trace_captures;
use tc_crosscheck::injected::checkpoint_with;
use tc_engine::perform::PerformOptions;
use tc_engine::setup::{SetupKey, SetupStages, Setups, new_state, resolve};
use tc_engine::testkit::Checkpoint;
use tc_engine::{
    ActorRef, CalcEnv, EnvSetup, Envs, PassEnv, PassKind, Pipeline, Progress, Schedule,
};

use super::DATA;

/// The committed L4 golden directory.
pub fn golden() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4")
}

/// The trace.v2 fixtures, sorted.
pub fn traced_fixtures() -> Vec<String> {
    let mut ids: Vec<String> = fs::read_dir(golden())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let trace = fs::read_to_string(path.join("trace.json")).unwrap_or_default();
            trace.contains(r#""schema":"trace.v2""#)
        })
        .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
        .collect();
    ids.sort_unstable();
    ids
}

/// The saved build of fixture `id`.
pub fn fixture_xml(id: &str) -> String {
    fs::read_to_string(golden().join(id).join("build.xml")).unwrap()
}

/// The envs after running the setup schedule of the build `xml`, parsing mod lines with the
/// oracle.
pub fn run_setup_xml(xml: &str) -> Envs {
    let build = Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap();
    let setup = resolve(&build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap();
    let mut budget = RequestBudget::default();
    let setups = Setups::new(setup, &mut budget).unwrap();
    let stages = SetupStages::new(&build, &DATA, &setups, DATA.oracle());
    let schedule = stages.schedule(&mut budget).unwrap();
    let mut envs = Envs::new(new_state(&DATA, EnvSetup::MAIN, &mut budget).unwrap());
    schedule.run(&mut envs, &mut budget).unwrap();
    envs
}

/// The checkpoint of each main-pass `offence.entry` of the player in fixture `id`'s trace.
pub fn player_entries(id: &str) -> Vec<Checkpoint> {
    let bytes = fs::read(golden().join(id).join("trace.json")).unwrap();
    parse_trace_captures(&bytes)
        .unwrap()
        .into_iter()
        .filter(|instance| {
            let key = &instance.key;
            key.point.as_str() == "offence.entry"
                && key.actor.as_str() == "player"
                && key.pass.as_str() == "main"
        })
        .map(|instance| checkpoint_with(&bytes, &instance.key, &DATA).unwrap())
        .collect()
}

/// The envs after running the setup schedule and then the perform stages for the main skill
/// setup chose, on the build `xml`, parsing mod lines with the oracle.
pub fn run_perform_xml(xml: &str) -> Envs {
    let budget = &mut RequestBudget::default();
    let build = Build::from_xml(xml.as_bytes(), &Limits::default(), budget).unwrap();
    let setups = Setups::new(
        resolve(&build, &DATA, DATA.oracle(), budget).unwrap(),
        budget,
    );
    let setups = setups.unwrap();
    let env = CalcEnv::new(&build, &DATA, setups.get(SetupKey::Main).unwrap());
    let stages = SetupStages::new(&build, &DATA, &setups, DATA.oracle());
    let pipeline = Pipeline::new(&build, &DATA, &setups, &env, DATA.oracle()).unwrap();
    let perform = pipeline.perform();
    let mut envs = Envs::new(new_state(&DATA, EnvSetup::MAIN, budget).unwrap());
    let mut schedule = Schedule::new();
    let mut progress = Progress::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, budget)
        .unwrap();
    stages.push(&mut schedule, budget).unwrap();
    schedule
        .run_pending(&mut progress, &mut envs, budget)
        .unwrap();
    let main = envs.main().main_skill(ActorRef::Player);
    let main = main.unwrap().unwrap().clone();
    let options = PerformOptions::default();
    perform.push(&mut schedule, &main, options, budget).unwrap();
    schedule.end_pass(budget).unwrap();
    schedule
        .run_pending(&mut progress, &mut envs, budget)
        .unwrap();
    envs
}
