//! The setup schedule against the loaded-build goldens: each fixture's ModDBs after setup must
//! match its `mods.json` byte for byte (design note 0003 §6).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_crosscheck::data::{load_dir, mod_source};
use tc_crosscheck::setup_mods::{Difference, compare};
use tc_data::GameData;
use tc_engine::setup::{SetupStages, new_state, resolve};
use tc_engine::{ActorRef, Diagnostic, DiagnosticKind, Envs};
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

/// The engine's and the golden's differences for fixture `id`, per actor.
fn differences(id: &str) -> Vec<(ActorRef, Difference)> {
    let fixture = repo().join("tests/crosscheck/golden/L4").join(id);
    let xml = fs::read(fixture.join("build.xml")).unwrap();
    let build = Build::from_xml(&xml, &Limits::default()).unwrap();
    let mut budget = RequestBudget::default();
    let setup = resolve(&build, &DATA, &mut budget).unwrap();
    let stages = SetupStages::new(&build, &DATA, &setup, mod_source(&DATA));
    let schedule = stages.schedule(&mut budget).unwrap();
    let state = new_state(Precision::new(2).unwrap(), &mut budget).unwrap();
    let mut envs = Envs::new(state);
    schedule.run(&mut envs, &mut budget).unwrap();
    let golden = canon::decode(&fs::read(fixture.join("mods.json")).unwrap()).unwrap();
    let state = envs.get(tc_engine::PassEnv::Main);
    let reported: Vec<_> = state
        .diagnostics()
        .iter()
        .filter(|diagnostic| !matches!(diagnostic.kind, DiagnosticKind::PrunedNodes { .. }))
        .collect();
    assert_eq!(reported, Vec::<&Diagnostic>::new(), "{id}");
    [ActorRef::Player, ActorRef::Enemy]
        .into_iter()
        .flat_map(|actor| {
            let golden = actor_entry(&golden, actor.name());
            let engine = state.mods_snapshot(actor).unwrap();
            compare(golden, &engine)
                .unwrap()
                .into_iter()
                .map(move |difference| (actor, difference))
        })
        .collect()
}

fn actor_entry<'g>(golden: &'g CanonValue, actor: &str) -> &'g CanonValue {
    let field = |value: &'g CanonValue, key: &str| match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.to_owned())).unwrap(),
        other => panic!("{other:?}"),
    };
    field(field(golden, "actors"), actor)
}

/// The fixtures of slice `M1-17`, whose acceptance is these setup-mods records.
fn slice_fixtures() -> Vec<String> {
    let path = repo().join("tests/crosscheck/fixtures-inventory/slices/M1-17.toml");
    let slice: toml::Table = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    slice["fixtures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn setup_matches_every_slice_golden_byte_for_byte() {
    let fixtures = slice_fixtures();
    assert!(!fixtures.is_empty());
    let failed: Vec<_> = fixtures
        .iter()
        .map(|id| (differences(id), id))
        .filter(|(differences, _)| !differences.is_empty())
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}
