//! The conditions the attribute stage sets from the player's equipped items, against the
//! player's conditions in PoB's first `offence.entry` capture of every L4 fixture whose trace
//! holds captured state.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::model::VarId;
use tc_crosscheck::attribution::parse_trace_captures;
use tc_crosscheck::data::{load_dir, mod_source};
use tc_crosscheck::injected::checkpoint;
use tc_data::GameData;
use tc_engine::perform::{
    ArmourItems, Attributes, BaseDefences, Block, Charges, KeystoneMerge, Keystones, MiscBuffs,
    Mitigation, PerformStages, Pools, Resistances,
};
use tc_engine::{
    ActorRef, CalcError, InvocationId, OutFamily, Stage, StageCtx, StageId, calculate_with,
};

const NAMES: [&str; 32] = [
    "OffHandIsEmpty",
    "Unarmed",
    "Unencumbered",
    "DualWielding",
    "DualWieldingClaws",
    "DualWieldingDaggers",
    "WieldingDifferentWeaponTypes",
    "UsingShield",
    "UsingFocus",
    "UsingMartialWeapon",
    "UsingMeleeWeapon",
    "UsingOneHandedWeapon",
    "UsingTwoHandedWeapon",
    "UsingHelmet",
    "UsingBody Armour",
    "UsingGloves",
    "UsingBoots",
    "UsingAxe",
    "UsingBow",
    "UsingClaw",
    "UsingCrossbow",
    "UsingDagger",
    "UsingFishing",
    "UsingFlail",
    "UsingMace",
    "UsingQuarterstaff",
    "UsingSpear",
    "UsingStaff",
    "UsingSword",
    "UsingTalisman",
    "UsingTrap",
    "UsingWand",
];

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

/// The attribute stage, keeping which of [`NAMES`] the player holds after each run.
struct Probe {
    attributes: Attributes<'static>,
    held: Mutex<Vec<&'static str>>,
}

impl Stage for Probe {
    fn id(&self) -> StageId {
        self.attributes.id()
    }

    fn writes(&self) -> &'static [OutFamily] {
        self.attributes.writes()
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        self.attributes.run(ctx, invocation)?;
        let state = ctx.state();
        let player = ActorRef::Player;
        let held = NAMES
            .into_iter()
            .filter(|name| state.condition(player, &VarId::from_pob(name)).unwrap());
        *self.held.lock().unwrap() = held.collect();
        Ok(())
    }
}

/// Which of [`NAMES`] our player holds after the attribute stage on fixture `id`.
fn ours(id: &str) -> Vec<&'static str> {
    let xml = fs::read(repo().join(format!("tests/crosscheck/golden/L4/{id}/build.xml"))).unwrap();
    let budget = &mut RequestBudget::default();
    let build = Build::from_xml(&xml, &Limits::default(), budget).unwrap();
    let source = mod_source(&DATA);
    let probe = Probe {
        attributes: Attributes::new(&DATA),
        held: Mutex::default(),
    };
    let keystones = Keystones::new(&DATA, source, KeystoneMerge::Start);
    let after_buffs = Keystones::new(&DATA, source, KeystoneMerge::AfterBuffs);
    let (pools, resistances) = (Pools::new(&DATA), Resistances::new(&DATA));
    let (charges, misc_buffs, base_defences) =
        (Charges::new(), MiscBuffs::new(), BaseDefences::new());
    let (block, mitigation) = (Block::new(&DATA), Mitigation::new(&DATA));
    let perform = PerformStages {
        keystones: &keystones,
        attributes: &probe,
        keystones_after_buffs: &after_buffs,
        charges: &charges,
        misc_buffs: &misc_buffs,
        armour_items: &ArmourItems,
        pools: &pools,
        resistances: &resistances,
        block: &block,
        base_defences: &base_defences,
        mitigation: &mitigation,
    };
    calculate_with(&build, &DATA, source, perform, budget).unwrap();
    probe.held.into_inner().unwrap()
}

/// Which of [`NAMES`] PoB's player holds at fixture `id`'s first main-pass `offence.entry`
/// capture, if its trace captures state.
fn pobs(id: &str) -> Option<Vec<&'static str>> {
    let bytes =
        fs::read(repo().join(format!("tests/crosscheck/golden/L4/{id}/trace.json"))).unwrap();
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    if doc["schema"] != "trace.v2" {
        return None;
    }
    let captures = parse_trace_captures(&bytes).unwrap();
    let key = captures
        .into_iter()
        .map(|instance| instance.key)
        .find(|key| {
            key.point.as_str() == "offence.entry"
                && key.actor.as_str() == "player"
                && key.pass.as_str() == "main"
        })?;
    let state = checkpoint(&bytes, &key).unwrap();
    let player = state
        .actors
        .iter()
        .find(|actor| actor.actor == ActorRef::Player);
    let conditions = &player.unwrap().layers[0].conditions;
    let held = NAMES.into_iter().filter(|name| {
        conditions
            .iter()
            .any(|(var, held)| *held && *var == VarId::from_pob(name))
    });
    Some(held.collect())
}

#[test]
fn loadout_conditions_match_pobs_on_every_fixture_with_captured_state() {
    let mut ids: Vec<String> = fs::read_dir(repo().join("tests/crosscheck/golden/L4"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    ids.sort();
    let mut compared = Vec::new();
    let mut failures = Vec::new();
    for id in &ids {
        let Some(want) = pobs(id) else { continue };
        let got = ours(id);
        if got != want {
            failures.push(format!("{id}: ours {got:?}, PoB {want:?}"));
        }
        compared.push((id.as_str(), want));
    }
    assert!(failures.is_empty(), "{failures:#?}");
    let seen = |name: &str| compared.iter().any(|(_, held)| held.contains(&name));
    for name in [
        "DualWielding",
        "Unencumbered",
        "UsingAxe",
        "UsingBody Armour",
        "UsingBoots",
        "UsingBow",
        "UsingClaw",
        "UsingDagger",
        "UsingFocus",
        "UsingGloves",
        "UsingHelmet",
        "UsingMace",
        "UsingQuarterstaff",
        "UsingShield",
        "UsingSword",
        "UsingTalisman",
        "WieldingDifferentWeaponTypes",
    ] {
        assert!(seen(name), "no fixture holds {name}: {compared:?}");
    }
}
