//! The build output stages: `build_output.full_dps` and `build_output.spec_totals` on every L4
//! golden, and the spec totals on hand-built ModDbs.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{self, CanonValue, TypedPath};
use tc_core::model::Modifier;
use tc_engine::build_output::SpecTotals;
use tc_engine::setup::new_state;
use tc_engine::{
    DiagnosticKind, EnvSetup, InvocationId, OutStat, PassKind, Stage, StageCtx, calculate,
};

use common::DATA;
use common::stage::{PLAYER, run, stats};

type Output = BTreeMap<TypedPath, CanonValue>;

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4")
}

/// One L4 fixture: PoB's player output, ours, and whether we reported `fulldps.offence`.
struct Fixture {
    id: String,
    pob: Output,
    ours: Output,
    offence_unmodelled: bool,
}

/// Every L4 fixture, calculated once.
static FIXTURES: LazyLock<Vec<Fixture>> = LazyLock::new(|| {
    let mut ids: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|id| golden_dir().join(id).join("build.xml").exists())
        .collect();
    ids.sort();
    ids.into_iter()
        .map(|id| {
            let dir = golden_dir().join(&id);
            let golden: serde_json::Value =
                serde_json::from_slice(&fs::read(dir.join("golden.json")).unwrap()).unwrap();
            let pob = serde_json::to_vec(&golden["actors"]["player"]["output"]).unwrap();
            let pob = flat(&canon::decode_flat(&pob).unwrap());
            let budget = &mut RequestBudget::default();
            let xml = fs::read(dir.join("build.xml")).unwrap();
            let build = Build::from_xml(&xml, &Limits::default(), budget).unwrap();
            let calculation = calculate(&build, &DATA, DATA.oracle(), budget).unwrap();
            let offence = DiagnosticKind::Unsupported {
                mechanic: "fulldps.offence",
            };
            let offence_unmodelled =
                (calculation.diagnostics().iter()).any(|diagnostic| diagnostic.kind == offence);
            Fixture {
                id,
                pob,
                ours: flat(calculation.output()),
                offence_unmodelled,
            }
        })
        .collect()
});

fn flat(output: &CanonValue) -> Output {
    (canon::flatten(output).unwrap().into_iter())
        .map(|(path, value)| (path, value.clone()))
        .collect()
}

/// The paths of `output` that are one of `keys` or under one.
fn under<'o>(output: &'o Output, keys: &[&str]) -> Vec<(String, &'o CanonValue)> {
    (output.iter())
        .map(|(path, value)| (path.to_string(), value))
        .filter(|(path, _)| {
            (keys.iter()).any(|key| path == key || path.starts_with(&format!("{key}/")))
        })
        .collect()
}

/// Each fixture of `fixtures` whose `keys` differ from PoB's: its id, ours and PoB's.
fn differing<'f>(
    fixtures: impl Iterator<Item = &'f Fixture>,
    keys: &[&str],
) -> Vec<(&'f str, String)> {
    fixtures
        .filter_map(|fixture| {
            let (ours, pob) = (under(&fixture.ours, keys), under(&fixture.pob, keys));
            (ours != pob).then(|| (fixture.id.as_str(), format!("ours {ours:?}, PoB {pob:?}")))
        })
        .collect()
}

const FULL_DPS: [&str; 3] = ["/SkillDPS", "/FullDPS", "/FullDotDPS"];

/// Every fixture whose rounds need no skill damage gets PoB's `SkillDPS`, `FullDPS` and
/// `FullDotDPS`; the others are exactly the fixtures with a Full DPS entry, which report
/// `fulldps.offence` until the rounds calculate their skill's damage.
#[test]
fn calculate_full_dps_keys_match_every_golden_except_where_rounds_need_offence() {
    let modelled = FIXTURES
        .iter()
        .filter(|fixture| !fixture.offence_unmodelled);
    let failures = differing(modelled, &FULL_DPS);
    assert!(failures.is_empty(), "{failures:#?}");
    let reporting: Vec<&str> = (FIXTURES.iter())
        .filter(|fixture| fixture.offence_unmodelled)
        .map(|fixture| fixture.id.as_str())
        .collect();
    let with_entries: Vec<&str> = (FIXTURES.iter())
        .filter(|fixture| !under(&fixture.pob, &["/SkillDPS/#1"]).is_empty())
        .map(|fixture| fixture.id.as_str())
        .collect();
    assert_eq!(reporting, with_entries);
    assert_eq!(reporting.len(), 7);
}

/// The spec and point totals of every fixture are PoB's, but where the player's ModDb lacks a
/// mod PoB has: the life of Virtuous Barrier, the skill Essence of Virtue grants, whose
/// reservation is not modelled (`defence.skill_reservation`), so `/Life` differs there too.
#[test]
fn calculate_spec_totals_match_every_golden_but_an_unmodelled_skill_buff() {
    let keys = [
        "/ExtraPoints",
        "/WeaponSetPassivePoints",
        "/PassivePointsToWeaponSetPoints",
        "/Spec:LifeInc",
        "/Spec:ManaInc",
        "/Spec:ArmourInc",
        "/Spec:EvasionInc",
        "/Spec:EnergyShieldInc",
    ];
    let ids: Vec<&str> = (differing(FIXTURES.iter(), &keys).into_iter())
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids, ["tree-variant-option-stats-mercenary-l50"]);
}

/// A mod with a number value, no tags and `source`.
fn sourced(name: &str, kind: &str, value: f64, source: &str) -> Modifier {
    let json = format!(
        r#"{{"flags":0,"keywordFlags":0,"name":"{name}","source":"{source}","type":"{kind}","value":{value}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

const SPEC: [OutStat; 8] = [
    OutStat::ExtraPoints,
    OutStat::WeaponSetPassivePoints,
    OutStat::PassivePointsToWeaponSetPoints,
    OutStat::SpecLifeInc,
    OutStat::SpecManaInc,
    OutStat::SpecArmourInc,
    OutStat::SpecEvasionInc,
    OutStat::SpecEnergyShieldInc,
];

#[test]
fn spec_totals_sum_every_life_increase_but_only_the_trees_other_increases() {
    let mut mods = Vec::new();
    for (source, scale) in [("Tree:1", 1.0), ("Item:1", 100.0)] {
        mods.extend([
            sourced("ExtraPoints", "BASE", 1.0 * scale, source),
            sourced("WeaponSetPassivePoints", "BASE", 2.0 * scale, source),
            sourced(
                "PassivePointsToWeaponSetPoints",
                "BASE",
                3.0 * scale,
                source,
            ),
            sourced("Life", "INC", 4.0 * scale, source),
            sourced("Mana", "INC", 5.0 * scale, source),
            sourced("Armour", "INC", 6.0 * scale, source),
            sourced("Evasion", "INC", 7.0 * scale, source),
            sourced("ArmourAndEvasion", "INC", 8.0 * scale, source),
            sourced("EnergyShield", "INC", 9.0 * scale, source),
            sourced("Life", "BASE", 10.0 * scale, source),
        ]);
    }
    let state = run(&[&SpecTotals], mods);
    assert_eq!(
        stats(&state, SPEC),
        [
            Some(101.0),
            Some(202.0),
            Some(303.0),
            Some(404.0),
            Some(5.0),
            Some(14.0),
            Some(15.0),
            Some(9.0),
        ]
    );
    assert_eq!(state.diagnostics(), []);
}

#[test]
fn spec_totals_outside_the_main_mode_write_nothing() {
    let budget = &mut RequestBudget::default();
    let mut state = new_state(&DATA, EnvSetup::FULL_DPS, budget).unwrap();
    let invocation = InvocationId {
        stage: SpecTotals.id(),
        actor: PLAYER,
        skill: None,
        hand: None,
        pass: PassKind::FullDps,
        occurrence: NonZeroU32::MIN,
    };
    let mut ctx = StageCtx::new(&mut state, budget, &SpecTotals, &invocation);
    ctx.add_mod(PLAYER, sourced("Life", "INC", 4.0, "Tree:1"))
        .unwrap();
    SpecTotals.run(&mut ctx, &invocation).unwrap();
    assert_eq!(stats(&state, SPEC), [None; 8]);
}
