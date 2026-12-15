//! The expected capture instances of `fixtures-inventory/instances/` against the committed L4
//! traces (docs/design/crosscheck.md §7.5, PLAN M3-17): every file obeys `instances.v1` and names
//! an active fixture, the fixture's trace captures exactly its keys in its order, and every
//! offence fixture has a file.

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

/// The ids of the active L4 fixtures of `fixtures-inventory/fixtures.toml`.
fn active_l4() -> Result<BTreeSet<String>> {
    let inventory = toml_json(&root().join("tests/crosscheck/fixtures-inventory/fixtures.toml"))?;
    let entries = inventory["fixture"].as_array().context("no fixtures")?;
    entries
        .iter()
        .filter(|entry| entry["level"] == "L4" && entry["status"] == "active")
        .map(|entry| entry["id"].as_str().map(str::to_owned).context("no id"))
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
