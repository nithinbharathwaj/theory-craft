//! The Full DPS pass of a calculation: its rounds against PoB's on the pass-validation fixtures,
//! and the diagnostics it reports in the main env.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{CanonValue, TypedPath};
use tc_crosscheck::attribution::{Instance, parse_instances, parse_trace_captures};
use tc_engine::{Calculation, PassKind, calculate, instances_json};

use common::DATA;

type Output = BTreeMap<TypedPath, CanonValue>;

fn golden(id: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/crosscheck/golden/L4/{id}"))
}

fn calculated(id: &str) -> Calculation {
    let budget = &mut RequestBudget::default();
    let xml = fs::read(golden(id).join("build.xml")).unwrap();
    let build = Build::from_xml(&xml, &Limits::default(), budget).unwrap();
    calculate(&build, &DATA, DATA.oracle(), budget).unwrap()
}

/// Each instance's output, by its key.
fn by_key(instances: Vec<Instance>) -> BTreeMap<String, Output> {
    (instances.into_iter())
        .map(|instance| {
            (
                instance.key.to_string(),
                instance.output.unwrap_or_default(),
            )
        })
        .collect()
}

/// The main and Full DPS rounds of `pass-fulldps-two-skills-sorceress-l50`: on every key where
/// our main pass's `AfterDefence` equals PoB's main `defence.exit`, each round's `AfterDefence`
/// equals PoB's `defence.exit` of that round, the second after a rebuild included.
#[test]
fn calculate_full_dps_rounds_after_a_rebuild_match_pob_defence_exit_on_every_main_matched_key() {
    let id = "pass-fulldps-two-skills-sorceress-l50";
    let calculation = calculated(id);
    let json = instances_json(calculation.captures()).unwrap();
    let ours = by_key(parse_instances(json.as_bytes()).unwrap());
    let trace = fs::read(golden(id).join("trace.json")).unwrap();
    let pob = by_key(parse_trace_captures(&trace).unwrap());
    let at = |outputs: &'static str, skill: &str, pass: &str| {
        let (outputs, point) = match outputs {
            "ours" => (&ours, "AfterDefence"),
            _ => (&pob, "defence.exit"),
        };
        &outputs[&format!("{point}|player|{skill}|-|{pass}|1")]
    };
    let (main, pob_main) = (
        at("ours", "ArcPlayer", "main"),
        at("pob", "ArcPlayer", "main"),
    );
    let keys: Vec<&TypedPath> = (pob_main.iter())
        .filter(|(path, value)| main.get(*path) == Some(*value))
        .map(|(path, _)| path)
        .collect();
    assert!(keys.len() > 100, "{} matched keys", keys.len());
    for skill in ["ArcPlayer", "SparkPlayer"] {
        let (round, pob_round) = (at("ours", skill, "fulldps"), at("pob", skill, "fulldps"));
        let differing: Vec<String> = (keys.iter())
            .filter(|path| round.get(**path) != pob_round.get(**path))
            .map(|path| {
                format!(
                    "{path}: ours {:?}, PoB {:?}",
                    round.get(*path),
                    pob_round[*path]
                )
            })
            .collect();
        assert!(differing.is_empty(), "{skill}: {differing:#?}");
    }
    assert_eq!(calculation.full_dps().len(), 2);
}

/// The Full DPS pass reports its own mechanics in the main env, and none whose kind the main
/// pass already reported, though its setup and rebuild run the same setup stages.
#[test]
fn calculate_full_dps_reports_only_diagnostics_the_main_pass_did_not() {
    let calculation = calculated("pass-minion-fulldps-witch-l50");
    let diagnostics = calculation.diagnostics();
    let full_dps: Vec<String> = (diagnostics.iter())
        .filter(|diagnostic| diagnostic.invocation.pass == PassKind::FullDps)
        .map(|diagnostic| format!("{} {:?}", diagnostic.invocation, diagnostic.kind))
        .collect();
    assert_eq!(
        full_dps,
        ["fulldps.unmodelled|player|RaiseZombiePlayer|-|fulldps|1 \
             Unsupported { mechanic: \"fulldps.minion\" }"]
    );
    for (at, diagnostic) in diagnostics.iter().enumerate() {
        let earlier = diagnostics[..at].iter();
        let repeated = earlier.filter(|earlier| earlier.kind == diagnostic.kind);
        let main = repeated.filter(|earlier| earlier.invocation.pass == PassKind::Main);
        assert!(
            main.count() == 0 || diagnostic.invocation.pass == PassKind::Main,
            "{diagnostic:?}"
        );
    }
}

/// The Absolution fix of `calcs.calcFullDPS`, which counts its minion's skill once, is for no
/// skill of the data: no skill is named Absolution.
#[test]
fn data_has_no_skill_named_absolution() {
    let named: Vec<String> = (DATA.skill_ids())
        .filter_map(|id| DATA.skill(id).unwrap())
        .filter(|skill| &*skill.name == "Absolution")
        .map(|skill| skill.id.to_string())
        .collect();
    assert_eq!(named, Vec::<String>::new());
}

/// Each fixture's rounds, in order, name and count the skills of PoB's `SkillDPS` entries: the
/// rounds follow the active skill list, a skill takes its gem's count, and a minion's entry is
/// named as its skill.
#[test]
fn calculate_full_dps_rounds_name_and_count_the_golden_skill_dps_entries_in_order() {
    for id in [
        "pass-fulldps-two-skills-sorceress-l50",
        "pass-minion-fulldps-witch-l50",
        "port-skills-fractional-count-fulldps-sorceress-l50",
        "port-offence-armour-break-fulldps-witch-l50",
    ] {
        let rounds = calculated(id);
        let ours: Vec<(&str, f64)> = (rounds.full_dps().iter())
            .map(|round| (round.player.name.as_str(), round.player.count))
            .collect();
        let golden: serde_json::Value =
            serde_json::from_slice(&fs::read(golden(id).join("golden.json")).unwrap()).unwrap();
        let output = &golden["actors"]["player"]["output"];
        let entries: Vec<(&str, f64)> = (1..)
            .map_while(|n| {
                let name = output[format!("/SkillDPS/#{n}/name")].as_str()?;
                Some((
                    name,
                    output[format!("/SkillDPS/#{n}/count")].as_f64().unwrap(),
                ))
            })
            .collect();
        assert_eq!(ours, entries, "{id}");
    }
}
