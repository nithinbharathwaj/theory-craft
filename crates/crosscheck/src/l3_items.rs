//! Eval kind `l3-items` (docs/design/crosscheck.md §8.3): reads every L3 item's text with
//! `tc-item` and compares the fields PoB parsed from it, field by field: the item's `parsed`
//! fields and, for each mod line the item's selections include, its text, section, range,
//! flags, tags and selection lists. Mods are not compared here.
//!
//! The corpus (`.cache/harness/gen_l3/items.jsonl`) is not committed:
//! `cargo xtask harness run gen_l3 L4` generates it.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value, json};
use tc_core::RequestBudget;
use tc_item::{AffixRange, BaseCatalog, IdSet, Item, Limits, ModLine, Section};

use crate::Error;

const CORPUS: &str = ".cache/harness/gen_l3/items.jsonl";

/// The line fields compared, as the corpus names them.
const LINE_FIELDS: [&str; 9] = [
    "bases", "flags", "groups", "line", "range", "section", "tags", "variants", "versions",
];

/// One corpus record: the fields read here.
#[derive(Debug, Deserialize)]
struct Record {
    id: String,
    raw: String,
    parsed: Map<String, Value>,
    lines: Vec<Map<String, Value>>,
}

/// How one source of records scored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Score {
    /// Records from the source.
    pub records: usize,
    /// Records whose every field matched.
    pub exact: usize,
    /// Fields compared.
    pub fields: usize,
    /// Fields that matched.
    pub matched: usize,
    /// Of [`Self::fields`], the item fields, outside its lines.
    pub item_fields: usize,
    /// Of [`Self::matched`], the item fields.
    pub item_matched: usize,
    /// Mismatched fields by name, `lines/<field>` for a line's.
    pub misses: BTreeMap<String, usize>,
    /// The first records that did not match exactly, each with its first mismatched field.
    pub examples: Vec<String>,
}

impl Score {
    /// The share of fields that matched, from 0 to 1; 1 when none were compared.
    #[must_use]
    pub fn ratio(&self) -> f64 {
        share(self.matched, self.fields)
    }
}

/// `part` of `whole`, from 0 to 1; 1 when `whole` is 0.
fn share(part: usize, whole: usize) -> f64 {
    let count = |n: usize| u32::try_from(n).map_or(f64::from(u32::MAX), f64::from);
    if whole == 0 {
        1.0
    } else {
        count(part) / count(whole)
    }
}

/// The scores keyed by source: `unique`, `rare` or `fixture`.
pub type Scores = BTreeMap<String, Score>;

/// The share of fields that must match for the kind to pass (PLAN M2-28).
pub const FLOOR: f64 = 0.95;

/// At most this many example records per source.
const EXAMPLES: usize = 5;

/// Scores the corpus under the repository `root` against the bases of `bases`.
///
/// # Errors
///
/// [`Error::Io`] when the corpus cannot be read and [`Error::Invalid`] for a malformed record.
pub fn score_repo(root: &Path, bases: &BaseCatalog<'_>) -> Result<Scores, Error> {
    let path = root.join(CORPUS);
    let text = fs::read_to_string(&path)
        .map_err(|e| Error::io(format!("reading {}", path.display()), e))?;
    score(&text, bases)
}

/// Scores the JSON-lines corpus `text`.
///
/// # Errors
///
/// [`Error::Invalid`] for a malformed record.
pub fn score(text: &str, bases: &BaseCatalog<'_>) -> Result<Scores, Error> {
    let mut scores = Scores::new();
    for line in text.lines() {
        let record: Record =
            serde_json::from_str(line).map_err(|_| Error::invalid("l3-items record", line))?;
        let source = record.id.split(':').next().unwrap_or_default().to_owned();
        let score = scores.entry(source).or_default();
        score.records += 1;
        let budget = &mut RequestBudget::default();
        let ours = tc_item::parse(&record.raw, bases, &Limits::default(), budget).ok();
        let first_miss = compare(&record, ours.as_ref(), score);
        match first_miss {
            None => score.exact += 1,
            Some(field) if score.examples.len() < EXAMPLES => {
                score.examples.push(format!("{} ({field})", record.id));
            }
            Some(_) => {}
        }
    }
    Ok(scores)
}

/// Compares one record, adding to `score`; the first mismatched field, if any.
fn compare(record: &Record, ours: Option<&Item>, score: &mut Score) -> Option<String> {
    let mut first = None;
    let mut tally = |name: String, hit: bool, score: &mut Score| {
        score.fields += 1;
        if hit {
            score.matched += 1;
        } else {
            *score.misses.entry(name.clone()).or_default() += 1;
            first.get_or_insert(name);
        }
    };
    let parsed = ours.map(parsed_fields).unwrap_or_default();
    for (name, want) in &record.parsed {
        let hit = parsed.get(name).is_some_and(|got| same(got, want));
        score.item_fields += 1;
        score.item_matched += usize::from(hit);
        tally(name.clone(), hit, score);
    }
    let lines: Vec<Map<String, Value>> = ours
        .map(|item| {
            item.lines
                .iter()
                .filter(|l| l.active)
                .map(line_fields)
                .collect()
        })
        .unwrap_or_default();
    for at in 0..record.lines.len().max(lines.len()) {
        for field in LINE_FIELDS {
            let want = record.lines.get(at).and_then(|line| line.get(field));
            let got = lines.get(at).and_then(|line| line.get(field));
            let hit = want.zip(got).is_some_and(|(want, got)| same(got, want));
            tally(format!("lines/{field}"), hit, score);
        }
    }
    first
}

/// JSON equality with numbers compared by value, so `20` equals `20.0`.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

fn number(n: Option<f64>) -> Value {
    n.map_or(Value::Null, |n| json!(n))
}

fn ids(set: Option<&IdSet>) -> Value {
    set.map_or(Value::Null, |set| json!(set))
}

fn names(list: &[Box<str>]) -> Value {
    if list.is_empty() {
        Value::Null
    } else {
        json!(list)
    }
}

/// Our item in the shape of a record's `parsed`.
fn parsed_fields(item: &Item) -> Map<String, Value> {
    let v = &item.variants;
    let affixes = |list: &[tc_item::Affix]| {
        let affixes = list.iter().map(|a| {
            let range = match &a.range {
                None => Value::Null,
                Some(AffixRange::All(r)) => json!(r),
                Some(AffixRange::PerRoll(rolls)) => json!(rolls),
            };
            json!({"fractured": a.fractured, "modId": &*a.mod_id, "range": range})
        });
        Value::Array(affixes.collect())
    };
    let s = &item.state;
    let mut fields = json!({
        "base": &*item.base, "baseList": names(&v.bases), "baseName": &*item.base_name,
        "classRestriction": item.class_restriction.as_deref(), "corrupted": s.corrupted,
        "crafted": s.crafted, "desecrated": s.desecrated, "doubleCorrupted": s.double_corrupted,
        "fractured": s.fractured, "itemLevel": number(item.item_level),
        "itemSocketCount": item.sockets, "jewelRadiusLabel": item.jewel_radius_label.as_deref(),
        "jewelSocketCount": item.jewel_sockets, "league": item.league.as_deref(),
        "limit": number(item.limit), "mirrored": s.mirrored, "mutated": s.mutated,
        "name": &*item.name, "namePrefix": &*item.name_prefix, "nameSuffix": &*item.name_suffix,
        "prefixes": affixes(&item.prefixes), "quality": number(item.quality),
        "rarity": item.rarity.name(), "runes": &item.runes, "sanctified": s.sanctified,
        "selectedBase": v.selected_base, "selectedVersion": v.selected_version,
        "suffixes": affixes(&item.suffixes), "title": item.title.as_deref(),
        "variant": v.selected, "variantList": names(&v.names), "versionList": names(&v.versions),
        "variantGroupSelections": if v.groups.is_empty() { Value::Null } else {
            Value::Object(v.groups.iter().map(|(g, s)| (g.to_string(), json!(s))).collect())
        },
    });
    let map = fields
        .as_object_mut()
        .map(std::mem::take)
        .unwrap_or_default();
    let mut map = map;
    for (slot, name) in ["", "2", "3", "4", "5"].iter().enumerate() {
        let alt = v.alternates.get(slot).copied().flatten();
        map.insert(format!("variantAlt{name}"), json!(alt));
    }
    map
}

/// One of our mod lines in the shape of a record's line.
fn line_fields(line: &ModLine) -> Map<String, Value> {
    let section = match line.section {
        Section::Enchant => "enchant",
        Section::Rune => "rune",
        Section::ClassRequirement => "classRequirement",
        Section::Implicit => "implicit",
        Section::Explicit => "explicit",
    };
    let flags: Vec<&str> = line.flags.iter().map(|f| f.name()).collect();
    let sel = &line.selection;
    let fields = json!({
        "bases": ids(sel.bases.as_ref()), "flags": flags, "groups": ids(sel.groups.as_ref()),
        "line": &*line.text, "range": number(line.range), "section": section,
        "tags": &line.tags, "variants": ids(sel.variants.as_ref()),
        "versions": ids(sel.versions.as_ref()),
    });
    match fields {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// The share of all sources' fields that matched, from 0 to 1.
#[must_use]
pub fn ratio(scores: &Scores) -> f64 {
    let (fields, matched) = scores
        .values()
        .fold((0, 0), |(f, m), s| (f + s.fields, m + s.matched));
    share(matched, fields)
}

/// One line per source: records, exact records, the field ratio and the most missed fields.
#[must_use]
pub fn report(scores: &Scores) -> String {
    let mut out = format!(
        "{:<8} {:>7} {:>6} {:>8} {:>8}  most missed\n",
        "source", "records", "exact", "item", "fields"
    );
    for (source, score) in scores {
        let mut misses: Vec<(&String, &usize)> = score.misses.iter().collect();
        misses.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        let shown: Vec<String> = misses
            .iter()
            .take(6)
            .map(|(f, n)| format!("{f}={n}"))
            .collect();
        out.push_str(&format!(
            "{source:<8} {:>7} {:>6} {:>7.2}% {:>7.2}%  {}\n",
            score.records,
            score.exact,
            share(score.item_matched, score.item_fields) * 100.0,
            score.ratio() * 100.0,
            shown.join(" ")
        ));
        for example in &score.examples {
            out.push_str(&format!("         {example}\n"));
        }
    }
    let (fields, matched) = scores
        .values()
        .fold((0, 0), |(f, m), s| (f + s.item_fields, m + s.item_matched));
    out.push_str(&format!(
        "item fields {:.2}%, all fields {:.2}%\n",
        share(matched, fields) * 100.0,
        ratio(scores) * 100.0
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tc_data::ItemBase;

    fn bases() -> Vec<ItemBase> {
        serde_json::from_str(r#"[{"id":"Belt1","name":"Fine Belt","req":{},"type":"Belt"}]"#)
            .unwrap()
    }

    fn record(id: &str, name: &str, line: &str) -> String {
        let raw = format!("Rarity: RARE\\n{name}\\nFine Belt\\nImplicits: 0\\n{line}");
        let line = format!(
            r#"{{"bases":null,"flags":[],"groups":null,"line":"{line}","range":0.5,"section":"explicit","tags":[],"variants":null,"versions":null}}"#
        );
        format!(
            r#"{{"id":"{id}","raw":"{raw}","lines":[{line}],"parsed":{{"name":"{name}, Fine Belt","rarity":"RARE","itemLevel":null}}}}"#
        )
    }

    #[test]
    fn score_counts_matched_fields_per_source_and_names_misses() {
        let bases = bases();
        let catalog = BaseCatalog::new(&bases);
        let matching = record("rare:A", "A", "+5 to Strength");
        let mut differing = record("unique:B", "B", "+5 to Strength");
        differing = differing.replace(r#""line":"+5 to Strength""#, r#""line":"+6 to Strength""#);
        let scores = score(&format!("{matching}\n{differing}\n"), &catalog).unwrap();
        let rare = &scores["rare"];
        assert_eq!(
            (rare.records, rare.exact, rare.fields, rare.matched),
            (1, 1, 12, 12)
        );
        assert_eq!((rare.item_fields, rare.item_matched), (3, 3));
        let unique = &scores["unique"];
        assert_eq!((unique.records, unique.exact, unique.matched), (1, 0, 11));
        assert_eq!(
            unique.misses,
            BTreeMap::from([("lines/line".to_owned(), 1)])
        );
        assert_eq!(unique.examples, ["unique:B (lines/line)"]);
        assert!((ratio(&scores) - 23.0 / 24.0).abs() < 1e-12);
    }

    #[test]
    fn score_counts_every_field_of_an_unreadable_item_and_rejects_bad_records() {
        let bases = bases();
        let catalog = BaseCatalog::new(&bases);
        let unknown = record("rare:C", "C", "+5 to Strength").replace("Fine Belt\\n", "");
        let scores = score(&unknown, &catalog).unwrap();
        assert_eq!((scores["rare"].fields, scores["rare"].matched), (12, 0));
        assert!(matches!(score("{", &catalog), Err(Error::Invalid { .. })));
    }

    #[test]
    fn numbers_compare_by_value() {
        assert!(same(&json!(20), &json!(20.0)));
        assert!(same(&json!({"a": [1, 2.0]}), &json!({"a": [1.0, 2]})));
        assert!(!same(&json!({"a": 1}), &json!({"a": 1, "b": 2})));
        assert!(!same(&json!("1"), &json!(1)));
    }
}
