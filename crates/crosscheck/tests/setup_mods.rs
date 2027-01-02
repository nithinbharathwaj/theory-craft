//! The setup schedule against the loaded-build goldens: each fixture's ModDBs after setup must
//! match its `mods.json` byte for byte (design note 0003 §6).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_crosscheck::data::{load_dir, mod_source};
use tc_crosscheck::pin_divergences::PinDivergences;
use tc_crosscheck::setup_mods::{Difference, compare};
use tc_data::GameData;
use tc_engine::setup::{SetupKey, SetupStages, Setups, new_state, resolve};
use tc_engine::{ActorRef, Diagnostic, DiagnosticKind, EnvSetup, Envs};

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

/// The nodes each fixture's load prunes, as a set: PoB's order is not fixed where an
/// ascendancy node links to the main tree. Every other fixture prunes none. The goldens confirm
/// each: a pruned node's mods are absent from them, and every other node's are present.
const PRUNED: [(&str, &[u32]); 7] = [
    ("tree-orphan-notable-warrior-l50", &[55, 110]),
    ("tree-orphan-witch-l50", &[38646]),
    ("tree-weapon-set-orphan-witch-l50", &[30346]),
    ("tree-unlock-constraint-witch-l50", &[42078, 49356]),
    ("tree-weapon-set-second-prune-witch-l50", &[2254, 60685]),
    ("tree-variant-conflict-duelist-l50", &[9029, 52449]),
    ("tree-variant-override-hides-duelist-l50", &[52449]),
];

/// The variant requirement nodes each fixture's load deallocates, in PoB's order, which is
/// fixed: PoB visits its allocated nodes by integer key (`PassiveSpec.lua:1611-1615`).
const DEALLOCATED: [(&str, &[u32]); 2] = [
    ("tree-variant-conflict-duelist-l50", &[9029, 52449]),
    ("tree-variant-override-hides-duelist-l50", &[52449]),
];

/// The entry of `table` for fixture `id`, or nothing.
fn listed<T: Copy>(table: &[(&str, &'static [T])], id: &str) -> &'static [T] {
    table
        .iter()
        .find(|(fixture, _)| *fixture == id)
        .map_or(&[], |(_, entry)| entry)
}

/// Mechanics a fixture may report that change no setup mod: the skills stage sets only conditions
/// and multipliers, which `mods.json` does not hold, skill buffs leave the mod list, and flasks and
/// charms add no mods in setup, only multipliers and the effects `perform` applies.
const NOT_IN_SETUP_MODS: [&str; 3] = ["skills.item_granted", "items.flasks", "skills.buffs"];

/// The engine's and the golden's differences for fixture `id`, per actor.
fn differences(id: &str) -> Vec<(ActorRef, Difference)> {
    let fixture = repo().join("tests/crosscheck/golden/L4").join(id);
    let xml = fs::read(fixture.join("build.xml")).unwrap();
    let mut budget = RequestBudget::default();
    let build = Build::from_xml(&xml, &Limits::default(), &mut budget).unwrap();
    let setup = resolve(&build, &DATA, DATA.oracle(), &mut budget).unwrap();
    let setups = Setups::new(setup, &mut budget).unwrap();
    let stages = SetupStages::new(&build, &DATA, &setups, mod_source(&DATA));
    let schedule = stages.schedule(&mut budget).unwrap();
    let state = new_state(&DATA, EnvSetup::MAIN, &mut budget).unwrap();
    let mut envs = Envs::new(state);
    schedule.run(&mut envs, &mut budget).unwrap();
    let golden = canon::decode(&fs::read(fixture.join("mods.json")).unwrap()).unwrap();
    let state = envs.main();
    let mut pruned = BTreeSet::new();
    let mut unsupported = Vec::new();
    let mut reported = Vec::new();
    for diagnostic in state.diagnostics() {
        match &diagnostic.kind {
            DiagnosticKind::PrunedNodes { nodes } => pruned.extend(nodes.iter().copied()),
            DiagnosticKind::Unsupported { mechanic } if !NOT_IN_SETUP_MODS.contains(mechanic) => {
                unsupported.push(*mechanic);
            }
            DiagnosticKind::Unsupported { .. } => {}
            _ => reported.push(diagnostic),
        }
    }
    assert_eq!(reported, Vec::<&Diagnostic>::new(), "{id}");
    assert!(unsupported.is_empty(), "{id}: {unsupported:?}");
    let deallocated = listed(&DEALLOCATED, id);
    assert_eq!(
        setups
            .get(SetupKey::Main)
            .unwrap()
            .pruned()
            .get(..deallocated.len()),
        Some(deallocated),
        "{id}"
    );
    let want: BTreeSet<u32> = listed(&PRUNED, id).iter().copied().collect();
    assert_eq!(pruned, want, "{id}");
    let golden_text = String::from_utf8(fs::read(fixture.join("mods.json")).unwrap()).unwrap();
    for node in &pruned {
        let source = format!("\"Tree:{node}\"");
        assert!(!golden_text.contains(&source), "{id}: PoB kept {node}");
    }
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

/// The fixtures of slices `M1-17`, `M1-31` and `M2-30`, whose acceptance is these setup-mods
/// records.
fn slice_fixtures() -> Vec<String> {
    let slices = ["M1-17", "M1-31", "M2-30"].into_iter().flat_map(|name| {
        let path = repo().join(format!(
            "tests/crosscheck/fixtures-inventory/slices/{name}.toml"
        ));
        let slice: toml::Table = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        slice["fixtures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    });
    slices.chain(UNSLICED.map(str::to_owned)).collect()
}

const UNSLICED: [&str; 1] = ["tree-charms-shaman-l90"];

#[test]
fn setup_matches_every_slice_golden_byte_for_byte() {
    let fixtures = slice_fixtures();
    assert!(!fixtures.is_empty());
    let diverging = fixtures.iter().flat_map(|id| {
        differences(id)
            .into_iter()
            .map(move |(actor, difference)| match difference {
                Difference::Name { layer, name } => format!("{id} {} {layer} {name}", actor.name()),
                Difference::LayerCount { golden, engine } => {
                    format!("{id} {} layers golden={golden} ours={engine}", actor.name())
                }
            })
    });
    let known = PinDivergences::committed().unwrap();
    if let Err(drift) = known.check("setup.mods").unwrap().verify(diverging) {
        panic!("{drift}");
    }
}
