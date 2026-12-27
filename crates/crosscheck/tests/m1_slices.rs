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
use tc_crosscheck::tolerance::{Level, Tolerance};
use tc_data::GameData;
use tc_engine::perform::{
    AFTER_DEFENCE, Attributes, BaseDefences, Charges, KeystoneMerge, Keystones, MiscBuffs,
    PerformStages, Pools, Resistances,
};
use tc_engine::{
    ActorRef, CalcError, Calculation, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage,
    StageCtx, StageId, calculate_with,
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
fn run(id: &str, stages: impl FnOnce(&'static GameData) -> [Box<dyn Stage>; 4]) -> Calculation {
    let fixture = repo().join("tests/crosscheck/golden/L4").join(id);
    let xml = fs::read(fixture.join("build.xml")).unwrap();
    let budget = &mut RequestBudget::default();
    let build = Build::from_xml(&xml, &Limits::default(), budget).unwrap();
    let [attributes, pools, resistances, base_defences] = stages(&DATA);
    let keystones = Keystones::new(&DATA, mod_source(&DATA), KeystoneMerge::Start);
    let after_buffs = Keystones::new(&DATA, mod_source(&DATA), KeystoneMerge::AfterBuffs);
    let (charges, misc_buffs) = (Charges::new(), MiscBuffs::new());
    let perform = PerformStages {
        keystones: &keystones,
        attributes: attributes.as_ref(),
        buffs: &Stub("perform.buffs"),
        keystones_after_buffs: &after_buffs,
        charges: &charges,
        misc_buffs: &misc_buffs,
        pools: pools.as_ref(),
        resistances: resistances.as_ref(),
        base_defences: base_defences.as_ref(),
        speed: &Stub("defence.speed"),
    };
    calculate_with(&build, &DATA, mod_source(&DATA), perform, budget).unwrap()
}

/// The player's output at the `AfterDefence` checkpoint of `run`.
fn after_defence(run: &Calculation) -> &CanonValue {
    let capture = run.captures().iter().find(|capture| {
        capture.instance.checkpoint == AFTER_DEFENCE && capture.instance.actor == ActorRef::Player
    });
    &capture.unwrap().output
}

/// A slice's fixtures, and its assertions with every present key compared exactly.
struct Slice {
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

/// PoB's player output at fixture `id`'s `defence.exit` capture of the main pass, which the
/// checkpoint map maps to `AfterDefence`, as a table.
fn pob_defence_exit(id: &str) -> CanonValue {
    let path = repo().join(format!("tests/crosscheck/golden/L4/{id}/trace.json"));
    let trace: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let captures = trace["captures"].as_array().unwrap();
    let exits: Vec<&serde_json::Value> = captures
        .iter()
        .filter(|c| c["point"] == "defence.exit" && c["actor"] == "player" && c["pass"] == "main")
        .collect();
    let [exit] = exits.as_slice() else {
        panic!("{id}: {} defence.exit captures", exits.len());
    };
    assert_eq!(exit["occurrence"], 1, "{id}");
    canon::decode_flat(&serde_json::to_vec(&exit["output"]).unwrap()).unwrap()
}

/// Every failed assertion and every diagnostic of slice `name`'s fixtures, run with `stages`.
fn slice_failures(
    name: &str,
    stages: impl Fn(&'static GameData) -> [Box<dyn Stage>; 4],
) -> Vec<String> {
    failures_against(name, stages, golden_output, &[])
}

/// As [`slice_failures`], comparing with `expected`'s output of each fixture, and taking the
/// `Unsupported` diagnostics `allowed` lists, as `(fixture, mechanic)`, for passes; each must be
/// reported.
fn failures_against(
    name: &str,
    stages: impl Fn(&'static GameData) -> [Box<dyn Stage>; 4],
    expected: impl Fn(&str) -> CanonValue,
    allowed: &[(&str, &str)],
) -> Vec<String> {
    let slice = slice(name);
    assert!(!slice.fixtures.is_empty(), "{name} has no fixtures");
    failures_on(&slice, stages, expected, allowed)
}

fn failures_on(
    slice: &Slice,
    stages: impl Fn(&'static GameData) -> [Box<dyn Stage>; 4],
    expected: impl Fn(&str) -> CanonValue,
    allowed: &[(&str, &str)],
) -> Vec<String> {
    let tolerance =
        Tolerance::from_toml("schema = \"tolerance.v1\"\n[default]\nulps = 0\n").unwrap();
    let closed = ClosedPrefixes::new(&[]).unwrap();
    let scope = Scope {
        level: Level::L4,
        applicable: &slice.applicable,
        closed: &closed,
    };
    let mut failures = Vec::new();
    for id in &slice.fixtures {
        let run = run(id, &stages);
        let golden = expected(id);
        let actual = canon::flatten(after_defence(&run)).unwrap();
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
                .map(|(path, verdict)| format!("{id} {path:?}: {verdict:?}")),
        );
        let mut missing: Vec<&str> = allowed
            .iter()
            .filter(|(fixture, _)| fixture == id)
            .map(|(_, mechanic)| *mechanic)
            .collect();
        for diagnostic in run.diagnostics() {
            let found = match &diagnostic.kind {
                DiagnosticKind::Unsupported { mechanic } => {
                    missing.iter().position(|allowed| allowed == mechanic)
                }
                _ => None,
            };
            match found {
                Some(at) => _ = missing.remove(at),
                None => failures.push(format!("{id}: {diagnostic:?}")),
            }
        }
        failures.extend(
            missing
                .iter()
                .map(|mechanic| format!("{id}: no {mechanic}")),
        );
    }
    failures
}

/// The M1-18 stages: the attribute stage, and stubs for the pools, resistances and base
/// defences.
fn m1_18(data: &'static GameData) -> [Box<dyn Stage>; 4] {
    [
        Box::new(Attributes::new(data)),
        Box::new(Stub("defence.pools")),
        Box::new(Stub("defence.resists")),
        Box::new(Stub("defence.base_defences")),
    ]
}

#[test]
fn slice_m1_18_attribute_keys_match_every_golden_byte_for_byte() {
    let failures = slice_failures("M1-18", m1_18);
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The M1-19 stages: the attribute and pool stages, and stubs for the resistances and base
/// defences.
fn m1_19(data: &'static GameData) -> [Box<dyn Stage>; 4] {
    [
        Box::new(Attributes::new(data)),
        Box::new(Pools::new(data)),
        Box::new(Stub("defence.resists")),
        Box::new(Stub("defence.base_defences")),
    ]
}

#[test]
fn slice_m1_19_pool_keys_match_every_golden_byte_for_byte() {
    let failures = slice_failures("M1-19", m1_19);
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The M1 perform stages: attributes, pools, resistances and base defences.
fn m1_20(data: &'static GameData) -> [Box<dyn Stage>; 4] {
    [
        Box::new(Attributes::new(data)),
        Box::new(Pools::new(data)),
        Box::new(Resistances::new(data)),
        Box::new(BaseDefences::new()),
    ]
}

#[test]
fn slice_m1_20_resistance_and_defence_keys_match_every_golden_byte_for_byte() {
    for name in ["M1-20", "M1-20-armour-defense", "M1-20-no-armour-defense"] {
        let failures = slice_failures(name, m1_20);
        assert!(failures.is_empty(), "{name}: {failures:#?}");
    }
}

/// The setup diagnostics of the M5-05 fixtures, whose supports skill setup does not fully model
/// yet, each reported once; the reservation keys match PoB regardless.
const M5_05_SETUP: [(&str, &str); 4] = [
    (
        "reservation-buff-supports-witch-l50",
        "skills.support_effects",
    ),
    (
        "reservation-buff-supports-witch-l50",
        "skills.supported_gem_property",
    ),
    (
        "reservation-life-per-spirit-witch-l50",
        "skills.support_effects",
    ),
    (
        "reservation-over-spirit-witch-l50",
        "skills.support_effects",
    ),
];

/// The failures of slice M5-05 against `expected`, with its setup diagnostics allowed.
fn m5_05_failures(expected: impl Fn(&str) -> CanonValue) -> Vec<String> {
    failures_against("M5-05", m1_20, expected, &M5_05_SETUP)
}

#[test]
fn slice_m5_05_reservation_keys_match_every_golden_byte_for_byte() {
    let failures = m5_05_failures(golden_output);
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn after_defence_instance_matches_pob_defence_exit_on_every_reservation_key() {
    let failures = m5_05_failures(pob_defence_exit);
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn after_defence_instance_matches_pob_defence_exit_on_every_m1_perform_key() {
    for name in [
        "M1-18",
        "M1-19",
        "M1-20",
        "M1-20-armour-defense",
        "M1-20-no-armour-defense",
    ] {
        let failures = failures_against(name, m1_20, pob_defence_exit, &[]);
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
        fixtures,
        applicable,
    };
    let failures = failures_on(&perform, m1_20, golden_output, &[]);
    assert!(failures.is_empty(), "{failures:#?}");
}
