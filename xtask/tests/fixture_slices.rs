//! The committed fixture slices and `meta/mechanics.toml` against the committed L4 goldens
//! (docs/design/crosscheck.md §6, PLAN M1-16): every slice obeys `slice.v1` and the loader rules,
//! PoB writes each of its keys and omits each absent key for every listed fixture, an injected
//! slice's entry and exit points pair on each of its fixtures and actors, and every
//! mechanic a fixture names is mapped to cases whose fixture and control outputs differ.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value};
use tc_crosscheck::attribution::InstanceKey;
use tc_crosscheck::injected::{InjectedPoints, instance_pairs};
use xtask::mechanics::player_outputs_differ;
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
    for name in ["M1-17", "M1-18", "M1-19", "M1-20", "M1-23", "M1-23-smoke"] {
        assert!(slices.contains_key(name), "{name}");
    }
    Ok(())
}

#[test]
fn the_m3_offence_slices_exist_and_each_injected_one_runs_injected_only() -> Result<()> {
    let slices = fixture_slices()?;
    let mut names = vec![
        "M3-04",
        "M3-05",
        "M3-09",
        "M3-09-minion",
        "M3-10",
        "M3-10-minion",
        "M3-16",
    ];
    let per_pass = [
        "M3-12",
        "M3-13",
        "M3-14",
        "M3-15",
        "M3-15-damage-effects",
        "M3-15-hand-buffs",
    ];
    let classes = ["skill", "main-hand", "off-hand", "minion"];
    let passes: Vec<String> = per_pass
        .iter()
        .flat_map(|stage| classes.map(|class| format!("{stage}-{class}")))
        .collect();
    names.extend(passes.iter().map(String::as_str));
    for name in names {
        let slice = slices.get(name).with_context(|| format!("no {name}"))?;
        if !slice["injected"].is_null() {
            assert_eq!(slice["mode"], serde_json::json!(["injected"]), "{name}");
        }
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
fn m1_23_smoke_is_five_m1_23_fixtures_with_its_assertions() -> Result<()> {
    let slices = fixture_slices()?;
    let wasm = slices.get("M1-23").context("no M1-23")?;
    let smoke = slices.get("M1-23-smoke").context("no M1-23-smoke")?;
    let fixtures = union(&[smoke], "fixtures")?;
    assert_eq!(fixtures.len(), 5, "{fixtures:?}");
    assert!(
        fixtures.is_subset(&union(&[wasm], "fixtures")?),
        "{fixtures:?}"
    );
    for field in [
        "mode",
        "actors",
        "keys",
        "exact_keys",
        "absent_keys",
        "setup_mods",
    ] {
        assert_eq!(smoke[field], wasm[field], "{field}");
    }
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

#[test]
fn slice_v1_requires_injected_points_exactly_when_a_slice_runs_injected() -> Result<()> {
    let schema = Schema::load(&root(), "slice.v1")?;
    let slice = |mode: &str, points: &str| -> Result<Value> {
        let text = format!(
            "schema = \"slice.v1\"\nname = \"s\"\nmode = [{mode}]\nfixtures = [\"a\"]\n\
             actors = [\"player\"]\n{points}"
        );
        toml_to_json(toml::Value::Table(toml::from_str(&text)?))
    };
    let points =
        "injected = { entry = \"offence.entry\", exit = [\"offence.exit\"], pass = \"main\" }\n";
    schema.validate(&slice("\"injected\"", points)?)?;
    for hand in ["skill", "main-hand", "off-hand"] {
        let points = format!(
            "injected = {{ entry = \"offence.entry\", exit = [\"offence.exit\"], pass = \"main\", \
             hand = \"{hand}\" }}\n"
        );
        schema.validate(&slice("\"injected\"", &points)?)?;
    }
    schema.validate(&slice("\"oracle\"", "")?)?;
    for (mode, points) in [
        ("\"injected\"", ""),
        ("\"oracle\"", points),
        (
            "\"injected\"",
            "injected = { entry = \"offence\", exit = [\"offence.exit\"], pass = \"main\" }\n",
        ),
        (
            "\"injected\"",
            "injected = { entry = \"offence.entry\", exit = \"offence.exit\", pass = \"main\" }\n",
        ),
        (
            "\"injected\"",
            "injected = { entry = \"offence.entry\", exit = [], pass = \"main\" }\n",
        ),
        (
            "\"injected\"",
            "injected = { entry = \"offence.entry\", exit = [\"offence.exit\"], pass = \"main\", \
             hand = \"both\" }\n",
        ),
    ] {
        assert!(
            schema.validate(&slice(mode, points)?).is_err(),
            "{mode} {points}"
        );
    }
    Ok(())
}

/// The instance keys of `fixtures-inventory/instances/<id>.toml`.
fn pinned_keys(id: &str) -> Result<Vec<String>> {
    let path = root().join(format!(
        "tests/crosscheck/fixtures-inventory/instances/{id}.toml"
    ));
    strings(&toml_json(&path)?["keys"])
}

/// A capture's instance id, `point|actor|skill|hand|pass|occurrence`.
fn instance_id(capture: &Value) -> String {
    let part = |name: &str| match &capture[name] {
        Value::Null => "-".to_owned(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    ["point", "actor", "skill", "hand", "pass", "occurrence"]
        .map(part)
        .join("|")
}

/// The capture points whose instances take their hand from the offence pass.
fn per_pass_points() -> Result<BTreeSet<String>> {
    let points = toml_json(&root().join("tests/crosscheck/meta/capture_points.toml"))?;
    let points = points["point"].as_array().context("no points")?;
    let per_pass = points.iter().filter(|point| point["hand"] == "pass");
    Ok(per_pass
        .filter_map(|point| point["id"].as_str().map(str::to_owned))
        .collect())
}

/// An injected slice's points.
fn injected_points(injected: &Value) -> Result<InjectedPoints> {
    Ok(InjectedPoints {
        entry: text(injected, "entry")?.parse()?,
        exit: strings(&injected["exit"])?
            .iter()
            .map(|point| point.parse())
            .collect::<Result<_, _>>()?,
        pass: text(injected, "pass")?.parse()?,
        hand: match injected.get("hand") {
            Some(hand) => Some(hand.as_str().context("hand")?.parse()?),
            None => None,
        },
    })
}

/// The paths of `present` that `exit` holds and that `entry` lacks or holds another value at.
fn changed_keys<'p>(present: &'p [String], entry: &Value, exit: &Value) -> Vec<&'p String> {
    let differs = |path: &&String| {
        let held = exit.get(path.as_str());
        held.is_some_and(|held| entry.get(path.as_str()) != Some(held))
    };
    present.iter().filter(differs).collect()
}

#[test]
fn injected_slices_pair_their_pinned_entry_and_exit_instances_on_every_fixture_and_actor()
-> Result<()> {
    let per_pass = per_pass_points()?;
    for (name, slice) in fixture_slices()? {
        let injected = &slice["injected"];
        if injected.is_null() {
            continue;
        }
        let points = injected_points(injected)?;
        assert_eq!(
            points.hand.is_some(),
            per_pass.contains(points.entry.as_str()),
            "{name}: a hand exactly when the entry point is per pass"
        );
        let present: Vec<String> =
            [strings(&slice["keys"])?, strings(&slice["exact_keys"])?].concat();
        let absent = strings(&slice["absent_keys"])?;
        let mut changed = BTreeSet::new();
        for id in strings(&slice["fixtures"])? {
            let path = root().join(format!("tests/crosscheck/golden/L4/{id}/trace.json"));
            let bytes = fs::read(&path).with_context(|| path.display().to_string())?;
            let trace: Value = serde_json::from_slice(&bytes)?;
            let captures: BTreeMap<String, &Value> = trace["captures"]
                .as_array()
                .context("no captures")?
                .iter()
                .map(|capture| (instance_id(capture), capture))
                .collect();
            for actor in strings(&slice["actors"])? {
                let at_points = |key: &str| {
                    let parts: Vec<&str> = key.split('|').collect();
                    let point = parts.first().copied().unwrap_or_default();
                    parts.get(1) == Some(&actor.as_str())
                        && parts.get(4) == Some(&points.pass.as_str())
                        && (point == points.entry.as_str()
                            || points.exit.iter().any(|exit| exit.as_str() == point))
                };
                let mut pinned: Vec<String> = pinned_keys(&id)?;
                pinned.retain(|key| at_points(key));
                let mut traced: Vec<String> = captures.keys().cloned().collect();
                traced.retain(|key| at_points(key));
                pinned.sort();
                assert_eq!(traced, pinned, "{name}: {id} {actor} instances");
                let pairs = instance_pairs(&bytes, &points, &actor.parse()?)
                    .with_context(|| format!("{name}: {id} {actor}"))?;
                let output =
                    |key: &InstanceKey| captures.get(&key.to_string()).map(|c| &c["output"]);
                let outputs: Vec<&Value> = pairs
                    .iter()
                    .map(|(_, exit)| output(exit))
                    .collect::<Option<_>>()
                    .context("an exit without a capture")?;
                for (entry, exit) in &pairs {
                    let pair = output(entry).zip(output(exit));
                    let (entry, exit) = pair.context("a pair without a capture")?;
                    changed.extend(changed_keys(&present, entry, exit));
                }
                for path in &present {
                    let found = outputs.iter().any(|output| output.get(path).is_some());
                    assert!(found, "{name}: {id} {actor} writes {path} at no exit");
                }
                for table in &absent {
                    let found = outputs
                        .iter()
                        .filter_map(|output| output.as_object())
                        .flat_map(|output| output.keys())
                        .find(|path| at_or_under(path, table));
                    assert!(
                        found.is_none(),
                        "{name}: {id} {actor} writes {found:?} at an exit"
                    );
                }
            }
        }
        let unchanged: Vec<&String> = present.iter().filter(|p| !changed.contains(p)).collect();
        assert!(
            unchanged.is_empty(),
            "{name}: {unchanged:?} hold their entry value at every exit"
        );
    }
    Ok(())
}

#[test]
fn every_fixture_mechanic_is_mapped_to_cases_that_differ_from_their_control() -> Result<()> {
    let mechanics = toml_json(&root().join("tests/crosscheck/meta/mechanics.toml"))?;
    Schema::load(&root(), "mechanics.v1")?.validate(&mechanics)?;
    let mut named: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for entry in fs::read_dir(root().join("tests/crosscheck/fixtures/L4"))? {
        let fixture = toml_json(&entry?.path())?;
        let id = text(&fixture, "id")?;
        for mechanic in strings(&fixture["mechanics"])? {
            named.entry(mechanic).or_default().insert(id.to_owned());
        }
    }
    let active = active_l4()?;
    let mut mapped = BTreeSet::new();
    for mechanic in mechanics["mechanic"].as_array().context("no mechanics")? {
        let id = text(mechanic, "id")?;
        assert!(mapped.insert(id.to_owned()), "{id} is mapped twice");
        let cases = mechanic["cases"].as_array().context("no cases")?;
        let fixtures = cases
            .iter()
            .map(|case| text(case, "fixture").map(str::to_owned))
            .collect::<Result<BTreeSet<String>>>()?;
        assert_eq!(fixtures.len(), cases.len(), "{id}: a fixture has two cases");
        assert_eq!(
            Some(&fixtures),
            named.get(id),
            "{id}: the cases must be exactly the fixtures that name it"
        );
        for case in cases {
            let (fixture, control) = (text(case, "fixture")?, text(case, "control")?);
            assert!(active.contains(control), "{id}: {control} is not active");
            assert!(
                player_outputs_differ(&root(), fixture, control)?,
                "{id}: {fixture} and its control {control} have the same output"
            );
        }
    }
    let unmapped: Vec<&String> = named.keys().filter(|id| !mapped.contains(*id)).collect();
    assert!(unmapped.is_empty(), "unmapped mechanics: {unmapped:?}");
    Ok(())
}
