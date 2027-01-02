//! Eval kind `l3-items` (docs/design/crosscheck.md §8.3): reads every L3 item's text with
//! `tc-item` and compares the fields PoB parsed from it, field by field: the item's `parsed`
//! fields, its armour and weapon data and, for each mod line the item's selections include, its
//! text, section, range, flags, tags, selection lists, mods and unparsed part. Mod lines are
//! answered in oracle mode, from the parse table gen_l3 records beside the corpus; mods are
//! compared without their source, which names the item.
//!
//! The corpus, the `.cache/harness/gen_l3/items/*.jsonl` parts read in name order, is not
//! committed: `cargo xtask harness run gen_l3 L4 L3/paste.jsonl` generates it. [`check`] holds the scores to
//! the committed [`Baseline`]: every item field at 100% unless the baseline lists its misses, and
//! the line fields' share of matches never below the baseline's.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value, json};
use tc_core::canon::CanonValue;
use tc_core::model::{ModValue, Modifier};
use tc_core::{ModSource, RequestBudget, canon};
use tc_data::{GameData, OracleModSource};
use tc_item::{
    AffixRange, ArmourData, DamageType, IdSet, Item, ItemData, Limits, LineFlag, ModLine, Section,
    WeaponData,
};

use crate::Error;

const CORPUS_DIR: &str = ".cache/harness/gen_l3/items";

/// The oracle parse table of the corpus: PoB's answer for every line its items parsed.
const PARSE_TABLE: &str = ".cache/harness/gen_l3/parse.jsonl";

/// The line fields compared, as the corpus names them.
const LINE_FIELDS: [&str; 11] = [
    "bases", "extra", "flags", "groups", "line", "mods", "range", "section", "tags", "variants",
    "versions",
];

/// One corpus record: the fields read here.
#[derive(Debug, Deserialize)]
struct Record {
    id: String,
    raw: String,
    parsed: Option<Map<String, Value>>,
    lines: Vec<Map<String, Value>>,
    #[serde(rename = "armourData", default)]
    armour_data: Value,
    #[serde(rename = "weaponData", default)]
    weapon_data: Value,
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
    /// Records whose parse reported a choice PoB may have made differently.
    pub diagnosed: usize,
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

/// The scores keyed by source: `unique`, `rare`, `fixture` or `paste`.
pub type Scores = BTreeMap<String, Score>;

/// Where the committed baseline lives, relative to the repository root.
pub const BASELINE: &str = "tests/crosscheck/acceptance/l3-items.toml";

/// The ratchet the scores are held to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Baseline {
    /// The PoB commit gen_l3 generated the corpus at, when the baseline was measured. [`check`]
    /// ignores it; the `pin.stamps` check of pin_divergences.toml compares it with the lock.
    #[serde(default)]
    pub pob_commit: Option<String>,
    /// Line fields: how many matched, of how many compared.
    pub lines: Tally,
    /// Item fields known to miss, as `<source>/<field>`, with how many records may miss each.
    #[serde(default)]
    pub item_misses: BTreeMap<String, usize>,
    /// The records of each source: the corpus may not lose any.
    #[serde(default)]
    pub records: BTreeMap<String, usize>,
}

/// A count of matched fields of those compared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tally {
    /// Fields that matched.
    pub matched: usize,
    /// Fields compared.
    pub fields: usize,
}

impl Baseline {
    /// Reads the baseline TOML `text`.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] when `text` is not a baseline.
    pub fn parse(text: &str) -> Result<Self, Error> {
        toml::from_str(text).map_err(|_| Error::invalid("l3-items baseline", text))
    }
}

/// The line fields of every source: how many matched, of how many compared.
#[must_use]
pub fn line_tally(scores: &Scores) -> Tally {
    scores.values().fold(Tally::default(), |tally, s| Tally {
        matched: tally.matched + s.matched - s.item_matched,
        fields: tally.fields + s.fields - s.item_fields,
    })
}

/// Where `scores` fall short of `baseline`, and `baseline` of `base`, the baseline the change
/// started from: an item field that misses more records than listed (none when unlisted), a
/// share of matched line fields below the one listed, or fewer records of a source than listed.
/// `base` is `None` when the change adds the baseline.
#[must_use]
pub fn check(scores: &Scores, baseline: &Baseline, base: Option<&Baseline>) -> Vec<String> {
    let mut failures = Vec::new();
    for (source, score) in scores {
        for (field, &missed) in &score.misses {
            if field.starts_with("lines/") {
                continue;
            }
            let key = format!("{source}/{field}");
            let allowed = baseline.item_misses.get(&key).copied().unwrap_or(0);
            if missed > allowed {
                failures.push(format!(
                    "item field {key}: {missed} records miss, {allowed} allowed"
                ));
            }
        }
    }
    for (source, &listed) in &baseline.records {
        let records = scores.get(source).map_or(0, |score| score.records);
        if records < listed {
            failures.push(format!(
                "source {source}: {records} records, {listed} in the baseline"
            ));
        }
    }
    if share_dropped(line_tally(scores), baseline.lines) {
        let (now, was) = (line_tally(scores), baseline.lines);
        failures.push(format!(
            "line fields: {} of {} matched, under the baseline's {} of {}",
            now.matched, now.fields, was.matched, was.fields
        ));
    }
    if let Some(base) = base {
        failures.extend(loosened(baseline, base));
    }
    failures
}

/// Where `baseline` allows more than `base` did: a listed item miss that grew or is new, a
/// lower share of matched line fields, or fewer records of a source.
fn loosened(baseline: &Baseline, base: &Baseline) -> Vec<String> {
    let mut failures = Vec::new();
    for (key, &allowed) in &baseline.item_misses {
        let before = base.item_misses.get(key).copied().unwrap_or(0);
        if allowed > before {
            failures.push(format!(
                "baseline item_misses {key}: {allowed} allowed, {before} at the base"
            ));
        }
    }
    if share_dropped(baseline.lines, base.lines) {
        let (now, was) = (baseline.lines, base.lines);
        failures.push(format!(
            "baseline lines: {} of {}, under the base's {} of {}",
            now.matched, now.fields, was.matched, was.fields
        ));
    }
    for (source, &before) in &base.records {
        let records = baseline.records.get(source).copied().unwrap_or(0);
        if records < before {
            failures.push(format!(
                "baseline records {source}: {records}, {before} at the base"
            ));
        }
    }
    failures
}

/// Whether `now`'s share of matches is below `was`'s.
fn share_dropped(now: Tally, was: Tally) -> bool {
    let widen = |n: usize| u128::try_from(n).unwrap_or(u128::MAX);
    widen(now.matched) * widen(was.fields) < widen(was.matched) * widen(now.fields)
}

/// At most this many example records per source.
const EXAMPLES: usize = 5;

/// Scores the corpus under the repository `root` against the game data `data`, in oracle
/// mode: each mod line is answered from the corpus's own parse table.
///
/// # Errors
///
/// [`Error::Io`] when the corpus or its parse table cannot be read and [`Error::Invalid`] for
/// a malformed record.
pub fn score_repo(root: &Path, data: &GameData) -> Result<Scores, Error> {
    let read = |file: &str| {
        let path = root.join(file);
        fs::read_to_string(&path).map_err(|e| Error::io(format!("reading {}", path.display()), e))
    };
    let oracle = oracle(&read(PARSE_TABLE)?)?;
    let items = ItemData::new(data);
    score(&corpus(&root.join(CORPUS_DIR))?, &items, &oracle)
}

/// The corpus parts in `dir`, its `*.jsonl` files, joined in name order.
fn corpus(dir: &Path) -> Result<String, Error> {
    let listing = |e| Error::io(format!("listing {}", dir.display()), e);
    let mut paths = fs::read_dir(dir)
        .map_err(listing)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(listing)?;
    paths.retain(|path| path.extension().is_some_and(|ext| ext == "jsonl"));
    paths.sort();
    paths.iter().try_fold(String::new(), |mut text, path| {
        let part = fs::read_to_string(path)
            .map_err(|e| Error::io(format!("reading {}", path.display()), e))?;
        text.push_str(&part);
        Ok(text)
    })
}

/// The oracle parse table of the JSON-lines `text`: `{line, mods, extra}` per line, ascending
/// by line.
///
/// # Errors
///
/// [`Error::Invalid`] for a line that is not a record, a record whose mods the domain model
/// cannot hold, or records out of order.
pub fn oracle(text: &str) -> Result<OracleModSource, Error> {
    let records = text
        .lines()
        .map(|line| {
            canon::decode(line.as_bytes()).map_err(|_| Error::invalid("l3-items parse table", line))
        })
        .collect::<Result<Vec<_>, _>>()?;
    OracleModSource::from_item_records(&records)
        .map_err(|e| Error::invalid("l3-items parse table", &format!("{e}")))
}

/// Scores the JSON-lines corpus `text`, its mod lines answered by `mods`.
///
/// # Errors
///
/// [`Error::Invalid`] for a malformed record.
pub fn score(text: &str, data: &ItemData<'_>, mods: &dyn ModSource) -> Result<Scores, Error> {
    let mut scores = Scores::new();
    for line in text.lines() {
        let mut record: Record =
            serde_json::from_str(line).map_err(|_| Error::invalid("l3-items record", line))?;
        for line in &mut record.lines {
            if let Some(mods) = line.get_mut("mods") {
                strip_sources(mods);
            }
        }
        let source = record.id.split(':').next().unwrap_or_default().to_owned();
        let score = scores.entry(source).or_default();
        score.records += 1;
        let budget = &mut RequestBudget::default();
        let ours = tc_item::parse(&record.raw, data, mods, &Limits::default(), budget).ok();
        score.diagnosed += usize::from(
            ours.as_ref()
                .is_some_and(|item| !item.diagnostics.is_empty()),
        );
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
    let Some(want_parsed) = &record.parsed else {
        let hit = ours.is_none();
        score.item_fields += 1;
        score.item_matched += usize::from(hit);
        tally("base".to_owned(), hit, score);
        return first;
    };
    let parsed = ours.map(parsed_fields).unwrap_or_default();
    for (name, want) in want_parsed {
        let hit = parsed.get(name).is_some_and(|got| same(got, want));
        score.item_fields += 1;
        score.item_matched += usize::from(hit);
        tally(name.clone(), hit, score);
    }
    let data = [
        (
            "armourData",
            &record.armour_data,
            ours.map(|i| i.armour.as_ref().map_or(Value::Null, armour_json)),
        ),
        (
            "weaponData",
            &record.weapon_data,
            ours.map(|i| i.weapon.as_ref().map_or(Value::Null, weapon_json)),
        ),
    ];
    for (name, want, got) in data {
        let hit = got.is_some_and(|got| same(&got, want));
        score.item_fields += 1;
        score.item_matched += usize::from(hit);
        tally(name.to_owned(), hit, score);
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

/// JSON equality with numbers compared by value, so `20` equals `20.0`, and zeros by sign too,
/// so `-0.0` differs from `0`.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => a.total_cmp(&b).is_eq(),
            _ => false,
        },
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
            json!({"fractured": a.flags.contains(&LineFlag::Fractured), "modId": &*a.mod_id, "range": range})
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

/// `value` without what names where a mod was read rather than what it is: the `source` of any
/// mod in it, and the key of any function, which is its path in the record.
fn strip_sources(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(strip_sources),
        Value::Object(map) => {
            map.remove("source");
            if map.contains_key("$fn") {
                map.remove("key");
            }
            map.values_mut().for_each(strip_sources);
        }
        _ => {}
    }
}

/// A mod in its canonical JSON shape, as the corpus writes it.
fn mod_json(modifier: &Modifier) -> Value {
    let mut value =
        serde_json::from_str(&canon::encode(&CanonValue::from(modifier))).unwrap_or(Value::Null);
    strip_sources(&mut value);
    value
}

/// A data value a mod sets, as JSON: numbers, booleans and strings.
fn value_json(value: &ModValue) -> Value {
    match value {
        ModValue::Number(n) => json!(n),
        ModValue::Bool(b) => json!(b),
        ModValue::Str(s) => json!(&**s),
        _ => Value::Null,
    }
}

/// Our weapon data in the shape of PoB's `weaponData[1]`: its other keys, then its typed stats
/// over them.
fn weapon_json(w: &WeaponData) -> Value {
    let mut map: Map<String, Value> = w
        .extra
        .iter()
        .map(|(key, value)| (key.to_string(), value_json(value)))
        .collect();
    let mut put = |key: &str, value: Option<f64>| {
        map.remove(key);
        if let Some(value) = value {
            map.insert(key.to_owned(), json!(value));
        }
    };
    put("AttackSpeedInc", w.attack_speed_inc);
    put("AttackRate", w.attack_rate);
    put("rangeBonus", w.range_bonus);
    put("range", w.range);
    put("ReloadSpeedInc", w.reload_speed_inc);
    put("ReloadTime", w.reload_time);
    put("CritChance", w.crit_chance);
    put("ElementalDPS", w.elemental_dps);
    put("TotalDPS", Some(w.total_dps));
    for (kind, hit) in DamageType::ALL.iter().zip(&w.damage) {
        let name = kind.name();
        put(&format!("{name}Min"), hit.min);
        put(&format!("{name}Max"), hit.max);
        put(&format!("{name}DPS"), hit.dps);
    }
    map.insert("type".to_owned(), json!(&*w.kind));
    map.insert("name".to_owned(), json!(&*w.name));
    Value::Object(map)
}

/// Our armour data in the shape of PoB's `armourData`: its other keys, then its typed defences
/// over them.
fn armour_json(a: &ArmourData) -> Value {
    let mut map: Map<String, Value> = a
        .extra
        .iter()
        .map(|(key, value)| (key.to_string(), value_json(value)))
        .collect();
    let fields = [
        ("Armour", a.armour),
        ("ArmourBase", a.armour_base),
        ("Evasion", a.evasion),
        ("EvasionBase", a.evasion_base),
        ("EvasionPerLevel", a.evasion_per_level),
        ("EnergyShield", a.energy_shield),
        ("EnergyShieldBase", a.energy_shield_base),
        ("EnergyShieldPerLevel", a.energy_shield_per_level),
        ("Ward", a.ward),
        ("WardBase", a.ward_base),
        ("WardPerLevel", a.ward_per_level),
        ("EvasionFlat", a.evasion_flat),
        ("EvasionScale", a.evasion_scale),
        ("EnergyShieldFlat", a.energy_shield_flat),
        ("EnergyShieldScale", a.energy_shield_scale),
        ("WardFlat", a.ward_flat),
        ("WardScale", a.ward_scale),
        ("BlockChance", a.block_chance),
    ];
    for (key, value) in fields {
        map.remove(key);
        if let Some(value) = value {
            map.insert(key.to_owned(), json!(value));
        }
    }
    Value::Object(map)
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
        "extra": line.extra.as_deref(), "line": &*line.text,
        "mods": line.mods.iter().map(mod_json).collect::<Vec<_>>(),
        "range": number(line.range), "section": section,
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
    let lines = line_tally(scores);
    out.push_str(&format!(
        "item fields {:.2}%, line fields {:.2}% ({} of {}), all fields {:.2}%\n",
        share(matched, fields) * 100.0,
        share(lines.matched, lines.fields) * 100.0,
        lines.matched,
        lines.fields,
        ratio(scores) * 100.0
    ));
    let diagnosed: Vec<String> = scores
        .iter()
        .filter(|(_, score)| score.diagnosed > 0)
        .map(|(source, score)| format!("{source}={}", score.diagnosed))
        .collect();
    let diagnosed = if diagnosed.is_empty() {
        "none".to_owned()
    } else {
        diagnosed.join(" ")
    };
    out.push_str(&format!("records with diagnostics: {diagnosed}\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tc_core::ParseResult;
    use tc_data::{ItemBase, ModScalability};
    use tc_item::{AffixCatalog, BaseCatalog, HighPrecision, StatOrder};

    fn bases() -> Vec<ItemBase> {
        serde_json::from_str(r#"[{"id":"Belt1","name":"Fine Belt","req":{},"type":"Belt"}]"#)
            .unwrap()
    }

    /// Parses every line into no mods.
    struct Empty;

    impl ModSource for Empty {
        fn parse(
            &self,
            _: &str,
            _: &mut RequestBudget,
        ) -> Result<Option<ParseResult>, tc_core::Error> {
            Ok(Some(ParseResult {
                mods: Some(Vec::new()),
                extra: None,
            }))
        }
    }

    fn score_with(text: &str, bases: &[ItemBase]) -> Result<Scores, Error> {
        let scalability = ModScalability::default();
        let data = ItemData {
            bases: BaseCatalog::new(bases),
            scalability: &scalability,
            precision: HighPrecision::default(),
            stat_order: StatOrder::default(),
            affixes: AffixCatalog::default(),
            runes: tc_item::RuneCatalog::default(),
            displays: &[],
        };
        score(text, &data, &Empty)
    }

    fn record(id: &str, name: &str, line: &str) -> String {
        let raw = format!("Rarity: RARE\\n{name}\\nFine Belt\\nImplicits: 0\\n{line}");
        let line = format!(
            r#"{{"bases":null,"extra":null,"flags":[],"groups":null,"line":"{line}","mods":[],"range":0.5,"section":"explicit","tags":[],"variants":null,"versions":null}}"#
        );
        format!(
            r#"{{"id":"{id}","raw":"{raw}","lines":[{line}],"parsed":{{"name":"{name}, Fine Belt","rarity":"RARE","itemLevel":null}}}}"#
        )
    }

    #[test]
    fn corpus_joins_the_jsonl_parts_in_name_order() {
        let dir = std::env::temp_dir().join(format!("tc-l3-items-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for (name, text) in [
            ("002.jsonl", "b\n"),
            ("001.jsonl", "a\n"),
            ("notes.txt", "x\n"),
        ] {
            fs::write(dir.join(name), text).unwrap();
        }
        let text = corpus(&dir);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(text.unwrap(), "a\nb\n");
        assert!(matches!(
            corpus(Path::new("/nonexistent")),
            Err(Error::Io { .. })
        ));
    }

    #[test]
    fn score_counts_matched_fields_per_source_and_names_misses() {
        let bases = bases();
        let matching = record("rare:A", "A", "+5 to Strength");
        let mut differing = record("unique:B", "B", "+5 to Strength");
        differing = differing.replace(r#""line":"+5 to Strength""#, r#""line":"+6 to Strength""#);
        let scores = score_with(&format!("{matching}\n{differing}\n"), &bases).unwrap();
        let rare = &scores["rare"];
        assert_eq!(
            (rare.records, rare.exact, rare.fields, rare.matched),
            (1, 1, 16, 16)
        );
        assert_eq!((rare.item_fields, rare.item_matched), (5, 5));
        let unique = &scores["unique"];
        assert_eq!((unique.records, unique.exact, unique.matched), (1, 0, 15));
        assert_eq!(
            unique.misses,
            BTreeMap::from([("lines/line".to_owned(), 1)])
        );
        assert_eq!(unique.examples, ["unique:B (lines/line)"]);
        assert!((ratio(&scores) - 31.0 / 32.0).abs() < 1e-12);
    }

    #[test]
    fn score_counts_every_field_of_an_unreadable_item_and_rejects_bad_records() {
        let bases = bases();
        let unknown = record("rare:C", "C", "+5 to Strength").replace("Fine Belt\\n", "");
        let scores = score_with(&unknown, &bases).unwrap();
        assert_eq!((scores["rare"].fields, scores["rare"].matched), (16, 0));
        assert!(matches!(
            score_with("{", &bases),
            Err(Error::Invalid { .. })
        ));
    }

    #[test]
    fn a_text_without_a_base_matches_when_ours_is_rejected_too() {
        let bases = bases();
        let rejected =
            r#"{"id":"paste:x","raw":"Rarity: RARE\nX\nNo Base","lines":[],"parsed":null}"#;
        let accepted =
            r#"{"id":"paste:y","raw":"Rarity: NORMAL\nFine Belt","lines":[],"parsed":null}"#;
        let scores = score_with(&format!("{rejected}\n{accepted}\n"), &bases).unwrap();
        let paste = &scores["paste"];
        assert_eq!(
            (paste.item_fields, paste.item_matched, paste.exact),
            (2, 1, 1)
        );
        assert_eq!(paste.misses, BTreeMap::from([("base".to_owned(), 1)]));
    }

    fn scored(source: &str, item_misses: &[(&str, usize)], lines: (usize, usize)) -> Scores {
        let mut misses: BTreeMap<String, usize> = item_misses
            .iter()
            .map(|&(f, n)| (f.to_owned(), n))
            .collect();
        misses.insert("lines/line".to_owned(), lines.1 - lines.0);
        let score = Score {
            fields: lines.1 + 10,
            matched: lines.0 + 10,
            item_fields: 10,
            item_matched: 10,
            misses,
            ..Score::default()
        };
        Scores::from([(source.to_owned(), score)])
    }

    #[test]
    fn check_fails_an_unlisted_item_miss_and_a_listed_one_that_grew() {
        let baseline = Baseline::parse(
            "[lines]\nmatched = 9\nfields = 10\n[item_misses]\n\"paste/runes\" = 2\n",
        )
        .unwrap();
        assert!(check(&scored("paste", &[("runes", 2)], (9, 10)), &baseline, None).is_empty());
        let grew = check(&scored("paste", &[("runes", 3)], (9, 10)), &baseline, None);
        assert_eq!(grew, ["item field paste/runes: 3 records miss, 2 allowed"]);
        let unlisted = check(&scored("unique", &[("runes", 1)], (9, 10)), &baseline, None);
        assert_eq!(
            unlisted,
            ["item field unique/runes: 1 records miss, 0 allowed"]
        );
    }

    #[test]
    fn check_holds_the_line_share_to_the_baseline() {
        let baseline = Baseline::parse("[lines]\nmatched = 9\nfields = 10\n").unwrap();
        assert!(check(&scored("rare", &[], (90, 100)), &baseline, None).is_empty());
        assert!(check(&scored("rare", &[], (95, 100)), &baseline, None).is_empty());
        let dropped = check(&scored("rare", &[], (89, 100)), &baseline, None);
        assert_eq!(
            dropped,
            ["line fields: 89 of 100 matched, under the baseline's 9 of 10"]
        );
        assert!(Baseline::parse("[lines]\nmatched = 1\n").is_err());
    }

    #[test]
    fn check_fails_a_source_that_lost_records() {
        let baseline =
            Baseline::parse("[lines]\nmatched = 9\nfields = 10\n[records]\nrare = 1\nunique = 2\n")
                .unwrap();
        let mut scores = scored("rare", &[], (9, 10));
        scores.get_mut("rare").unwrap().records = 1;
        assert_eq!(
            check(&scores, &baseline, None),
            ["source unique: 0 records, 2 in the baseline"]
        );
    }

    #[test]
    fn check_fails_a_baseline_loosened_against_its_base() {
        let base = Baseline::parse(
            "[lines]\nmatched = 9\nfields = 10\n[item_misses]\n\"paste/runes\" = 2\n\
             [records]\npaste = 5\n",
        )
        .unwrap();
        let mut scores = scored("paste", &[("runes", 2)], (9, 10));
        scores.get_mut("paste").unwrap().records = 5;
        assert!(check(&scores, &base, Some(&base)).is_empty());
        let tightened = Baseline::parse(
            "[lines]\nmatched = 19\nfields = 20\n[item_misses]\n\"paste/runes\" = 1\n\
             [records]\npaste = 6\n",
        )
        .unwrap();
        assert!(loosened(&tightened, &base).is_empty());
        let loose = Baseline::parse(
            "[lines]\nmatched = 8\nfields = 10\n[item_misses]\n\"paste/runes\" = 3\n\
             \"paste/crafted\" = 1\n[records]\npaste = 4\n",
        )
        .unwrap();
        assert_eq!(
            loosened(&loose, &base),
            [
                "baseline item_misses paste/crafted: 1 allowed, 0 at the base",
                "baseline item_misses paste/runes: 3 allowed, 2 at the base",
                "baseline lines: 8 of 10, under the base's 9 of 10",
                "baseline records paste: 4, 5 at the base",
            ]
        );
        let failures = check(&scores, &loose, Some(&base));
        assert!(failures.iter().any(|f| f.starts_with("baseline lines")));
    }

    #[test]
    fn numbers_compare_by_value() {
        assert!(same(&json!(20), &json!(20.0)));
        assert!(same(&json!({"a": [1, 2.0]}), &json!({"a": [1.0, 2]})));
        assert!(!same(&json!({"a": 1}), &json!({"a": 1, "b": 2})));
        assert!(!same(&json!("1"), &json!(1)));
        assert!(!same(&json!(-0.0), &json!(0)));
        assert!(same(&json!(-0.0), &json!(-0.0)));
    }

    #[test]
    fn the_oracle_answers_gapped_tags_and_refuses_what_the_model_cannot_hold() {
        let gapped = r##"{"line":"a","mods":[{"#2":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}]}"##;
        let empty = r#"{"line":"b","mods":{"$t":"empty"}}"#;
        let table = oracle(&format!("{gapped}\n{empty}\n")).unwrap();
        let budget = &mut RequestBudget::default();
        let mods = table.parse("a", budget).unwrap().unwrap().mods.unwrap();
        assert!(mods[0].visible().is_empty() && mods[0].is_gapped());
        assert!(table.parse("b", budget).unwrap().is_some());
        let unheld = gapped.replace("#2", "#0");
        assert!(matches!(oracle(&unheld), Err(Error::Invalid { .. })));
        assert!(matches!(oracle("{"), Err(Error::Invalid { .. })));
        let unordered = oracle(&format!("{empty}\n{empty}\n"));
        assert!(matches!(unordered, Err(Error::Invalid { .. })));
    }

    #[test]
    fn score_keeps_the_first_five_examples() {
        let bases = bases();
        let differing =
            record("rare:D", "D", "+5 to Strength").replace(r#""range":0.5"#, r#""range":1"#);
        let corpus = vec![differing; 6].join("\n");
        let scores = score_with(&corpus, &bases).unwrap();
        assert_eq!(scores["rare"].examples.len(), 5);
    }

    #[test]
    fn parsed_and_line_fields_take_the_shape_of_a_record() {
        let bases = bases();
        let scalability = ModScalability::default();
        let data = ItemData {
            bases: BaseCatalog::new(&bases),
            scalability: &scalability,
            precision: HighPrecision::default(),
            stat_order: StatOrder::default(),
            affixes: AffixCatalog::default(),
            runes: tc_item::RuneCatalog::default(),
            displays: &[],
        };
        let raw = "Rarity: RARE\nGrim Clasp\nFine Belt\nCrafted: true\nPrefix: {range:0.25}Life1\n\
                   Prefix: {fractured}{range:0.1,0.9}Fire1\nVariant: A\nVariant: B\nImplicits: 0\n\
                   {enchant}+1 Charm\n{rune}+5 Str\n{implicit}+3 Dex\nRequires Class Monk\n\
                   {group:1}{variant:2}{tags:life}+5 to Life";
        let budget = &mut RequestBudget::default();
        let item = tc_item::parse(raw, &data, &Empty, &Limits::default(), budget).unwrap();
        let parsed = parsed_fields(&item);
        let field = |name: &str| parsed.get(name).cloned().unwrap_or_default();
        assert_eq!(
            field("prefixes"),
            json!([
                {"fractured": false, "modId": "Life1", "range": 0.25},
                {"fractured": true, "modId": "Fire1", "range": [0.1, 0.9]},
                {"fractured": false, "modId": "None", "range": null},
            ])
        );
        assert_eq!(field("variantList"), json!(["A", "B"]));
        assert_eq!(field("versionList"), Value::Null);
        assert_eq!(field("variantGroupSelections"), json!({"1": 2}));
        assert_eq!(
            (field("rarity"), field("variantAlt5")),
            (json!("RARE"), Value::Null)
        );
        let lines: Vec<Map<String, Value>> = item.lines.iter().map(line_fields).collect();
        let sections: Vec<&Value> = lines
            .iter()
            .filter_map(|line| line.get("section"))
            .collect();
        assert_eq!(
            sections,
            [
                &json!("enchant"),
                &json!("rune"),
                &json!("classRequirement"),
                &json!("implicit"),
                &json!("explicit")
            ]
        );
        let last = lines.last().unwrap();
        assert_eq!(
            (&last["groups"], &last["variants"], &last["tags"]),
            (&json!([1]), &json!([2]), &json!(["life"]))
        );
        assert_eq!(
            (&last["line"], &last["range"], &last["bases"]),
            (&json!("+5 to Life"), &json!(0.5), &Value::Null)
        );
    }

    #[test]
    fn report_shows_each_source_its_examples_and_the_totals() {
        let mut scores = scored("rare", &[("runes", 1)], (9, 10));
        if let Some(rare) = scores.get_mut("rare") {
            rare.examples.push("rare:A (runes)".to_owned());
            rare.diagnosed = 2;
        }
        assert_eq!(
            report(&scores),
            "source   records  exact     item   fields  most missed\n\
             rare           0      0  100.00%   95.00%  lines/line=1 runes=1\n\
             \x20        rare:A (runes)\n\
             item fields 100.00%, line fields 90.00% (9 of 10), all fields 95.00%\n\
             records with diagnostics: rare=2\n"
        );
        assert!(report(&Scores::new()).ends_with(
            "line fields 100.00% (0 of 0), all fields 100.00%\nrecords with diagnostics: none\n"
        ));
    }

    #[test]
    fn mods_drop_where_they_were_read_and_data_values_keep_their_type() {
        let mut value =
            json!({"a": [{"source": "x", "b": 1}], "f": {"$fn": "g", "key": "k", "v": 2}});
        strip_sources(&mut value);
        assert_eq!(value, json!({"a": [{"b": 1}], "f": {"$fn": "g", "v": 2}}));
        let values = [
            ModValue::Number(2.0),
            ModValue::Bool(true),
            ModValue::Str("s".into()),
        ];
        let got: Vec<Value> = values.iter().map(value_json).collect();
        assert_eq!(got, [json!(2.0), json!(true), json!("s")]);
        let table = ModValue::Table(tc_core::model::LuaTable::new());
        assert_eq!(value_json(&table), Value::Null);
    }

    fn local_data(base: &str) -> Item {
        let bases: Vec<ItemBase> = serde_json::from_str(&format!("[{base}]")).unwrap();
        let scalability = ModScalability::default();
        let data = ItemData {
            bases: BaseCatalog::new(&bases),
            scalability: &scalability,
            precision: HighPrecision::default(),
            stat_order: StatOrder::default(),
            affixes: AffixCatalog::default(),
            runes: tc_item::RuneCatalog::default(),
            displays: &[],
        };
        let budget = &mut RequestBudget::default();
        tc_item::parse(
            "Rarity: NORMAL\nX",
            &data,
            &Empty,
            &Limits::default(),
            budget,
        )
        .unwrap()
    }

    #[test]
    fn weapon_and_armour_data_take_pobs_key_names() {
        let bow = local_data(
            r#"{"id":"B","name":"X","req":{},"type":"Crossbow","weapon":{"AttackRateBase":1.5,"CritChanceBase":5,"Range":120,"ReloadTimeBase":0.7,"PhysicalMin":6,"PhysicalMax":10}}"#,
        );
        let mut weapon = bow.weapon.unwrap();
        weapon.damage.swap(0, 1);
        (weapon.elemental_dps, weapon.extra) =
            (Some(2.25), [("Foo".into(), ModValue::Bool(true))].into());
        let json = weapon_json(&weapon);
        let kind = DamageType::ALL.get(1).unwrap().name();
        assert_eq!(json[&format!("{kind}Max")], json!(10.0));
        assert!(
            json.get(format!("{}Min", DamageType::ALL.first().unwrap().name()))
                .is_none()
        );
        assert_eq!(
            (&json["ReloadTime"], &json["ReloadSpeedInc"]),
            (&json!(0.7), &json!(0.0))
        );
        assert_eq!(
            (&json["ElementalDPS"], &json["Foo"]),
            (&json!(2.25), &json!(true))
        );
        let hat = local_data(
            r#"{"id":"H","name":"X","req":{},"type":"Shield","armour":{"Armour":10,"BlockChance":25}}"#,
        );
        let mut armour = hat.armour.unwrap();
        (armour.ward, armour.extra) = (
            Some(4.0),
            [("Spirit".into(), ModValue::Str("x".into()))].into(),
        );
        let json = armour_json(&armour);
        assert_eq!(
            (&json["ArmourBase"], &json["Armour"], &json["Ward"]),
            (&json!(10.0), &json!(10.0), &json!(4.0))
        );
        assert_eq!(
            (&json["BlockChance"], &json["Spirit"]),
            (&json!(25.0), &json!("x"))
        );
        assert_eq!(
            (&json["EvasionFlat"], &json["WardScale"]),
            (&json!(0.0), &json!(1.0))
        );
    }
}
