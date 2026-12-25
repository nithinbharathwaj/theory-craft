//! The expected capture instances of `fixtures-inventory/instances/` against the committed L4
//! traces (docs/design/crosscheck.md §7.5, PLAN M3-17): every file obeys `instances.v1` and names
//! an active fixture, the fixture's trace captures exactly its keys in its order, and every
//! offence fixture has a file. A fixture the inventory opts into state capture carries state at
//! exactly its pinned injection point keys (PLAN M3-23); every other trace is `trace.v1`. On the
//! pass-validation fixtures, every offence call takes the offence line points in stage order,
//! the per-pass ones once per hand (PLAN M3-01, design note 0010 §3).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::Value;
use tc_crosscheck::attribution::parse_trace_captures;
use xtask::schema::{Schema, toml_to_json};

/// The id prefixes of the offence fixtures, each of which pins its instances.
const OFFENCE_PREFIXES: [&str; 4] = ["pass-", "port-offence-", "port-attacks-", "port-skills-"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn toml_json(path: &Path) -> Result<Value> {
    let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    let table: toml::Table = toml::from_str(&text)?;
    toml_to_json(toml::Value::Table(table))
}

/// The ids of the active L4 fixtures of `fixtures-inventory/fixtures.toml` that `keep` selects.
fn active_l4_where(keep: impl Fn(&Value) -> bool) -> Result<BTreeSet<String>> {
    let inventory = toml_json(&root().join("tests/crosscheck/fixtures-inventory/fixtures.toml"))?;
    let entries = inventory["fixture"].as_array().context("no fixtures")?;
    entries
        .iter()
        .filter(|entry| entry["level"] == "L4" && entry["status"] == "active" && keep(entry))
        .map(|entry| entry["id"].as_str().map(str::to_owned).context("no id"))
        .collect()
}

/// The ids of the active L4 fixtures.
fn active_l4() -> Result<BTreeSet<String>> {
    active_l4_where(|_| true)
}

/// The ids of the committed injection points: those whose `state` lists more than `output`.
fn injection_points() -> Result<BTreeSet<String>> {
    let points = toml_json(&root().join("tests/crosscheck/meta/capture_points.toml"))?;
    let points = points["point"].as_array().context("no points")?;
    points
        .iter()
        .filter(|point| {
            point["state"]
                .as_array()
                .is_some_and(|state| state.len() > 1)
        })
        .map(|point| point["id"].as_str().map(str::to_owned).context("no id"))
        .collect()
}

/// The instance keys of a fixture's committed trace, in capture order.
fn traced_keys(id: &str) -> Result<Vec<String>> {
    let path = root().join(format!("tests/crosscheck/golden/L4/{id}/trace.json"));
    let trace = fs::read(&path).with_context(|| path.display().to_string())?;
    let instances = parse_trace_captures(&trace).with_context(|| format!("{id} trace"))?;
    Ok(instances.iter().map(|i| i.key.to_string()).collect())
}

/// Every instance file, as `(file stem, document)`.
fn instance_files() -> Result<Vec<(String, Value)>> {
    let dir = root().join("tests/crosscheck/fixtures-inventory/instances");
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let stem = path.file_stem().and_then(|s| s.to_str()).context("name")?;
        assert_eq!(
            path.extension().and_then(|e| e.to_str()),
            Some("toml"),
            "{}",
            path.display()
        );
        files.push((stem.to_owned(), toml_json(&path)?));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

#[test]
fn every_instance_file_pins_exactly_the_keys_its_fixture_trace_captures() -> Result<()> {
    let schema = Schema::load(&root(), "instances.v1")?;
    let active = active_l4()?;
    let files = instance_files()?;
    assert!(!files.is_empty(), "no instance files");
    for (stem, doc) in files {
        schema.validate(&doc).with_context(|| stem.clone())?;
        assert_eq!(
            doc["fixture"],
            stem.as_str(),
            "{stem}: names another fixture"
        );
        assert!(active.contains(&stem), "{stem} is not an active L4 fixture");
        let pinned: Vec<&str> = doc["keys"]
            .as_array()
            .context("no keys")?
            .iter()
            .map(|key| key.as_str().context("not a string"))
            .collect::<Result<_>>()?;
        assert_eq!(traced_keys(&stem)?, pinned, "{stem}: traced instances");
    }
    Ok(())
}

#[test]
fn every_active_offence_fixture_has_an_instance_file() -> Result<()> {
    let pinned: BTreeSet<String> = instance_files()?.into_iter().map(|(s, _)| s).collect();
    let offence: Vec<String> = active_l4()?
        .into_iter()
        .filter(|id| OFFENCE_PREFIXES.iter().any(|p| id.starts_with(p)))
        .collect();
    for prefix in ["pass-dual-wield-", "pass-fulldps-", "pass-minion-"] {
        assert!(
            offence.iter().any(|id| id.starts_with(prefix)),
            "no {prefix} pass-validation fixture"
        );
    }
    let missing: Vec<&String> = offence.iter().filter(|id| !pinned.contains(*id)).collect();
    assert!(
        missing.is_empty(),
        "offence fixtures without instances: {missing:?}"
    );
    Ok(())
}

#[test]
fn opted_in_traces_carry_state_at_exactly_their_pinned_injection_keys() -> Result<()> {
    let injection = injection_points()?;
    assert!(!injection.is_empty(), "no injection point");
    let opted = active_l4_where(|entry| entry["trace_state"] == true)?;
    let pinned: BTreeSet<String> = instance_files()?.into_iter().map(|(s, _)| s).collect();
    let unpinned: Vec<&String> = opted.difference(&pinned).collect();
    assert!(
        unpinned.is_empty(),
        "opted in without instances: {unpinned:?}"
    );
    for id in active_l4()? {
        let path = root().join(format!("tests/crosscheck/golden/L4/{id}/trace.json"));
        let trace: Value = serde_json::from_slice(&fs::read(&path)?)?;
        let captures = trace["captures"].as_array().context("no captures")?;
        if !opted.contains(&id) {
            assert_eq!(trace["schema"], "trace.v1", "{id}");
            continue;
        }
        assert_eq!(trace["schema"], "trace.v2", "{id}");
        let file = toml_json(&root().join(format!(
            "tests/crosscheck/fixtures-inventory/instances/{id}.toml"
        )))?;
        let expected: BTreeSet<&str> = file["keys"]
            .as_array()
            .context("no keys")?
            .iter()
            .filter_map(Value::as_str)
            .filter(|key| key.split('|').next().is_some_and(|p| injection.contains(p)))
            .collect();
        assert!(!expected.is_empty(), "{id}: no pinned injection key");
        let states = captures.iter().filter_map(|capture| capture.get("state"));
        for state in states {
            let every_kind = state["stats"].is_object()
                && state["data"]["skill"].is_object()
                && state["refs"]["/layers/player"].is_string();
            assert!(every_kind, "{id}: a state without every kind");
        }
        let with_state: BTreeSet<String> = captures
            .iter()
            .filter(|capture| capture.get("state").is_some())
            .map(|capture| {
                let part = |name: &str| match &capture[name] {
                    Value::Null => "-".to_owned(),
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                ["point", "actor", "skill", "hand", "pass", "occurrence"]
                    .map(part)
                    .join("|")
            })
            .collect();
        let with_state: BTreeSet<&str> = with_state.iter().map(String::as_str).collect();
        assert_eq!(with_state, expected, "{id}: captures with state");
    }
    Ok(())
}

/// The skill-level offence line points before the hit-chance loop, in stage order (design note
/// 0010 §3).
const BEFORE_LOOP_A: [&str; 2] = ["offence.costs", "offence.pass_list"];
/// The per-pass point of the hit-chance loop.
const LOOP_A: &str = "offence.hit_chance_speed";
/// The skill-level point between the two loops.
const BETWEEN_LOOPS: &str = "offence.combine_speed";
/// The per-pass points of the damage loop, in stage order.
const LOOP_B: [&str; 6] = [
    "offence.hand_buffs",
    "offence.crit",
    "offence.damage_effects",
    "offence.hit_damage",
    "offence.leech",
    "offence.average_dps",
];
/// The skill-level points after the damage loop, in stage order.
const AFTER_LOOP_B: [&str; 2] = ["offence.combine_dps", "offence.combine_leech"];

/// The `(point, hand)` sequence one `calcs.offence` call takes, given the hands of its passes.
fn offence_sequence(hands: &[String]) -> Vec<(String, String)> {
    let skill = |point: &str| (point.to_owned(), "-".to_owned());
    let mut sequence: Vec<_> = BEFORE_LOOP_A.iter().map(|p| skill(p)).collect();
    sequence.extend(hands.iter().map(|hand| (LOOP_A.to_owned(), hand.clone())));
    sequence.push(skill(BETWEEN_LOOPS));
    for hand in hands {
        sequence.extend(
            LOOP_B
                .iter()
                .map(|point| ((*point).to_owned(), hand.clone())),
        );
    }
    sequence.extend(AFTER_LOOP_B.iter().map(|p| skill(p)));
    sequence
}

#[test]
fn committed_offence_line_points_are_the_stage_points() -> Result<()> {
    let points = toml_json(&root().join("tests/crosscheck/meta/capture_points.toml"))?;
    let line: BTreeSet<String> = points["point"]
        .as_array()
        .context("no points")?
        .iter()
        .filter(|point| point["kind"] == "line")
        .map(|point| point["id"].as_str().map(str::to_owned).context("no id"))
        .collect::<Result<_>>()?;
    let stages: BTreeSet<String> = offence_sequence(&["-".to_owned()])
        .into_iter()
        .map(|(point, _)| point)
        .collect();
    assert_eq!(line, stages);
    Ok(())
}

#[test]
fn every_offence_call_of_the_pass_validation_fixtures_takes_each_line_point_per_pass() -> Result<()>
{
    let fixtures: Vec<String> = active_l4()?
        .into_iter()
        .filter(|id| id.starts_with("pass-"))
        .collect();
    assert!(!fixtures.is_empty(), "no pass-validation fixture");
    let mut seen_hands = BTreeSet::new();
    for id in fixtures {
        let keys = traced_keys(&id)?;
        let fields: Vec<Vec<&str>> = keys.iter().map(|key| key.split('|').collect()).collect();
        let mut calls = 0;
        for (at, entry) in fields.iter().enumerate() {
            if entry[0] != "offence.entry" {
                continue;
            }
            calls += 1;
            let (actor, skill, pass) = (entry[1], entry[2], entry[4]);
            let same_call = |key: &&Vec<&str>| key[1] == actor && key[2] == skill && key[4] == pass;
            let exit = fields[at..]
                .iter()
                .position(|key| key[0] == "offence.exit" && same_call(&key))
                .with_context(|| format!("{id}: an offence call without exit"))?;
            let taken: Vec<(String, String)> = fields[at + 1..at + exit]
                .iter()
                .filter(|key| key[0].starts_with("offence.") && same_call(key))
                .map(|key| (key[0].to_owned(), key[3].to_owned()))
                .collect();
            let hands: Vec<String> = taken
                .iter()
                .filter(|(point, _)| point == LOOP_A)
                .map(|(_, hand)| hand.clone())
                .collect();
            assert!(
                !hands.is_empty(),
                "{id}: {actor} {skill} {pass} has no pass"
            );
            seen_hands.insert(hands.join(","));
            assert_eq!(
                taken,
                offence_sequence(&hands),
                "{id}: {actor} {skill} {pass} line points"
            );
        }
        assert!(calls > 0, "{id}: no offence call");
    }
    for hands in ["-", "MainHand", "MainHand,OffHand"] {
        assert!(
            seen_hands.contains(hands),
            "no offence call with passes {hands}"
        );
    }
    Ok(())
}
