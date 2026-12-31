//! The M1 schedule against the slice goldens: setup, the perform stages that have landed (stubs
//! for the rest) and the projection, run on each fixture of a slice, whose player output must
//! match the golden's on every slice key, byte for byte, with no diagnostic.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{self, CanonValue};
use tc_crosscheck::compare::{Applicable, ClosedPrefixes, Scope, Verdict, compare};
use tc_crosscheck::data::{load_dir, mod_source};
use tc_crosscheck::pin_divergences::PinDivergences;
use tc_crosscheck::tolerance::{Level, Tolerance};
use tc_data::GameData;
use tc_engine::CheckpointId;
use tc_engine::perform::{
    AFTER_DEFENCE, AFTER_DEFENCE_ESTIMATIONS, ArmourItems, Attributes, BaseDefences, Block,
    Charges, DamageTaken, EhpPools, EstimationStages, HitAvoidance, HitsToDie, KeystoneMerge,
    Keystones, MaximumHit, MiscBuffs, Mitigation, PerformStages, Pools, Resistances, Stun,
    TakenFromHit,
};
use tc_engine::{
    ActorRef, CalcError, Calculation, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
    calculate_with,
};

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

/// A perform stage that has not landed: it writes nothing.
struct Stub(&'static str);

impl Stage for Stub {
    fn id(&self) -> StageId {
        StageId::new(self.0)
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, _: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        Ok(())
    }
}

/// Runs the M1 main pass on fixture `id`'s committed `build.xml`: setup, then `stages`.
fn run(id: &str, stages: impl FnOnce(&'static GameData) -> [Box<dyn Stage>; 14]) -> Calculation {
    let fixture = repo().join("tests/crosscheck/golden/L4").join(id);
    let xml = fs::read(fixture.join("build.xml")).unwrap();
    let budget = &mut RequestBudget::default();
    let build = Build::from_xml(&xml, &Limits::default(), budget).unwrap();
    let [
        attributes,
        armour_items,
        pools,
        resistances,
        block,
        base_defences,
        hit_avoidance,
        mitigation,
        damage_taken,
        taken_from_hit,
        stun,
        ehp_pools,
        hits_to_die,
        maximum_hit,
    ] = stages(&DATA);
    let keystones = Keystones::new(&DATA, mod_source(&DATA), KeystoneMerge::Start);
    let after_buffs = Keystones::new(&DATA, mod_source(&DATA), KeystoneMerge::AfterBuffs);
    let (charges, misc_buffs) = (Charges::new(), MiscBuffs::new());
    let perform = PerformStages {
        keystones: &keystones,
        attributes: attributes.as_ref(),
        keystones_after_buffs: &after_buffs,
        charges: &charges,
        misc_buffs: &misc_buffs,
        armour_items: armour_items.as_ref(),
        pools: pools.as_ref(),
        resistances: resistances.as_ref(),
        block: block.as_ref(),
        base_defences: base_defences.as_ref(),
        hit_avoidance: hit_avoidance.as_ref(),
        mitigation: mitigation.as_ref(),
        speed: &Stub("defence.speed"),
        estimations: EstimationStages {
            damage_taken: damage_taken.as_ref(),
            taken_from_hit: taken_from_hit.as_ref(),
            stun: stun.as_ref(),
            ehp_pools: ehp_pools.as_ref(),
            hits_to_die: hits_to_die.as_ref(),
            maximum_hit: maximum_hit.as_ref(),
        },
    };
    calculate_with(&build, &DATA, mod_source(&DATA), perform, budget).unwrap()
}

/// The player's output at checkpoint `checkpoint` of `run`.
fn captured(run: &Calculation, checkpoint: CheckpointId) -> &CanonValue {
    let capture = run.captures().iter().find(|capture| {
        capture.instance.checkpoint == checkpoint && capture.instance.actor == ActorRef::Player
    });
    &capture.unwrap().output
}

/// A slice's fixtures, and its assertions with every present key compared exactly.
struct Slice {
    name: String,
    fixtures: Vec<String>,
    applicable: Applicable,
}

fn strs(list: &[String]) -> Vec<&str> {
    list.iter().map(String::as_str).collect()
}

fn slice(name: &str) -> Slice {
    let path = repo().join(format!(
        "tests/crosscheck/fixtures-inventory/slices/{name}.toml"
    ));
    let slice: toml::Table = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let list = |field: &str| -> Vec<String> {
        slice[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect()
    };
    let mut exact = list("keys");
    exact.extend(list("exact_keys"));
    let absent = list("absent_keys");
    let applicable = Applicable::new(&[], &strs(&exact), &strs(&absent)).unwrap();
    Slice {
        name: name.to_owned(),
        fixtures: list("fixtures"),
        applicable,
    }
}

/// The golden's player output of fixture `id`, as a table.
fn golden_output(id: &str) -> CanonValue {
    let path = repo().join(format!("tests/crosscheck/golden/L4/{id}/golden.json"));
    let golden: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let output = serde_json::to_vec(&golden["actors"]["player"]["output"]).unwrap();
    canon::decode_flat(&output).unwrap()
}

/// PoB's player output at fixture `id`'s `point` capture of the main pass, as a table.
fn pob_capture(id: &str, point: &str) -> CanonValue {
    let path = repo().join(format!("tests/crosscheck/golden/L4/{id}/trace.json"));
    let trace: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let captures = trace["captures"].as_array().unwrap();
    let exits: Vec<&serde_json::Value> = captures
        .iter()
        .filter(|c| c["point"] == point && c["actor"] == "player" && c["pass"] == "main")
        .collect();
    let [exit] = exits.as_slice() else {
        panic!("{id}: {} {point} captures", exits.len());
    };
    assert_eq!(exit["occurrence"], 1, "{id}");
    canon::decode_flat(&serde_json::to_vec(&exit["output"]).unwrap()).unwrap()
}

/// PoB's `defence.exit` capture of fixture `id`, which the checkpoint map maps to
/// `AfterDefence`.
fn pob_defence_exit(id: &str) -> CanonValue {
    pob_capture(id, "defence.exit")
}

/// PoB's `buildDefenceEstimations.exit` capture of fixture `id`, which the checkpoint map maps to
/// `AfterDefenceEstimations`.
fn pob_estimations_exit(id: &str) -> CanonValue {
    pob_capture(id, "buildDefenceEstimations.exit")
}

/// Whether a fixture's diagnostics fail its slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Diagnostics {
    Fail,
    /// The slice's records are its keys alone, as the L4 oracle run scores them: the gear
    /// fixtures report the item mechanics no M2-31 key depends on.
    Ignore,
}

const FIRST_ESTIMATION: usize = 8;

/// Every failed assertion and every diagnostic of slice `name`'s fixtures, run with `stages`.
fn slice_failures(
    name: &str,
    stages: impl Fn(&'static GameData) -> [Box<dyn Stage>; 14],
) -> Vec<String> {
    failures_against(name, stages, golden_output, Diagnostics::Fail)
}

/// As [`slice_failures`], comparing with `expected`'s output of each fixture.
fn failures_against(
    name: &str,
    stages: impl Fn(&'static GameData) -> [Box<dyn Stage>; 14],
    expected: impl Fn(&str) -> CanonValue,
    diagnostics: Diagnostics,
) -> Vec<String> {
    failures_at(name, AFTER_DEFENCE, stages, expected, diagnostics)
}

/// As [`failures_against`], comparing our capture at `checkpoint`.
fn failures_at(
    name: &str,
    checkpoint: CheckpointId,
    stages: impl Fn(&'static GameData) -> [Box<dyn Stage>; 14],
    expected: impl Fn(&str) -> CanonValue,
    diagnostics: Diagnostics,
) -> Vec<String> {
    let slice = slice(name);
    assert!(!slice.fixtures.is_empty(), "{name} has no fixtures");
    failures_on(&slice, checkpoint, stages, expected, diagnostics)
}

fn failures_on(
    slice: &Slice,
    checkpoint: CheckpointId,
    stages: impl Fn(&'static GameData) -> [Box<dyn Stage>; 14],
    expected: impl Fn(&str) -> CanonValue,
    diagnostics: Diagnostics,
) -> Vec<String> {
    let tolerance =
        Tolerance::from_toml("schema = \"tolerance.v1\"\n[default]\nulps = 0\n").unwrap();
    let closed = ClosedPrefixes::new(&[]).unwrap();
    let scope = Scope {
        level: Level::L4,
        applicable: &slice.applicable,
        closed: &closed,
    };
    let later: Vec<StageId> = if checkpoint == AFTER_DEFENCE {
        stages(&DATA)[FIRST_ESTIMATION..]
            .iter()
            .map(|stage| stage.id())
            .collect()
    } else {
        Vec::new()
    };
    let mut failures = Vec::new();
    for id in &slice.fixtures {
        let run = run(id, &stages);
        let golden = expected(id);
        let actual = canon::flatten(captured(&run, checkpoint)).unwrap();
        let comparison = compare(
            &tolerance,
            &scope,
            &canon::flatten(&golden).unwrap(),
            &actual,
        )
        .unwrap();
        failures.extend(
            comparison
                .gate
                .iter()
                .filter(|(_, verdict)| **verdict != Verdict::Pass)
                .map(|(path, verdict)| format!("{id} {} {path:?}: {verdict:?}", slice.name)),
        );
        if diagnostics == Diagnostics::Fail {
            let reported = run.diagnostics().iter();
            let before = reported.filter(|d| !later.contains(&d.invocation.stage));
            failures.extend(before.map(|d| format!("{id} {}: {d:?}", slice.name)));
        }
    }
    failures
}

/// The M1-18 stages: the attribute stage, and stubs for the pools, resistances and base
/// defences.
fn m1_18(data: &'static GameData) -> [Box<dyn Stage>; 14] {
    [
        Box::new(Attributes::new(data)),
        Box::new(Stub("defence.armour_items")),
        Box::new(Stub("defence.pools")),
        Box::new(Stub("defence.resists")),
        Box::new(Stub("defence.block")),
        Box::new(Stub("defence.base_defences")),
        Box::new(Stub("defence.hit_avoidance")),
        Box::new(Stub("defence.mitigation")),
        Box::new(Stub("defence.damage_taken")),
        Box::new(Stub("defence.taken_from_hit")),
        Box::new(Stub("defence.stun")),
        Box::new(Stub("defence.ehp_pools")),
        Box::new(Stub("defence.hits_to_die")),
        Box::new(Stub("defence.maximum_hit")),
    ]
}

#[test]
fn slice_m1_18_attribute_keys_match_every_golden_byte_for_byte() {
    let failures = slice_failures("M1-18", m1_18);
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The M1-19 stages: the attribute and pool stages, and stubs for the resistances and base
/// defences.
fn m1_19(data: &'static GameData) -> [Box<dyn Stage>; 14] {
    [
        Box::new(Attributes::new(data)),
        Box::new(Stub("defence.armour_items")),
        Box::new(Pools::new(data)),
        Box::new(Stub("defence.resists")),
        Box::new(Stub("defence.block")),
        Box::new(Stub("defence.base_defences")),
        Box::new(Stub("defence.hit_avoidance")),
        Box::new(Stub("defence.mitigation")),
        Box::new(Stub("defence.damage_taken")),
        Box::new(Stub("defence.taken_from_hit")),
        Box::new(Stub("defence.stun")),
        Box::new(Stub("defence.ehp_pools")),
        Box::new(Stub("defence.hits_to_die")),
        Box::new(Stub("defence.maximum_hit")),
    ]
}

#[test]
fn slice_m1_19_pool_keys_match_every_golden_byte_for_byte() {
    let failures = slice_failures("M1-19", m1_19);
    let known = PinDivergences::committed().unwrap();
    if let Err(drift) = known.check("m1.pools").unwrap().verify(failures) {
        panic!("{drift}");
    }
}

/// The M1 perform stages: attributes, pools, resistances and base defences, and the defence
/// estimations.
fn m1_20(data: &'static GameData) -> [Box<dyn Stage>; 14] {
    [
        Box::new(Attributes::new(data)),
        Box::new(ArmourItems),
        Box::new(Pools::new(data)),
        Box::new(Resistances::new(data)),
        Box::new(Block::new(data)),
        Box::new(BaseDefences::new()),
        Box::new(HitAvoidance::new(data)),
        Box::new(Mitigation::new(data)),
        Box::new(DamageTaken::new(data)),
        Box::new(TakenFromHit::new(data)),
        Box::new(Stun::new(data)),
        Box::new(EhpPools::new()),
        Box::new(HitsToDie::new(data)),
        Box::new(MaximumHit::new(data)),
    ]
}

#[test]
fn slice_m1_20_resistance_and_defence_keys_match_every_golden_byte_for_byte() {
    for name in ["M1-20", "M1-20-armour-defense", "M1-20-no-armour-defense"] {
        let failures = slice_failures(name, m1_20);
        assert!(failures.is_empty(), "{name}: {failures:#?}");
    }
}

#[test]
fn after_defence_instance_matches_pob_defence_exit_on_every_m1_perform_key() {
    let failures = [
        "M1-18",
        "M1-19",
        "M1-20",
        "M1-20-armour-defense",
        "M1-20-no-armour-defense",
    ]
    .into_iter()
    .flat_map(|name| failures_against(name, m1_20, pob_defence_exit, Diagnostics::Fail));
    let known = PinDivergences::committed().unwrap();
    if let Err(drift) = known.check("m1.defence_exit").unwrap().verify(failures) {
        panic!("{drift}");
    }
}

/// Slice M2-31 and its armour-item slices, one per defence and slot a fixture has.
const M2_31: [&str; 12] = [
    "M2-31",
    "M2-31-armour-on-gloves",
    "M2-31-armour-on-body-armour",
    "M2-31-armour-on-off-hand",
    "M2-31-evasion-on-gloves",
    "M2-31-evasion-on-boots",
    "M2-31-evasion-on-body-armour",
    "M2-31-energy-shield-on-helmet",
    "M2-31-energy-shield-on-gloves",
    "M2-31-energy-shield-on-body-armour",
    "M2-31-ward-on-gloves",
    "M2-31-ward-on-body-armour",
];

#[test]
fn slice_m2_31_gear_defence_keys_match_every_golden_byte_for_byte() {
    for name in M2_31 {
        let failures = failures_against(name, m1_20, golden_output, Diagnostics::Ignore);
        assert!(failures.is_empty(), "{name}: {failures:#?}");
    }
}

#[test]
fn after_defence_instance_matches_pob_defence_exit_on_every_m2_31_key() {
    for name in M2_31 {
        let failures = failures_against(name, m1_20, pob_defence_exit, Diagnostics::Ignore);
        assert!(failures.is_empty(), "{name}: {failures:#?}");
    }
}

#[test]
fn charge_warcry_and_misc_buff_keys_match_every_m1_golden_byte_for_byte() {
    let keys = |families: &[OutFamily]| -> Vec<String> {
        (OutStat::ALL.iter())
            .filter(|stat| families.contains(&stat.family()))
            .map(|stat| format!("/{}", stat.pob_name()))
            .collect()
    };
    let present = keys(&[OutFamily::Charges, OutFamily::Warcry]);
    let absent = keys(&[OutFamily::MiscBuffs]);
    let applicable = Applicable::new(&[], &strs(&present), &strs(&absent)).unwrap();
    let mut fixtures: Vec<String> = ["M1-18", "M1-19", "M1-20"]
        .into_iter()
        .flat_map(|name| slice(name).fixtures)
        .collect();
    fixtures.sort();
    fixtures.dedup();
    let perform = Slice {
        name: "M1 perform".to_owned(),
        fixtures,
        applicable,
    };
    let failures = failures_on(
        &perform,
        AFTER_DEFENCE,
        m1_20,
        golden_output,
        Diagnostics::Fail,
    );
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn slice_m5_06_block_avoidance_and_mitigation_keys_match_every_golden_and_pob_defence_exit() {
    let expected: [fn(&str) -> CanonValue; 2] = [golden_output, pob_defence_exit];
    for name in ["M5-06", "M5-06-hit-avoidance"] {
        for expected in expected {
            let failures = failures_against(name, m1_20, expected, Diagnostics::Ignore);
            assert!(failures.is_empty(), "{name}: {failures:#?}");
        }
    }
}

#[test]
fn slice_m5_07_damage_taken_keys_match_every_golden_and_pob_estimations_exit() {
    let expected: [fn(&str) -> CanonValue; 2] = [golden_output, pob_estimations_exit];
    for expected in expected {
        let estimations = AFTER_DEFENCE_ESTIMATIONS;
        let failures = failures_at("M5-07", estimations, m1_20, expected, Diagnostics::Ignore);
        assert!(failures.is_empty(), "{failures:#?}");
    }
}

#[test]
fn slice_m5_08_estimation_keys_match_every_golden_and_pob_estimations_exit() {
    let expected: [fn(&str) -> CanonValue; 2] = [golden_output, pob_estimations_exit];
    for (name, expected) in ["M5-08", "M5-08-life-loss"]
        .into_iter()
        .flat_map(|name| expected.map(|expected| (name, expected)))
    {
        let estimations = AFTER_DEFENCE_ESTIMATIONS;
        let failures = failures_at(name, estimations, m1_20, expected, Diagnostics::Ignore);
        assert!(failures.is_empty(), "{name}: {failures:#?}");
    }
}
