//! The party fixtures against their goldens: their party mods, conditions and outputs must
//! match PoB's in full.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::fs;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::VarId;
use tc_crosscheck::compare::ulp_distance;
use tc_engine::{ActorRef, DiagnosticKind, OutStat, PassEnv, State, calculate};

use common::DATA;
use common::traced::{fixture_xml, golden, player_entries, run_perform_xml};

const ID: &str = "party-lists-sorceress-l50";
const MEMBER_STATS: &str = "party-member-stats-sorceress-l50";

const PLAYER_MODS: [&str; 7] = [
    "Life",
    "Mana",
    "Armour",
    "Evasion",
    "Str",
    "FireResist",
    "ColdResist",
];

const ENEMY_MODS: [&str; 5] = [
    "FireResist",
    "ChaosResist",
    "SelfCritMultiplier",
    "LightningResist",
    "Condition:Party:Intimidated",
];

const PLAYER_CONDITIONS: [&str; 9] = [
    "AffectedByAura",
    "AffectedByPurityofFire",
    "AffectedByAllyAura",
    "AffectedByAllyDebuff",
    "AffectedByAllyOnslaught",
    "AffectedByWarcry",
    "AffectedByAllyCry",
    "AffectedByLink",
    "AffectedByAllyLink",
];

const ENEMY_CONDITIONS: [&str; 3] = ["AffectedByAllyDebuff", "Cursed", "Marked"];

const OUTPUTS: [(&str, OutStat); 7] = [
    (ID, OutStat::Life),
    (ID, OutStat::Mana),
    (ID, OutStat::Armour),
    (ID, OutStat::Evasion),
    (ID, OutStat::EnduranceChargesMax),
    (MEMBER_STATS, OutStat::EnduranceChargesMax),
    (MEMBER_STATS, OutStat::FortificationStacks),
];

const ULPS: u128 = 4;

const OFFENCE: [&str; 6] = [
    "/CritChance",
    "/AverageHit",
    "/AverageDamage",
    "/TotalDPS",
    "/CombinedDPS",
    "/FireResist",
];

fn sorted(mods: impl Iterator<Item = CanonValue>) -> Vec<String> {
    let mut mods: Vec<String> = mods.map(|m| canon::encode(&m)).collect();
    mods.sort_unstable();
    mods
}

fn engine_mods(state: &State, actor: ActorRef, name: &str) -> Vec<String> {
    let key = |k: &str| CanonKey::Str(k.into());
    let CanonValue::Object(top) = state.mods_snapshot(actor).unwrap() else {
        panic!()
    };
    let CanonValue::Array(layers) = &top[&key("layers")] else {
        panic!()
    };
    let CanonValue::Object(layer) = &layers[0] else {
        panic!()
    };
    let list = match layer.get(&key("mods")) {
        Some(CanonValue::Object(mods)) => match mods.get(&key(name)) {
            Some(CanonValue::Array(list)) => list.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    sorted(list.into_iter())
}

#[test]
fn party_mods_and_conditions_match_the_trace_after_the_perform_stages() {
    let envs = run_perform_xml(&fixture_xml(ID));
    let state = envs.get(PassEnv::Main);
    let entry = player_entries(ID).into_iter().next().unwrap();
    let mut failures = Vec::new();
    let cases = [
        (ActorRef::Player, &PLAYER_MODS[..], &PLAYER_CONDITIONS[..]),
        (ActorRef::Enemy, &ENEMY_MODS[..], &ENEMY_CONDITIONS[..]),
    ];
    for (actor, names, conditions) in cases {
        let pob = entry.actors.iter().find(|a| a.actor == actor).unwrap();
        let layer = &pob.layers[0];
        for name in names {
            let held = layer.mods.iter().filter(|m| m.name.to_pob() == *name);
            let want = sorted(held.map(CanonValue::from));
            let got = engine_mods(state, actor, name);
            if got != want {
                failures.push(format!("{actor:?} {name}: ours {got:#?}, PoB {want:#?}"));
            }
        }
        for name in conditions {
            let var = VarId::from_pob(name);
            let want = layer
                .conditions
                .iter()
                .any(|(held, on)| *held == var && *on);
            let got = state.condition(actor, &var).unwrap();
            if !want || got != want {
                failures.push(format!("{actor:?} {name}: ours {got}, PoB {want}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    let reported: Vec<_> = (state.diagnostics().iter())
        .filter_map(|d| match d.kind {
            DiagnosticKind::Unsupported { mechanic } if mechanic.starts_with("party") => {
                Some(mechanic)
            }
            _ => None,
        })
        .collect();
    assert_eq!(reported, Vec::<&str>::new());
}

#[test]
fn party_outputs_match_the_golden_after_the_perform_stages() {
    for (id, stat) in OUTPUTS {
        let envs = run_perform_xml(&fixture_xml(id));
        let state = envs.get(PassEnv::Main);
        let doc = fs::read(golden().join(id).join("golden.json")).unwrap();
        let doc: serde_json::Value = serde_json::from_slice(&doc).unwrap();
        let want = doc["actors"]["player"]["output"][format!("/{}", stat.pob_name())].as_f64();
        let got = state.stats(ActorRef::Player).unwrap().get(stat);
        assert_eq!(got, want, "{id} {}", stat.pob_name());
        assert!(want.is_some(), "{id} {}", stat.pob_name());
    }
}

#[test]
fn party_hit_and_dps_outputs_match_the_golden_after_the_whole_calculation() {
    for id in [ID, MEMBER_STATS] {
        let xml = fixture_xml(id);
        let mut budget = RequestBudget::default();
        let build = Build::from_xml(xml.as_bytes(), &Limits::default(), &mut budget).unwrap();
        let calculation = calculate(&build, &DATA, DATA.oracle(), &mut budget).unwrap();
        let ours = canon::flatten(calculation.output()).unwrap();
        let doc = fs::read(golden().join(id).join("golden.json")).unwrap();
        let doc: serde_json::Value = serde_json::from_slice(&doc).unwrap();
        for key in OFFENCE {
            let want = doc["actors"]["player"]["output"][key].as_f64().unwrap();
            let got = ours.iter().find(|(path, _)| path.as_str() == key);
            let got = match got.map(|(_, value)| value) {
                Some(CanonValue::Number(n)) => *n,
                other => panic!("{id} {key}: {other:?}"),
            };
            let ulps = ulp_distance(got, want);
            assert!(ulps <= ULPS, "{id} {key}: ours {got}, PoB {want}");
        }
    }
}
