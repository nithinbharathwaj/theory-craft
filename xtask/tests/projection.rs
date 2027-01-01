//! The typed outputs of `crates/core/stats/outputs.toml` against the committed L4 goldens (PLAN
//! M1-03):
//!
//! - every key a fixture slice asserts is a declared stat of the Lua type PoB writes;
//! - every table prefix PoB writes is declared, and every path under a closed prefix is a
//!   declared field or stat;
//! - forward projection: each fixture's `expect_collection` entries, in their declared order,
//!   are built as typed values, projected, and compared with the golden path by path and index
//!   by index; a planted index swap is detected. A fixture with no skill in Full DPS and no
//!   `expect_collection` projects PoB's empty `SkillDPS`, and its empty `OffHand` table when the
//!   default attack is the main skill. An entry's name,
//!   count, trigger and source come from the fixture; its `dps`, and every hand stat, come from
//!   the golden until the engine computes them (PLAN M1-15), so the test pins the shape, order
//!   and identity of the output, not those values.
//!
// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use tc_core::budget::RequestBudget;
use tc_core::canon::{self, CanonValue};
use tc_core::stats::{
    Closure, Hand, HandStat, OutStat, OutValue, Prefix, Projection, SkillDpsEntry, ValueKind,
};
use tc_crosscheck::pin_divergences::digest;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn toml_file(rel: &str) -> toml::Table {
    toml::from_str(&fs::read_to_string(root().join(rel)).unwrap()).unwrap()
}

/// A flattened output: each typed path and its canon leaf.
type Flat = BTreeMap<String, CanonValue>;

fn flatten(table: &CanonValue) -> Flat {
    let flat = canon::flatten(table).unwrap();
    let flat = flat.into_iter();
    flat.map(|(path, leaf)| (path.as_str().to_owned(), leaf.clone()))
        .collect()
}

fn budget() -> RequestBudget {
    RequestBudget::default()
}

/// The flattened projection of `output`.
fn canon_of(output: &Projection) -> Flat {
    flatten(&output.to_canon(&mut budget()).unwrap())
}

/// The player output of a fixture's committed `golden.json`, decoded as canon.
fn golden(id: &str) -> Flat {
    let path = root().join(format!("tests/crosscheck/golden/L4/{id}/golden.json"));
    let golden: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let output = serde_json::to_vec(&golden["actors"]["player"]["output"]).unwrap();
    flatten(&canon::decode_flat(&output).unwrap())
}

/// The ids of the active L4 fixtures.
fn active_fixtures() -> Vec<String> {
    let inventory = toml_file("tests/crosscheck/fixtures-inventory/fixtures.toml");
    let entries = inventory["fixture"].as_array().unwrap().iter();
    let active = entries
        .filter(|entry| entry["level"].as_str() == Some("L4"))
        .filter(|entry| entry["status"].as_str() == Some("active"));
    active
        .map(|entry| entry["id"].as_str().unwrap().to_owned())
        .collect()
}

fn strings(value: Option<&toml::Value>) -> Vec<String> {
    let items = value
        .and_then(toml::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    items
        .iter()
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

/// The fixture slices of the M1 tasks.
fn m1_slices() -> Vec<toml::Table> {
    let dir = root().join("tests/crosscheck/fixtures-inventory/slices");
    let mut slices: Vec<toml::Table> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("M1-")
        })
        .map(|path| toml::from_str(&fs::read_to_string(path).unwrap()).unwrap())
        .collect();
    slices.retain(|slice| slice.contains_key("fixtures"));
    assert!(slices.len() >= 5, "{} M1 fixture slices", slices.len());
    slices
}

/// Whether `leaf` is a value of Lua type `kind`: a label holds a number or a string.
fn fits(kind: ValueKind, leaf: &CanonValue) -> bool {
    matches!(
        (kind, leaf),
        (ValueKind::Number, CanonValue::Number(_))
            | (ValueKind::Bool, CanonValue::Bool(_))
            | (ValueKind::Label, CanonValue::Number(_) | CanonValue::Str(_))
    )
}

#[test]
fn fits_admits_a_number_or_a_string_for_a_label_only() {
    let (zero, text) = (CanonValue::Number(0.0), CanonValue::Str("0".into()));
    assert!(fits(ValueKind::Label, &zero) && fits(ValueKind::Label, &text));
    assert!(!fits(ValueKind::Label, &CanonValue::Bool(true)));
    assert!(fits(ValueKind::Number, &zero) && !fits(ValueKind::Number, &text));
    assert!(!fits(ValueKind::Bool, &zero));
}

#[test]
fn every_applicable_slice_key_is_a_declared_stat_of_the_type_pob_writes() {
    for slice in m1_slices() {
        let name = slice["name"].as_str().unwrap();
        let keys = [strings(slice.get("keys")), strings(slice.get("exact_keys"))].concat();
        let outputs: Vec<Flat> = strings(slice.get("fixtures"))
            .iter()
            .map(|id| golden(id))
            .collect();
        for key in keys {
            let stat = key.strip_prefix('/').and_then(OutStat::from_pob);
            let stat = stat.unwrap_or_else(|| panic!("{name}: {key} is not a declared OutStat"));
            for output in &outputs {
                let leaf = &output[&key];
                assert!(fits(stat.kind(), leaf), "{name}: {key}: {leaf:?}");
            }
        }
        for key in strings(slice.get("absent_keys")) {
            if let Some(prefix) = key.strip_prefix('/').and_then(Prefix::find) {
                assert_eq!(prefix.closure, Closure::Closed, "{name}: {key}");
            }
        }
    }
}

/// The tables that hold the source of each highest attribute requirement, and the identity
/// fields golden.json writes into them (crosscheck.md §5.1).
const REQUIREMENT_SOURCES: [&str; 3] = ["ReqStrItem", "ReqDexItem", "ReqIntItem"];
const REQUIREMENT_FIELDS: [&str; 3] = ["source", "slot", "skill_id"];

/// The fields of a `SkillDPS` entry, as the projection of an entry with every field set shows.
fn skill_dps_fields() -> Vec<String> {
    let text = Some("x".to_owned());
    let entry = SkillDpsEntry {
        name: String::new(),
        dps: 0.0,
        count: 0.0,
        trigger: text.clone(),
        skill_part: text.clone(),
        source: text,
    };
    let mut output = Projection::default();
    output.set_skill_dps(&[entry], &mut budget()).unwrap();
    let flat = canon_of(&output);
    flat.keys()
        .map(|path| path.rsplit('/').next().unwrap().to_owned())
        .collect()
}

#[test]
fn every_table_prefix_pob_writes_is_declared_with_declared_paths_under_it() {
    let fields = skill_dps_fields();
    let mut diverging = BTreeSet::new();
    for id in active_fixtures() {
        for (path, leaf) in golden(&id) {
            let keys: Vec<&str> = path.split('/').skip(1).collect();
            let table = matches!(leaf, CanonValue::Empty) || keys.len() > 1;
            if !table {
                continue;
            }
            let declared = Prefix::find(keys[0]).is_some()
                && match keys[..] {
                    ["SkillDPS", index, field] => {
                        index.starts_with('#') && fields.iter().any(|f| f == field)
                    }
                    [source, field] if REQUIREMENT_SOURCES.contains(&source) => {
                        REQUIREMENT_FIELDS.contains(&field)
                    }
                    [hand, stat] => {
                        Hand::ALL.iter().any(|h| h.pob_name() == hand)
                            && HandStat::from_pob(stat).is_some()
                    }
                    [_] => true,
                    _ => false,
                };
            if !declared {
                diverging.insert(path);
            }
        }
    }
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    if let Err(drift) = known
        .check("projection.prefixes")
        .unwrap()
        .verify(diverging)
    {
        panic!("{drift}");
    }
}

/// One fixture's declared collections, read from its TOML, never from its golden.
struct Expected {
    id: String,
    /// `SkillDPS` entries in declared order, with `dps` unset (`NaN`) until read from the golden.
    skill_dps: Option<Vec<SkillDpsEntry>>,
    /// The hand tables whose stats are read from the golden.
    hands: Vec<Hand>,
    /// The hand tables PoB writes empty.
    empty_hands: Vec<Hand>,
}

/// The gem name and count of a socket group paste, `<name> <level>/<quality> … <count>`.
fn paste_gem(paste: &str) -> (String, f64) {
    let words: Vec<&str> = paste.split_whitespace().collect();
    let level = words.iter().position(|word| word.contains('/')).unwrap();
    (
        words[..level].join(" "),
        words.last().unwrap().parse().unwrap(),
    )
}

fn optional_text(entry: &toml::Value, key: &str) -> Option<String> {
    entry
        .get(key)
        .map(|value| value.as_str().unwrap().to_owned())
}

/// The `SkillDPS` entry `entry` of `expect_collection` declares.
fn declared_entry(id: &str, entry: &toml::Value, skills: &[toml::Value]) -> SkillDpsEntry {
    assert!(
        entry.get("part").is_none(),
        "{id}: no skill part name to project yet"
    );
    let (name, count) = match entry.get("name") {
        // Behaviour reference: Calcs.lua calcs.calcFullDPS: every named entry has count 1.
        Some(name) => (name.as_str().unwrap().to_owned(), 1.0),
        None => {
            let group = usize::try_from(entry["group"].as_integer().unwrap()).unwrap();
            let (name, count) = paste_gem(skills[group - 1]["paste"].as_str().unwrap());
            let skill_id = entry["skill_id"].as_str().unwrap();
            assert!(
                skill_id.starts_with(&name.replace(' ', "")),
                "{id}: {skill_id} is not {name}"
            );
            (name, count)
        }
    };
    SkillDpsEntry {
        name,
        dps: f64::NAN,
        count,
        trigger: optional_text(entry, "trigger"),
        skill_part: optional_text(entry, "skill_part"),
        source: optional_text(entry, "source"),
    }
}

fn expected(id: &str) -> Option<Expected> {
    let fixture = toml_file(&format!("tests/crosscheck/fixtures/L4/{id}.toml"));
    let skills = fixture["skills"].as_array().unwrap();
    let full_dps = skills.iter().any(|skill| {
        skill
            .get("full_dps")
            .is_some_and(|on| on.as_bool() == Some(true))
    });
    let Some(collections) = fixture.get("expect_collection") else {
        // Without Full DPS, PoB writes an empty `SkillDPS`. The main skill, the default attack,
        // fills only its main hand, unless the tree grants a skill, which PoB makes the main
        // skill, or a skill is main; the fixture declares neither skill's hands.
        let items = fixture.get("items").and_then(toml::Value::as_array);
        let granted = strings(fixture.get("mechanics")).contains(&"tree.granted_skills".to_owned())
            || items.into_iter().flatten().any(|item| {
                let raw = item.get("raw").and_then(toml::Value::as_str);
                raw.is_some_and(|raw| raw.lines().any(|line| line.starts_with("Grants Skill:")))
            });
        let main = skills.iter().any(|skill| {
            skill
                .get("main")
                .is_some_and(|on| on.as_bool() == Some(true))
        });
        let (hands, empty_hands) = if granted || main {
            (Vec::new(), Vec::new())
        } else {
            (vec![Hand::MainHand], vec![Hand::OffHand])
        };
        return (!full_dps).then(|| Expected {
            id: id.to_owned(),
            skill_dps: Some(Vec::new()),
            hands,
            empty_hands,
        });
    };
    let skill_dps = match collections.get("SkillDPS") {
        Some(entries) => {
            let entries = entries.as_array().unwrap().iter();
            Some(
                entries
                    .map(|entry| declared_entry(id, entry, skills))
                    .collect(),
            )
        }
        None => (!full_dps).then(Vec::new),
    };
    let hands = collections.get("Hand").map(|entries| {
        let entries = entries.as_array().unwrap().iter();
        let names = entries.map(|entry| entry["hand"].as_str().unwrap());
        names
            .map(|name| {
                *Hand::ALL
                    .iter()
                    .find(|hand| hand.pob_name() == name)
                    .unwrap()
            })
            .collect()
    });
    Some(Expected {
        id: id.to_owned(),
        skill_dps,
        hands: hands.unwrap_or_default(),
        empty_hands: Vec::new(),
    })
}

fn text(leaf: Option<&CanonValue>) -> Option<String> {
    match leaf? {
        CanonValue::Str(text) => Some(text.clone()),
        other => panic!("{other:?} is not a string"),
    }
}

fn number(leaf: Option<&CanonValue>) -> f64 {
    match leaf {
        Some(CanonValue::Number(value)) => *value,
        other => panic!("{other:?} is not a number"),
    }
}

/// The golden entry index of each declared entry: the k-th declared entry with an identity is
/// the k-th golden entry with it. Identity is a label, not a key, so entries may share one.
fn golden_indices(expected: &[SkillDpsEntry], golden: &Flat) -> Vec<usize> {
    let field = |n: usize, name: &str| golden.get(&format!("/SkillDPS/#{n}/{name}"));
    let entries = (1..).take_while(|&n| field(n, "name").is_some()).count();
    let mut used: Vec<usize> = Vec::new();
    expected
        .iter()
        .map(|entry| {
            let identity = entry.identity();
            let n = (1..=entries).find(|&n| {
                !used.contains(&n)
                    && text(field(n, "name")).as_deref() == Some(identity.name)
                    && number(field(n, "count")).to_bits() == identity.count.to_bits()
                    && text(field(n, "trigger")).as_deref() == identity.trigger
                    && text(field(n, "skillPart")).as_deref() == identity.skill_part
            });
            let n = n.unwrap_or_else(|| panic!("{identity:?}: no golden entry left"));
            used.push(n);
            n
        })
        .collect()
}

/// The `SkillDPS` entries of `expected`, in declared order, each with the `dps` of its golden
/// entry.
fn skill_dps(expected: &[SkillDpsEntry], golden: &Flat) -> Vec<SkillDpsEntry> {
    let indices = golden_indices(expected, golden);
    let entries = expected.iter().zip(indices);
    entries
        .map(|(entry, n)| SkillDpsEntry {
            dps: number(golden.get(&format!("/SkillDPS/#{n}/dps"))),
            ..entry.clone()
        })
        .collect()
}

/// The typed output of `expected`'s collections, with hand stats read from the golden by path.
fn build(expected: &Expected, entries: &[SkillDpsEntry], golden: &Flat) -> Projection {
    let mut output = Projection::default();
    if expected.skill_dps.is_some() {
        output.set_skill_dps(entries, &mut budget()).unwrap();
    }
    for &hand in &expected.empty_hands {
        output.add_hand(hand);
    }
    for &hand in &expected.hands {
        output.add_hand(hand);
        for stat in HandStat::ALL {
            let path = format!("/{}/{}", hand.pob_name(), stat.pob_name());
            if let Some(leaf) = golden.get(&path) {
                output
                    .set_hand(hand, stat, OutValue::Number(number(Some(leaf))))
                    .unwrap();
            }
        }
    }
    output
}

/// Every difference between the projection and the golden under the prefixes `expected`
/// declares: a path in one only, or a leaf whose canon bytes differ.
fn differences(expected: &Expected, output: &Projection, golden: &Flat) -> Vec<String> {
    let hands = expected.hands.iter().chain(&expected.empty_hands);
    let mut prefixes: Vec<String> = hands.map(|hand| hand.pob_name().to_owned()).collect();
    if expected.skill_dps.is_some() {
        prefixes.push(SkillDpsEntry::POB_KEY.to_owned());
    }
    let under = |path: &str| {
        prefixes.iter().any(|prefix| {
            let rest = path
                .strip_prefix('/')
                .and_then(|path| path.strip_prefix(prefix.as_str()));
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    };
    let projected = canon_of(output);
    let paths = projected
        .keys()
        .chain(golden.keys())
        .filter(|path| under(path));
    let mut paths: Vec<&String> = paths.collect();
    paths.sort();
    paths.dedup();
    let leaf = |flat: &Flat, path: &str| flat.get(path).map(canon::encode);
    paths
        .into_iter()
        .filter(|path| leaf(&projected, path) != leaf(golden, path))
        .map(|path| {
            format!(
                "{}: {path}: ours {:?}, PoB {:?}",
                expected.id,
                leaf(&projected, path),
                leaf(golden, path)
            )
        })
        .collect()
}

fn projection_fixtures() -> Vec<(Expected, Flat)> {
    let ids = active_fixtures();
    let fixtures: Vec<(Expected, Flat)> = ids
        .iter()
        .filter_map(|id| Some((expected(id)?, golden(id))))
        .collect();
    assert_eq!(
        fixtures.len(),
        ids.len(),
        "a fixture in Full DPS declares no collection"
    );
    let declared = || {
        fixtures
            .iter()
            .flat_map(|(expected, _)| expected.skill_dps.iter().flatten())
    };
    let entries = |expected: &Expected| expected.skill_dps.as_ref().map_or(0, Vec::len);
    assert!(
        fixtures.iter().any(|(expected, _)| entries(expected) >= 2),
        "no multi-entry SkillDPS"
    );
    assert!(
        declared().any(|entry| entry.source.is_some()),
        "no entry with a source"
    );
    assert!(
        fixtures
            .iter()
            .any(|(expected, _)| expected.skill_dps.as_ref().is_some_and(Vec::is_empty)),
        "no empty SkillDPS"
    );
    assert!(
        fixtures
            .iter()
            .any(|(expected, _)| expected.hands.contains(&Hand::MainHand)),
        "no MainHand table"
    );
    fixtures
}

/// The number of projected paths under `/<prefix>`.
fn paths_under(projected: &Flat, prefix: &str) -> usize {
    let prefix = format!("/{prefix}");
    let under = projected.keys().filter(|path| {
        path.strip_prefix(&prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    });
    under.count()
}

#[test]
fn forward_projection_of_declared_collections_equals_the_golden() {
    let (mut diverging, mut details) = (Vec::new(), Vec::new());
    for (expected, golden) in projection_fixtures() {
        let declared = expected.skill_dps.as_deref().unwrap_or_default();
        let output = build(&expected, &skill_dps(declared, &golden), &golden);
        let declared_only = |(path, _): &(&String, &CanonValue)| {
            let keys: Vec<&str> = path.split('/').skip(1).collect();
            let hand = |name: &str| Hand::ALL.iter().any(|hand| hand.pob_name() == name);
            !matches!(keys[..], [name, stat] if hand(name) && HandStat::from_pob(stat).is_none())
        };
        let golden: Flat = (golden.iter().filter(declared_only))
            .map(|(path, leaf)| (path.clone(), leaf.clone()))
            .collect();
        let mut tables: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for difference in differences(&expected, &output, &golden) {
            let path = difference.split(": ").nth(1).unwrap_or_default();
            let table = path.split('/').nth(1).unwrap_or_default().to_owned();
            tables.entry(table).or_default().push(difference);
        }
        let digests = (tables.iter())
            .map(|(table, lines)| format!("{}: /{table}: {}", expected.id, digest(lines)));
        diverging.extend(digests);
        details.extend(tables.into_values().flatten());
        let projected = canon_of(&output);
        let id = &expected.id;
        for hand in &expected.hands {
            let table = format!("/{}", hand.pob_name());
            let stats = paths_under(&projected, hand.pob_name());
            if stats == 0 || projected.contains_key(&table) {
                diverging.push(format!("{id}: {table} holds no stat"));
            }
        }
        for hand in &expected.empty_hands {
            let table = format!("/{}", hand.pob_name());
            if projected.get(&table) != Some(&CanonValue::Empty) {
                diverging.push(format!("{id}: {table} is not empty"));
            }
        }
        if let Some(declared) = &expected.skill_dps {
            // Every entry projects at least its name, count and dps; an empty list, one path.
            let floor = if declared.is_empty() {
                1
            } else {
                3 * declared.len()
            };
            let fields = paths_under(&projected, SkillDpsEntry::POB_KEY);
            if fields < floor {
                diverging.push(format!("{id}: {fields} SkillDPS paths"));
            }
        }
    }
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    if let Err(drift) = known.check("projection.forward").unwrap().verify(diverging) {
        panic!("{drift}{details:#?}");
    }
}

#[test]
fn forward_projection_matches_a_repeated_identity_by_occurrence() {
    let entry = |dps: f64| SkillDpsEntry {
        name: "Spark".to_owned(),
        dps,
        count: 1.0,
        trigger: None,
        skill_part: None,
        source: None,
    };
    let mut output = Projection::default();
    output
        .set_skill_dps(&[entry(1.0), entry(2.0)], &mut budget())
        .unwrap();
    let golden = canon_of(&output);
    let declared = [entry(f64::NAN), entry(f64::NAN)];
    assert_eq!(golden_indices(&declared, &golden), [1, 2]);
    assert_eq!(skill_dps(&declared, &golden), [entry(1.0), entry(2.0)]);
}

#[test]
fn forward_projection_detects_a_planted_index_swap() {
    let fixtures = projection_fixtures();
    let (expected, golden) = fixtures
        .iter()
        .find(|(expected, _)| {
            expected
                .skill_dps
                .as_ref()
                .is_some_and(|entries| entries.len() >= 2)
        })
        .unwrap();
    let mut entries = skill_dps(expected.skill_dps.as_deref().unwrap(), golden);
    entries.swap(0, 1);
    let differences = differences(expected, &build(expected, &entries, golden), golden);
    assert!(
        differences
            .iter()
            .any(|difference| difference.contains(": /SkillDPS/#1/name: ")),
        "{differences:#?}"
    );
}
