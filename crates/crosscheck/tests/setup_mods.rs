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
use tc_engine::{ActorRef, Envs};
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
    assert_eq!(state.diagnostics(), [], "{id}");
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

#[test]
fn setup_matches_the_empty_build_goldens_byte_for_byte() {
    let classes = [
        "druid",
        "huntress",
        "mercenary",
        "monk",
        "ranger",
        "sorceress",
        "warrior",
        "witch",
    ];
    let failed: Vec<_> = classes
        .iter()
        .flat_map(|class| [1, 50, 90].map(|level| format!("empty-{class}-l{level}")))
        .map(|id| (differences(&id), id))
        .filter(|(differences, _)| !differences.is_empty())
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn setup_matches_the_custom_mod_goldens_byte_for_byte() {
    let fixtures = [
        "armour-warrior-l90",
        "custom-attributes-huntress-l1",
        "custom-defences-monk-l50",
        "custom-mana-spirit-druid-l50",
        "es-witch-l50",
        "evasion-huntress-l90",
        "int-mana-sorceress-l50",
        "life-flat-warrior-l50",
        "life-inc-warrior-l50",
        "life-more-warrior-l50",
        "resist-chaos-monk-l90",
        "resist-elemental-ranger-l50",
        "resist-max-mercenary-l90",
        "resist-penalty-witch-l50",
        "str-life-mercenary-l50",
    ];
    let failed: Vec<_> = fixtures
        .iter()
        .map(|id| (differences(id), id))
        .filter(|(differences, _)| !differences.is_empty())
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn setup_matches_the_tree_goldens_byte_for_byte() {
    let fixtures = [
        "tree-armour-evasion-mercenary-l50",
        "tree-armour-warrior-l50",
        "tree-chaos-druid-l90",
        "tree-es-witch-l50",
        "tree-evasion-ranger-l50",
        "tree-life-witch-l90",
        "tree-resist-sorceress-l90",
    ];
    let failed: Vec<_> = fixtures
        .iter()
        .map(|id| (differences(id), id))
        .filter(|(differences, _)| !differences.is_empty())
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}
