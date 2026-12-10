//! The committed fixture slices against the committed L4 goldens (docs/design/crosscheck.md §6,
//! PLAN M1-16): every slice obeys `slice.v1` and the loader rules, and PoB writes each of its keys
//! and omits each absent key for every listed fixture.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value};
use xtask::schema::{Schema, toml_to_json};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn toml_json(path: &Path) -> Result<Value> {
    let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    let table: toml::Table = toml::from_str(&text)?;
    toml_to_json(toml::Value::Table(table))
}

/// The strings of an array field, or none when the field is absent.
fn strings(value: &Value) -> Result<Vec<String>> {
    let Some(items) = value.as_array() else {
        return Ok(Vec::new());
    };
    items
        .iter()
        .map(|item| item.as_str().map(str::to_owned).context("not a string"))
        .collect()
}

fn text<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value[field].as_str().with_context(|| format!("no {field}"))
}

/// The ids of the active L4 fixtures of `fixtures-inventory/fixtures.toml`.
fn active_l4() -> Result<BTreeSet<String>> {
    let inventory = toml_json(&root().join("tests/crosscheck/fixtures-inventory/fixtures.toml"))?;
    let entries = inventory["fixture"].as_array().context("no fixtures")?;
    entries
        .iter()
        .filter(|entry| entry["level"] == "L4" && entry["status"] == "active")
        .map(|entry| text(entry, "id").map(str::to_owned))
        .collect()
}

/// An actor's flattened output in a fixture's committed `golden.json`.
fn output(id: &str, actor: &str) -> Result<Map<String, Value>> {
    let path = root().join(format!("tests/crosscheck/golden/L4/{id}/golden.json"));
    let golden: Value = serde_json::from_slice(&fs::read(&path)?)?;
    golden["actors"][actor]["output"]
        .as_object()
        .cloned()
        .with_context(|| format!("{id} has no {actor} output"))
}

/// Whether `path` is `prefix` or lies under it.
fn at_or_under(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The fixture slices of `fixtures-inventory/slices/`, by name, once every slice file there,
/// record slices included, has passed `slice.v1`.
fn fixture_slices() -> Result<BTreeMap<String, Value>> {
    let schema = Schema::load(&root(), "slice.v1")?;
    let dir = root().join("tests/crosscheck/fixtures-inventory/slices");
    let mut slices = BTreeMap::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let slice = toml_json(&path)?;
        schema
            .validate(&slice)
            .with_context(|| path.display().to_string())?;
        if slice.get("fixtures").is_some() {
            let name = text(&slice, "name")?.to_owned();
            ensure!(path.ends_with(format!("{name}.toml")), "{name}: file name");
            slices.insert(name, slice);
        }
    }
    Ok(slices)
}

#[test]
fn the_m1_fixture_slices_exist() -> Result<()> {
    let slices = fixture_slices()?;
    for name in ["M1-17", "M1-18", "M1-19", "M1-20", "M1-23"] {
        assert!(slices.contains_key(name), "{name}");
    }
    Ok(())
}

/// The set of `field`'s entries over `slices`.
fn union(slices: &[&Value], field: &str) -> Result<BTreeSet<String>> {
    let mut all = BTreeSet::new();
    for slice in slices {
        all.extend(strings(&slice[field])?);
    }
    Ok(all)
}

#[test]
fn m1_23_is_the_union_of_the_m1_stage_slices() -> Result<()> {
    let slices = fixture_slices()?;
    let stages: Vec<&Value> = ["M1-17", "M1-18", "M1-19", "M1-20"]
        .iter()
        .map(|name| slices.get(*name).context("missing slice"))
        .collect::<Result<_>>()?;
    let wasm = slices.get("M1-23").context("no M1-23")?;
    for field in ["fixtures", "actors", "keys", "exact_keys", "absent_keys"] {
        assert_eq!(union(&[wasm], field)?, union(&stages, field)?, "{field}");
    }
    let setup = stages.iter().any(|slice| slice["setup_mods"] == true);
    assert_eq!(wasm["setup_mods"] == true, setup, "setup_mods");
    Ok(())
}

#[test]
fn fixture_slices_hold_only_keys_pob_writes_or_omits_as_listed() -> Result<()> {
    let active = active_l4()?;
    for (name, slice) in fixture_slices()? {
        let keys = strings(&slice["keys"])?;
        let exact = strings(&slice["exact_keys"])?;
        let absent = strings(&slice["absent_keys"])?;
        let mut seen = BTreeSet::new();
        for path in keys.iter().chain(&exact).chain(&absent) {
            assert!(seen.insert(path), "{name}: {path} is listed twice");
        }
        for path in keys.iter().chain(&exact) {
            for table in &absent {
                assert!(!at_or_under(path, table), "{name}: {path} is under {table}");
            }
        }
        for id in strings(&slice["fixtures"])? {
            assert!(active.contains(&id), "{name}: {id} is not active");
            for actor in strings(&slice["actors"])? {
                let out = output(&id, &actor)?;
                for path in keys.iter().chain(&exact) {
                    assert!(out.contains_key(path), "{name}: {id} lacks {path}");
                }
                for table in &absent {
                    let found = out.keys().find(|path| at_or_under(path, table));
                    assert!(found.is_none(), "{name}: {id} writes {found:?}");
                }
            }
        }
    }
    Ok(())
}
