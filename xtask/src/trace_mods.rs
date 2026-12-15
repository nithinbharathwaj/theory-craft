//! `cargo xtask trace mods`: decodes every runtime mod of the committed L4 goldens with the typed
//! model, the setup mods of each `mods.json` and the ModDb and ModList layers of each `trace.v2`
//! object pool, and fails if any tag falls back to `UnexpectedShape` or any mod does not
//! round-trip (design note 0011 §4, §5; PLAN M3-23).
//!
//! A mod whose tags have a gap is counted, and its tags are checked in their order without the
//! gap: their payloads do not depend on their slots.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use tc_core::canon::{self, CanonKey, CanonValue, IntKey, TypedPath};

use crate::crosscheck::Inventory;
use crate::model_roundtrip::{Problem, Report, counts};

/// Where a `mods.json` keeps each setup mod.
const SETUP_MODS: &str = "/actors/*/layers/*/mods/*/*";
/// Where the data of a pooled ModDb keeps each mod.
const MOD_DB_MODS: &str = "/mods/*/*";

/// Runs the recount over the repository at `root`, prints it and fails on any failure.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    ensure!(args.is_empty(), "usage: cargo xtask trace mods");
    let recount = recount(root)?;
    print!("{recount}");
    ensure!(
        recount.report.failures.is_empty(),
        "{} runtime mod problem(s)",
        recount.report.failures.len()
    );
    Ok(())
}

/// The outcome of a recount.
#[derive(Debug, Default)]
pub struct Recount {
    /// The decoded mods, their tags and every failure, as the model round trip counts them.
    pub report: Report,
    /// Mods read from the setup layers of `mods.json`.
    pub setup: usize,
    /// Mods read from the layers of `trace.v2` object pools.
    pub state: usize,
    /// The `trace.v2` documents read.
    pub traces: usize,
    /// Mods whose tag slots have a gap.
    pub gapped: usize,
    /// `UnexpectedShape` tags by `<tag type>.<field>`.
    pub shapes: BTreeMap<String, usize>,
}

/// Recounts the runtime mods of every active L4 fixture of the repository at `root`.
pub fn recount(root: &Path) -> Result<Recount> {
    let mut recount = Recount::default();
    for id in Inventory::load(root)?.active_l4() {
        let dir = format!("tests/crosscheck/golden/L4/{id}");
        let mods = format!("{dir}/mods.json");
        let text = fs::read(root.join(&mods)).with_context(|| format!("reading {mods}"))?;
        let doc = canon::decode(&text).with_context(|| format!("{mods} is not canon"))?;
        for (path, value) in tc_datagen::values_at(&doc, SETUP_MODS) {
            recount.setup += 1;
            recount.check(value, &path, &mods)?;
        }
        let trace = format!("{dir}/trace.json");
        let text = fs::read(root.join(&trace)).with_context(|| format!("reading {trace}"))?;
        let doc: Value =
            serde_json::from_slice(&text).with_context(|| format!("{trace} is not JSON"))?;
        if doc["schema"] == "trace.v2" {
            recount.traces += 1;
            recount.check_objects(&doc["objects"], &trace)?;
        }
    }
    Ok(recount)
}

impl Recount {
    /// Checks the mods of every ModDb and ModList in the object pool `objects` of `file`.
    fn check_objects(&mut self, objects: &Value, file: &str) -> Result<()> {
        let Some(objects) = objects.as_object() else {
            bail!("{file} has no object pool");
        };
        for (id, object) in objects {
            let Some(data) = object.get("data") else {
                bail!("{file} object {id} has no data");
            };
            let data = canon::decode(data.to_string().as_bytes())
                .with_context(|| format!("{file} object {id} is not canon"))?;
            let at = TypedPath::default()
                .join(&CanonKey::Str(id.clone()))
                .join(&CanonKey::Str("data".into()));
            for (path, item) in layer_mods(object["class"].as_str(), &data) {
                self.state += 1;
                self.check(item, &TypedPath::parse(&format!("{at}{path}"))?, file)?;
            }
        }
        Ok(())
    }

    /// Checks the mod `value` at `path` of `file`, recording each failure with the type of any
    /// tag that falls back to `UnexpectedShape`.
    fn check(&mut self, value: &CanonValue, path: &TypedPath, file: &str) -> Result<()> {
        let probe = without_gaps(value);
        if probe.is_some() {
            self.gapped += 1;
        }
        let probe = probe.as_ref().unwrap_or(value);
        let first = self.report.failures.len();
        self.report
            .check_mod(probe, &TypedPath::default(), file, 1)?;
        for failure in self.report.failures.get_mut(first..).into_iter().flatten() {
            if let Problem::UnexpectedShape(field) = &failure.problem {
                let tag = tc_datagen::values_at(probe, &failure.path);
                let kind = match tag.first().map(|(_, tag)| field_of(tag, "type")) {
                    Some(Some(CanonValue::Str(kind))) => kind.as_str(),
                    _ => "(no type)",
                };
                *self.shapes.entry(format!("{kind}.{field}")).or_default() += 1;
            }
            failure.path = format!("{path}{}", failure.path);
        }
        Ok(())
    }
}

/// The mods in the `data` of a pooled layer of `class`, with their paths in it: a ModDb's mods
/// by name, or a ModList's array part. Any other object holds none.
fn layer_mods<'a>(class: Option<&str>, data: &'a CanonValue) -> Vec<(TypedPath, &'a CanonValue)> {
    match (class, data) {
        (Some("ModDB"), _) => tc_datagen::values_at(data, MOD_DB_MODS),
        (Some("ModList"), CanonValue::Array(items)) => index_keys()
            .zip(items)
            .map(|(key, item)| (TypedPath::default().join(&key), item))
            .collect(),
        (Some("ModList"), CanonValue::Object(entries)) => entries
            .iter()
            .filter(|(key, _)| matches!(key, CanonKey::Int(_)))
            .map(|(key, item)| (TypedPath::default().join(key), item))
            .collect(),
        _ => Vec::new(),
    }
}

/// The field `name` of the table `value`.
fn field_of<'a>(value: &'a CanonValue, name: &str) -> Option<&'a CanonValue> {
    match value {
        CanonValue::Object(entries) => entries.get(&CanonKey::Str(name.to_owned())),
        _ => None,
    }
}

/// The mod table `value` with its tags renumbered `1..n` in slot order, if its slots have a gap.
fn without_gaps(value: &CanonValue) -> Option<CanonValue> {
    let CanonValue::Object(entries) = value else {
        return None;
    };
    let slots = entries.keys().filter(|key| matches!(key, CanonKey::Int(_)));
    if slots.zip(index_keys()).all(|(slot, index)| *slot == index) {
        return None;
    }
    let (tags, fields): (Vec<_>, Vec<_>) = entries
        .iter()
        .partition(|(key, _)| matches!(key, CanonKey::Int(_)));
    let tags = index_keys().zip(tags.into_iter().map(|(_, tag)| tag.clone()));
    let fields = fields
        .into_iter()
        .map(|(key, item)| (key.clone(), item.clone()));
    Some(CanonValue::Object(fields.chain(tags).collect()))
}

/// The keys `#1`, `#2`, … of a sequence. A table cannot hold 2^53 items, so every index it
/// needs has a key.
fn index_keys() -> impl Iterator<Item = CanonKey> {
    (1..).map_while(|index| IntKey::try_from(index).ok().map(CanonKey::Int))
}

impl fmt::Display for Recount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let report = &self.report;
        writeln!(
            f,
            "trace mods: {} mods ({} setup, {} state in {} trace.v2 documents), {} nested, \
             {} with gapped tags, {} failures",
            report.mods,
            self.setup,
            self.state,
            self.traces,
            report.nested,
            self.gapped,
            report.failures.len()
        )?;
        writeln!(f, "  typed tags: {}", counts(&report.typed_tags))?;
        for (reason, by_type) in &report.raw_tags {
            writeln!(f, "  {reason} tags: {}", counts(by_type))?;
        }
        writeln!(f, "  UnexpectedShape fields: {}", counts(&self.shapes))?;
        for failure in &report.failures {
            writeln!(
                f,
                "FAIL {} {}: {}",
                failure.file, failure.path, failure.problem
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tc_core::ModProblem;

    use super::*;

    fn decode(json: &str) -> CanonValue {
        canon::decode(json.as_bytes()).unwrap()
    }

    const LIFE: &str = r#""flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":5"#;

    #[test]
    fn a_gapped_mod_is_counted_and_its_tags_checked_in_slot_order() {
        let gapped = decode(&format!(
            r##"{{"#2":{{"type":"Condition","var":"A"}},"#4":{{"type":"Multiplier","var":"B"}},{LIFE}}}"##
        ));
        let probe = without_gaps(&gapped).unwrap();
        let want = decode(&format!(
            r##"{{"#1":{{"type":"Condition","var":"A"}},"#2":{{"type":"Multiplier","var":"B"}},{LIFE}}}"##
        ));
        assert_eq!(probe, want);
        assert_eq!(without_gaps(&want), None);
        assert_eq!(without_gaps(&decode(&format!("{{{LIFE}}}"))), None);
        let mut recount = Recount::default();
        recount
            .check(&gapped, &TypedPath::parse("/m").unwrap(), "f")
            .unwrap();
        assert_eq!((recount.gapped, recount.report.mods), (1, 1));
        assert!(recount.report.failures.is_empty(), "{recount}");
        assert_eq!(recount.report.typed_tags.values().sum::<usize>(), 2);
    }

    #[test]
    fn an_unexpected_shape_is_counted_by_tag_type_and_field() {
        let odd = decode(&format!(
            r##"{{"#2":{{"neg":false,"type":"Condition","var":"A"}},{LIFE}}}"##
        ));
        let mut recount = Recount::default();
        recount
            .check(&odd, &TypedPath::parse("/m").unwrap(), "f")
            .unwrap();
        assert_eq!(
            recount.shapes,
            BTreeMap::from([("Condition.neg".to_owned(), 1)])
        );
        let [failure] = recount.report.failures.as_slice() else {
            panic!("{recount}");
        };
        assert_eq!(
            (failure.file.as_str(), failure.path.as_str()),
            ("f", "/m/#1")
        );
        assert_eq!(failure.problem, Problem::UnexpectedShape("neg".into()));
    }

    #[test]
    fn layer_mods_reads_a_mod_db_by_name_and_a_mod_list_by_slot() {
        let paths = |class, data: &str| -> Vec<String> {
            let data = decode(data);
            layer_mods(class, &data)
                .iter()
                .map(|(path, _)| path.to_string())
                .collect()
        };
        let db = format!(r#"{{"mods":{{"Life":[{{{LIFE}}},{{{LIFE}}}]}},"parent":false}}"#);
        assert_eq!(
            paths(Some("ModDB"), &db),
            ["/mods/Life/#1", "/mods/Life/#2"]
        );
        let list = format!(r##"{{"#1":{{{LIFE}}},"conditions":{{"$t":"empty"}}}}"##);
        assert_eq!(paths(Some("ModList"), &list), ["/#1"]);
        assert_eq!(paths(Some("ModList"), &format!("[{{{LIFE}}}]")), ["/#1"]);
        assert!(paths(None, &db).is_empty());
    }

    /// Design note 0011 §5: at the pin the committed runtime mods fall back only on a tag's
    /// `scalar` and on an item mod's `sourceSlot`, both owned by the `Modifier` representation
    /// work. Any other kind of finding fails.
    #[test]
    fn the_committed_runtime_mods_have_only_the_known_findings() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let recount = recount(&root).unwrap();
        assert!(recount.traces > 0 && recount.state > 0, "{recount}");
        let known_shapes = ["Multiplier.scalar", "MultiplierThreshold.scalar"];
        assert!(
            recount
                .shapes
                .keys()
                .all(|shape| known_shapes.contains(&shape.as_str())),
            "{recount}"
        );
        let unknown = recount.report.failures.iter().filter(|failure| {
            let source_slot = failure.path.ends_with("/sourceSlot")
                && failure.problem == Problem::Invalid(ModProblem::UnexpectedField);
            !source_slot && failure.problem != Problem::UnexpectedShape("scalar".into())
        });
        assert_eq!(unknown.count(), 0, "{recount}");
    }
}
