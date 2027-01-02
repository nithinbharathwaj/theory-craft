//! The build output stages: `build_output.full_dps` and `build_output.spec_totals` on every L4
//! golden, and the spec totals on hand-built ModDbs.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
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
use tc_engine::{EnvSetup, InvocationId, OutStat, PassKind, Stage, StageCtx, calculate};

use common::DATA;
use common::stage::{PLAYER, run, stats};

type Output = BTreeMap<TypedPath, CanonValue>;

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4")
}

/// One L4 fixture: PoB's player output and ours.
struct Fixture {
    id: String,
    pob: Output,
    ours: Output,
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
            Fixture {
                id,
                pob,
                ours: flat(calculation.output()),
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

/// Each path under `keys` whose value in `ours` is not PoB's, or that one side lacks, as
/// `<id> <path>`, with both values.
fn differing_paths(id: &str, ours: &Output, pob: &Output, keys: &[&str]) -> Vec<(String, String)> {
    let ours: BTreeMap<_, _> = under(ours, keys).into_iter().collect();
    let pob: BTreeMap<_, _> = under(pob, keys).into_iter().collect();
    let paths: BTreeSet<&String> = ours.keys().chain(pob.keys()).collect();
    (paths.into_iter())
        .map(|path| (path, ours.get(path), pob.get(path)))
        .filter(|(_, ours, pob)| ours != pob)
        .map(|(path, ours, pob)| {
            (
                format!("{id} {path}"),
                format!("ours {ours:?}, PoB {pob:?}"),
            )
        })
        .collect()
}

/// Every fixture gets PoB's `SkillDPS`, `FullDPS` and `FullDotDPS`, the seven with a Full DPS
/// entry included, but the paths the `build_output.full_dps` check of `pin_divergences.toml` lists.
#[test]
fn calculate_full_dps_keys_match_every_golden_but_the_pinned_divergences() {
    let with_entries = (FIXTURES.iter())
        .filter(|fixture| !under(&fixture.pob, &["/SkillDPS/#1"]).is_empty())
        .count();
    assert_eq!(with_entries, 7);
    let failures: Vec<(String, String)> = (FIXTURES.iter())
        .flat_map(|fixture| differing_paths(&fixture.id, &fixture.ours, &fixture.pob, &FULL_DPS))
        .collect();
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    let check = known.check("build_output.full_dps").unwrap();
    if let Err(drift) = check.verify(failures.iter().map(|(id, _)| id)) {
        panic!("{drift}\n{failures:#?}");
    }
}

#[test]
fn full_dps_check_of_a_pinned_fixture_fails_on_its_other_differing_path() {
    let output = |json: &str| flat(&canon::decode(json.as_bytes()).unwrap());
    let ours = output(r#"{"FullDPS":1,"SkillDPS":[{"dps":1},{"dps":0}]}"#);
    let pob = output(r#"{"FullDPS":2,"SkillDPS":[{"dps":1},{"dps":1}]}"#);
    let known = tc_crosscheck::pin_divergences::PinDivergences::from_toml(
        r#"
schema = "pin-divergences.v1"
pob_commit = "0"
[[check]]
name = "build_output.full_dps"
owner = "crates/engine/tests/build_output.rs"
diverging = [{ id = "f /FullDPS", reason = "r" }]
"#,
        |path| panic!("read {path}"),
    )
    .unwrap();
    let failures = differing_paths("f", &ours, &pob, &FULL_DPS);
    let drift = (known.check("build_output.full_dps").unwrap())
        .verify(failures.iter().map(|(id, _)| id))
        .unwrap_err();
    assert_eq!(drift.unlisted, ["f /SkillDPS/#2/dps"]);
    assert_eq!(drift.stale, Vec::<String>::new());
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
