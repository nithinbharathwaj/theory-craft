//! Eval kind `l0-moddb` (docs/design/crosscheck.md §8.2, §14.5): replays the L0 ModDB corpus
//! against `tc-moddb` and compares every recorded result with ours, bit for bit, through the
//! canonical encoding.
//!
//! The corpus (`.cache/harness/gen_l0/`) and the precision table it needs
//! (`.cache/harness/dump_data/`) are not committed: `cargo xtask harness run gen_l0` and
//! `cargo xtask harness run dump_data` generate them. Every record is scored: those of the
//! committed slices in [`SLICES`] under their slice, the rest under [`REST`]. A record passes
//! when every op's result matches, and fails at its first op that differs or errors.

// Behaviour reference: Classes/ModDB.lua, Classes/ModList.lua, Classes/ModStore.lua,
// Modules/CalcTools.lua calcLib.mod, calcLib.val (through tc-moddb) @ 0ed218c5

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use tc_core::budget::RequestBudget;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{
    ActorLink, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, OutputName, VarId,
};
use tc_moddb::calc::{calc_mod, calc_val};
use tc_moddb::{
    ActorId, KindFilter, ModLookup, Precision, QueryCfg, Rounding, StoreClass, StoreId, Tabulated,
    World,
};

use self::cfg::{cfg, gem_ids, items};
use crate::Error;

mod cfg;

const CORPUS_DIR: &str = ".cache/harness/gen_l0";
const PRECISION: &str = ".cache/harness/dump_data/high_precision_mods.json";
const SLICE_DIR: &str = "tests/crosscheck/fixtures-inventory/slices";

/// The committed slices the kind scores by name.
pub const SLICES: &[&str] = &["L0-M1", "L0-M1-untagged"];

/// The name the records of no slice in [`SLICES`] score under: the rest of the M2 subset.
pub const REST: &str = "L0-M2";

/// At most this many failed record ids are shown per report row.
const SHOWN_FAILURES: usize = 10;

/// A corpus problem or a differing op, as text for the report.
type Replayed<T> = Result<T, String>;

/// How one group of one slice scored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Score {
    /// Records in the group.
    pub records: usize,
    /// Records whose every op matches.
    pub matched: usize,
    /// `CalcVal` and `CalcMod` ops in the matching records.
    pub calc_ops: usize,
    /// One `<id>: <reason>` per failed record.
    pub failures: Vec<String>,
}

/// The scores of every scored group, keyed by slice and group.
pub type Scores = BTreeMap<(String, String), Score>;

/// The generated L0 ModDB corpus and its precision table.
#[derive(Debug)]
pub struct Corpus {
    precision: Precision,
    records: BTreeMap<String, CanonValue>,
}

impl Corpus {
    /// Reads the corpus and the precision table under the repository `root`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] when a file cannot be read, [`Error::Schema`] when a line is not canonical,
    /// and [`Error::Invalid`] for a record without an id, a repeated id, or a malformed
    /// precision table.
    pub fn load(root: &Path) -> Result<Self, Error> {
        let table = decode(&read(&root.join(PRECISION))?, "precision table")?;
        let precision = Precision::from_table(&table)
            .map_err(|error| Error::invalid("precision table", &error.to_string()))?;
        let mut records = BTreeMap::new();
        for path in jsonl_paths(&root.join(CORPUS_DIR))? {
            for line in read(&path)?.lines() {
                let record = decode(line, "l0-moddb record")?;
                let id = text(&record, "id").map_err(|reason| Error::invalid("record", &reason))?;
                let id = id.to_owned();
                if records.contains_key(&id) {
                    return Err(Error::invalid("repeated record id", &id));
                }
                records.insert(id, record);
            }
        }
        Ok(Self { precision, records })
    }

    /// Replays record `id`; returns how many of its ops are `CalcVal` or `CalcMod` ops.
    ///
    /// # Errors
    ///
    /// The reason, when the record is missing or malformed, or an op differs or fails.
    pub fn replay(&self, id: &str) -> Result<usize, String> {
        let record = self.records.get(id).ok_or("not in the corpus")?;
        replay(record, &self.precision)
    }

    /// Replays every record of the committed slice `name`, grouped as [`group`] names them.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] or [`Error::Invalid`] when the slice cannot be read.
    pub fn score_slice(&self, root: &Path, name: &str) -> Result<Scores, Error> {
        Ok(self.score(name, slice_ids(root, name)?))
    }

    /// Replays every record whose id is not in `scored`, under [`REST`].
    #[must_use]
    pub fn score_rest(&self, scored: &BTreeSet<String>) -> Scores {
        let rest = self.records.keys().filter(|id| !scored.contains(*id));
        self.score(REST, rest.cloned().collect())
    }

    fn score(&self, name: &str, ids: BTreeSet<String>) -> Scores {
        let mut scores = Scores::new();
        for id in ids {
            let score = scores.entry((name.to_owned(), group(&id))).or_default();
            score.records += 1;
            match self.replay(&id) {
                Ok(calc_ops) => {
                    score.matched += 1;
                    score.calc_ops += calc_ops;
                }
                Err(reason) => score.failures.push(format!("{id}: {reason}")),
            }
        }
        scores
    }
}

/// Scores every slice in [`SLICES`] under the repository `root`, then every other record.
///
/// # Errors
///
/// As [`Corpus::load`] and [`Corpus::score_slice`].
pub fn score_repo(root: &Path) -> Result<Scores, Error> {
    let corpus = Corpus::load(root)?;
    let mut scores = Scores::new();
    let mut scored = BTreeSet::new();
    for name in SLICES {
        let ids = slice_ids(root, name)?;
        scores.append(&mut corpus.score(name, ids.clone()));
        scored.extend(ids);
    }
    scores.append(&mut corpus.score_rest(&scored));
    Ok(scores)
}

/// The number of failed records.
#[must_use]
pub fn failed(scores: &Scores) -> usize {
    scores.values().map(|score| score.failures.len()).sum()
}

/// One line per slice group: records, matches, calc ops, failures and the first failed ids.
#[must_use]
pub fn report(scores: &Scores) -> String {
    let mut out = format!(
        "{:<16} {:<20} {:>7} {:>7} {:>8} {:>6}  status\n",
        "slice", "group", "records", "matched", "calc_ops", "failed"
    );
    for ((slice, group), score) in scores {
        let status = if score.failures.is_empty() {
            "pass".to_owned()
        } else {
            let shown: Vec<&str> = (score.failures.iter().take(SHOWN_FAILURES))
                .map(String::as_str)
                .collect();
            format!("FAIL {}", shown.join(" | "))
        };
        out.push_str(&format!(
            "{slice:<16} {group:<20} {:>7} {:>7} {:>8} {:>6}  {status}\n",
            score.records,
            score.matched,
            score.calc_ops,
            score.failures.len()
        ));
    }
    out
}

/// The group a record id reports under: `generated`, `generated untagged`, `generated skill`, or
/// `targeted <kind>`.
#[must_use]
pub fn group(id: &str) -> String {
    match id.strip_prefix("moddbt#") {
        Some(rest) => format!("targeted {}", rest.split('-').next().unwrap_or(rest)),
        None if id.starts_with("moddb#U") => "generated untagged".to_owned(),
        None if id.starts_with("moddb#S") => "generated skill".to_owned(),
        None => "generated".to_owned(),
    }
}

fn read(path: &Path) -> Result<String, Error> {
    fs::read_to_string(path).map_err(|e| Error::io(format!("reading {}", path.display()), e))
}

fn decode(text: &str, what: &'static str) -> Result<CanonValue, Error> {
    canon::decode(text.as_bytes()).map_err(|source| Error::Schema {
        what,
        source: source.into(),
    })
}

fn jsonl_paths(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    let listing = |e| Error::io(format!("listing {}", dir.display()), e);
    let mut paths = fs::read_dir(dir)
        .map_err(listing)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(listing)?;
    paths.retain(|path| path.extension().is_some_and(|ext| ext == "jsonl"));
    paths.sort();
    Ok(paths)
}

fn slice_ids(root: &Path, name: &str) -> Result<BTreeSet<String>, Error> {
    let path = root.join(SLICE_DIR).join(format!("{name}.toml"));
    let slice: toml::Table =
        read(&path)?
            .parse()
            .map_err(|source: toml::de::Error| Error::Schema {
                what: "slice",
                source: source.into(),
            })?;
    let ids = slice.get("records").and_then(toml::Value::as_array);
    let ids = ids.ok_or_else(|| Error::invalid("slice records", name))?;
    ids.iter()
        .map(|id| (id.as_str().map(str::to_owned)).ok_or_else(|| Error::invalid("slice id", name)))
        .collect()
}

fn key(name: &str) -> CanonKey {
    CanonKey::Str(name.to_owned())
}

fn field<'v>(value: &'v CanonValue, name: &str) -> Option<&'v CanonValue> {
    match value {
        CanonValue::Object(entries) => entries.get(&key(name)),
        _ => None,
    }
}

fn required<'v>(value: &'v CanonValue, name: &str) -> Replayed<&'v CanonValue> {
    field(value, name).ok_or_else(|| format!("{name} is missing"))
}

fn entries(value: Option<&CanonValue>) -> Replayed<Vec<(&str, &CanonValue)>> {
    match value {
        None | Some(CanonValue::Empty) => Ok(Vec::new()),
        Some(CanonValue::Object(entries)) => (entries.iter())
            .map(|(key, value)| match key {
                CanonKey::Str(name) => Ok((name.as_str(), value)),
                CanonKey::Int(_) => Err("integer key in a named table".to_owned()),
            })
            .collect(),
        Some(_) => Err("not a table".to_owned()),
    }
}

fn text<'v>(value: &'v CanonValue, name: &str) -> Replayed<&'v str> {
    text_of(required(value, name)?)
}

fn text_of(value: &CanonValue) -> Replayed<&str> {
    match value {
        CanonValue::Str(text) => Ok(text),
        _ => Err("not a string".to_owned()),
    }
}

fn number(value: &CanonValue) -> Replayed<f64> {
    match value {
        CanonValue::Number(x) => Ok(*x),
        _ => Err("not a number".to_owned()),
    }
}

/// A flags field: a canon integer in `[0, 2^53]`.
fn bits(value: &CanonValue) -> Replayed<u64> {
    let x = number(value)?;
    if !(0.0..=9_007_199_254_740_992.0).contains(&x) || x.fract() != 0.0 {
        return Err(format!("bad flags {x}"));
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "x is an integer in [0, 2^53], checked above, so the cast is exact"
    )]
    Ok(x as u64)
}

fn truthy(value: Option<&CanonValue>) -> bool {
    !matches!(value, None | Some(CanonValue::Bool(false)))
}

fn modifier(value: &CanonValue) -> Replayed<Modifier> {
    Modifier::try_from(value).map_err(|error| format!("bad mod: {error}"))
}

fn link(name: &str) -> Replayed<ActorLink> {
    ActorLink::from_pob(name).ok_or_else(|| format!("unknown actor link {name}"))
}

fn kind(name: &str) -> Replayed<ModKind> {
    ModKind::from_pob(name).ok_or_else(|| format!("unknown mod type {name}"))
}

/// Whether `op` queries `CalcVal` or `CalcMod`.
fn is_calc(op: &CanonValue) -> bool {
    matches!(field(op, "fn"), Some(CanonValue::Str(f)) if f == "CalcVal" || f == "CalcMod")
}

/// Replays a record, failing at its first op that differs or fails; returns how many of its ops
/// are calc ops.
fn replay(record: &CanonValue, precision: &Precision) -> Replayed<usize> {
    let mut replay = Replay::new(record, precision.clone())?;
    let CanonValue::Array(ops) = required(record, "ops")? else {
        return Err("ops is not an array".to_owned());
    };
    for (index, op) in ops.iter().enumerate() {
        let got = replay
            .apply(op)
            .map_err(|error| format!("op {index}: {error}"))?;
        let (got, want) = (
            got.as_ref().map(canon::encode),
            field(op, "result").map(canon::encode),
        );
        if got != want {
            return Err(format!("op {index}: want {want:?}, got {got:?}"));
        }
    }
    Ok(ops.iter().filter(|op| is_calc(op)).count())
}

/// A record's world: its actors, their links and their stores.
struct Replay {
    world: World,
    actors: BTreeMap<String, ActorId>,
    stores: BTreeMap<String, (StoreId, ActorId)>,
}

impl Replay {
    fn new(record: &CanonValue, precision: Precision) -> Replayed<Self> {
        let mut world = World::new(precision);
        let specs = entries(field(record, "actors"))?;
        let mut actors = BTreeMap::new();
        for (name, _) in &specs {
            actors.insert(
                (*name).to_owned(),
                world.add_actor(&mut budget()).map_err(err)?,
            );
        }
        let mut replay = Self {
            world,
            actors,
            stores: BTreeMap::new(),
        };
        replay.world.set_gem_ids(gem_ids(field(record, "gems"))?);
        for (name, spec) in &specs {
            let actor = replay.actor(name)?;
            if let Some(list) = field(spec, "items") {
                replay.world.set_items(actor, items(list)?).map_err(err)?;
            }
            if let Some(tags) = field(spec, "monsterTags") {
                let tags = monster_tags(tags)?;
                replay.world.set_monster_tags(actor, tags).map_err(err)?;
            }
            for (link_name, target) in entries(field(spec, "links"))? {
                let (from, to) = (replay.actor(name)?, replay.actor(text_of(target)?)?);
                (replay.world.link(from, link(link_name)?, to, &mut budget())).map_err(err)?;
            }
        }
        let dbs: BTreeMap<_, _> = entries(field(record, "dbs"))?.into_iter().collect();
        for id in dbs.keys() {
            replay.store(id, &dbs, dbs.len())?;
        }
        for (name, spec) in &specs {
            let (store, _) = replay.store_of(text(spec, "modDB")?)?;
            replay
                .world
                .set_mod_db(replay.actor(name)?, store)
                .map_err(err)?;
        }
        Ok(replay)
    }

    fn actor(&self, name: &str) -> Replayed<ActorId> {
        (self.actors.get(name).copied()).ok_or_else(|| format!("unknown actor {name}"))
    }

    fn store_of(&self, id: &str) -> Replayed<(StoreId, ActorId)> {
        (self.stores.get(id).copied()).ok_or_else(|| format!("unknown db {id}"))
    }

    /// Adds store `id` after its parent chain; `depth` bounds the chain against a cycle.
    fn store(
        &mut self,
        id: &str,
        dbs: &BTreeMap<&str, &CanonValue>,
        depth: usize,
    ) -> Replayed<(StoreId, ActorId)> {
        if let Some(&store) = self.stores.get(id) {
            return Ok(store);
        }
        let spec = dbs.get(id).ok_or_else(|| format!("unknown db {id}"))?;
        let class = match text(spec, "class")? {
            "ModDB" => StoreClass::ModDb,
            "ModList" => StoreClass::ModList,
            other => return Err(format!("unknown class {other}")),
        };
        let actor = self.actor(text(spec, "actor")?)?;
        let store = match field(spec, "parent") {
            Some(CanonValue::Str(parent)) => {
                let depth = depth.checked_sub(1).ok_or("db parents form a cycle")?;
                let (parent, _) = self.store(parent, dbs, depth)?;
                self.world.add_child_store(parent, class, &mut budget())
            }
            _ => self.world.add_store(actor, class, &mut budget()),
        };
        let store = (store.map_err(err)?, actor);
        self.stores.insert(id.to_owned(), store);
        Ok(store)
    }

    /// Applies one op and returns its typed result, if it records one.
    fn apply(&mut self, op: &CanonValue) -> Replayed<Option<CanonValue>> {
        let budget = &mut budget();
        let op_name = text(op, "op")?;
        if op_name == "SetStat" {
            let stat = OutputName::from_pob(text(op, "stat")?);
            let value = number(required(op, "value")?)?;
            let actor = self.actor(text(op, "actor")?)?;
            self.world
                .set_stat(actor, stat, value, budget)
                .map_err(err)?;
            return Ok(None);
        }
        let (store, actor) = self.store_of(text(op, "db")?)?;
        let the_mod = || modifier(required(op, "mod")?);
        let var = || Ok::<_, String>(VarId::from_pob(text(op, "var")?));
        let world = &mut self.world;
        let result = match op_name {
            "query" => {
                let store = match field(op, "actor_lookup") {
                    Some(CanonValue::Str(name)) => (world.resolve(actor, link(name)?))
                        .and_then(|actor| world.mod_db(actor))
                        .ok_or_else(|| format!("actor lookup {name} does not resolve"))?,
                    _ => store,
                };
                return query(world, store, op).map(Some);
            }
            "NewMod" => world.add_mod(store, the_mod()?, budget).map(|()| None),
            "AddList" => {
                let CanonValue::Array(mods) = required(op, "mods")? else {
                    return Err("mods is not an array".to_owned());
                };
                let mods = mods.iter().map(modifier).collect::<Replayed<Vec<_>>>()?;
                world.add_list(store, mods, budget).map(|()| None)
            }
            "AddDB" => {
                let from = text(op, "from")?;
                let (from, _) =
                    (self.stores.get(from).copied()).ok_or_else(|| format!("unknown db {from}"))?;
                world.add_db(store, from, budget).map(|()| None)
            }
            "ReplaceMod" => {
                (world.replace_mod(store, the_mod()?, budget)).map(|b| Some(boolean(b)))
            }
            "ConvertMod" => {
                let old = ModName::from_pob(text(op, "old_name")?);
                (world.convert_mod(store, &old, the_mod()?, budget)).map(|b| Some(boolean(b)))
            }
            "ScaleAddMod" => {
                let scale = number(required(op, "scale")?)?;
                let rounding = if truthy(field(op, "roundToNearest")) {
                    Rounding::Nearest
                } else {
                    Rounding::Truncate
                };
                (world.scale_add_mod(store, the_mod()?, scale, rounding, budget))
                    .map(|stored| Some(typed("mod", CanonValue::from(stored))))
            }
            "SetCondition" => {
                let value = matches!(field(op, "value"), Some(CanonValue::Bool(true)));
                world
                    .set_condition(store, var()?, value, budget)
                    .map(|()| None)
            }
            "SetMultiplier" => {
                let value = number(required(op, "value")?)?;
                world
                    .set_multiplier(store, var()?, value, budget)
                    .map(|()| None)
            }
            other => return Err(format!("unknown op {other}")),
        };
        result.map_err(err)
    }
}

/// An actor's `monsterTags`: a list of names, or an empty table.
fn monster_tags(value: &CanonValue) -> Replayed<Box<[Box<str>]>> {
    match value {
        CanonValue::Empty => Ok(Box::new([])),
        CanonValue::Array(tags) => tags.iter().map(|tag| Ok(text_of(tag)?.into())).collect(),
        _ => Err("monsterTags is not a list".to_owned()),
    }
}

/// An unlimited-enough budget: the corpus is not about metering.
fn budget() -> RequestBudget {
    RequestBudget::default()
}

fn err(error: tc_moddb::Error) -> String {
    error.to_string()
}

fn query(world: &World, store: StoreId, op: &CanonValue) -> Replayed<CanonValue> {
    let raw: Vec<&str> = match field(op, "names") {
        Some(CanonValue::Array(names)) => names.iter().map(text_of).collect::<Replayed<_>>()?,
        _ => Vec::new(),
    };
    let names: Vec<ModName> = raw.iter().map(|name| ModName::from_pob(name)).collect();
    let op_kind = || kind(text(op, "type")?);
    let cfg = cfg(field(op, "cfg"))?;
    let budget = &mut budget();
    Ok(match text(op, "fn")? {
        "Sum" => float(
            world
                .sum(store, op_kind()?, &cfg, &names, budget)
                .map_err(err)?,
        ),
        "More" => float(world.more(store, &cfg, &names, budget).map_err(err)?),
        "Flag" => match world.flag(store, &cfg, &names, budget).map_err(err)? {
            true => boolean(true),
            false => nil(),
        },
        "Override" => found(
            world
                .override_value(store, &cfg, &names, budget)
                .map_err(err)?,
        )?,
        "List" => {
            let values = world.list(store, &cfg, &names, budget).map_err(err)?;
            let values = values.iter().map(|found| value(found));
            typed("list", CanonValue::Array(values.collect::<Replayed<_>>()?))
        }
        "Tabulate" => {
            let kinds = match field(op, "type") {
                Some(_) => KindFilter::Only(op_kind()?),
                None => KindFilter::Any,
            };
            tabulated(
                world
                    .tabulate(store, kinds, &cfg, &names, budget)
                    .map_err(err)?,
            )?
        }
        "Max" => (world.max(store, &cfg, &names, budget).map_err(err)?).map_or_else(nil, float),
        "HasMod" => boolean(
            world
                .has_mod(store, op_kind()?, &cfg, &names, budget)
                .map_err(err)?,
        ),
        other => return var_query(world, store, op, other, &raw, &names, &cfg),
    })
}

/// The queries of vars, stats, a given mod and the calc adapters.
fn var_query(
    world: &World,
    store: StoreId,
    op: &CanonValue,
    function: &str,
    raw: &[&str],
    names: &[ModName],
    cfg: &QueryCfg,
) -> Replayed<CanonValue> {
    let first = || raw.first().copied().ok_or("names is empty");
    let lookup = if truthy(field(op, "noMod")) {
        ModLookup::VarsOnly
    } else {
        ModLookup::VarsAndMods
    };
    let budget = &mut budget();
    Ok(match function {
        "GetCondition" => {
            let var = VarId::from_pob(first()?);
            (world
                .condition(store, &var, cfg, lookup, budget)
                .map_err(err)?)
            .map_or_else(nil, boolean)
        }
        "GetMultiplier" => {
            let var = VarId::from_pob(first()?);
            float(
                world
                    .multiplier(store, &var, cfg, lookup, budget)
                    .map_err(err)?,
            )
        }
        "GetStat" => float(
            world
                .stat(store, &OutputName::from_pob(first()?), cfg)
                .map_err(err)?,
        ),
        "EvalMod" => {
            let modifier = modifier(required(op, "mod")?)?;
            found(world.eval_mod(store, &modifier, cfg, budget).map_err(err)?)?
        }
        "CalcMod" => float(calc_mod(world, store, cfg, names, budget).map_err(err)?),
        "CalcVal" => {
            let name = names.first().ok_or("names is empty")?;
            float(calc_val(world, store, name, cfg, budget).map_err(err)?)
        }
        other => return Err(format!("unknown query {other}")),
    })
}

/// A `Tabulate` result: one `{mod, value[, converted]}` table per row.
fn tabulated(rows: Vec<Tabulated<'_>>) -> Replayed<CanonValue> {
    let rows = rows.into_iter().map(|row| {
        let mut entry = BTreeMap::from([
            (key("mod"), CanonValue::from(row.modifier)),
            (key("value"), value(&row.value)?),
        ]);
        if row.converted {
            entry.insert(key("converted"), CanonValue::Bool(true));
        }
        Ok(CanonValue::Object(entry))
    });
    Ok(typed(
        "tabulate",
        CanonValue::Array(rows.collect::<Replayed<_>>()?),
    ))
}

/// An optional query result: the value, or `nil`.
fn found(found: Option<Cow<'_, ModValue>>) -> Replayed<CanonValue> {
    found.map_or_else(|| Ok(nil()), |found| value(&found))
}

fn typed(kind: &str, value: CanonValue) -> CanonValue {
    CanonValue::Object(BTreeMap::from([
        (key("t"), CanonValue::Str(kind.to_owned())),
        (key("v"), value),
    ]))
}

fn nil() -> CanonValue {
    CanonValue::Object(BTreeMap::from([(
        key("t"),
        CanonValue::Str("nil".to_owned()),
    )]))
}

fn boolean(value: bool) -> CanonValue {
    typed("bool", CanonValue::Bool(value))
}

/// crosscheck.md §8.1: an f64 is its bit pattern, with its class.
fn float(x: f64) -> CanonValue {
    let class = if x.is_nan() {
        "nan"
    } else if x.is_infinite() {
        "inf"
    } else if x == 0.0 {
        "zero"
    } else {
        "finite"
    };
    CanonValue::Object(BTreeMap::from([
        (key("t"), CanonValue::Str("f64".to_owned())),
        (key("v"), CanonValue::Str(format!("{:016x}", x.to_bits()))),
        (key("class"), CanonValue::Str(class.to_owned())),
    ]))
}

fn value(value: &ModValue) -> Replayed<CanonValue> {
    Ok(match value {
        ModValue::Number(x) => float(*x),
        ModValue::Bool(b) => boolean(*b),
        ModValue::Str(s) => typed("str", CanonValue::Str(s.to_string())),
        ModValue::Table(_) => {
            // The canon form of a value table is the `value` field of a mod that holds it.
            let holder = Modifier {
                name: ModName::from_pob("x"),
                kind: ModKind::List,
                value: value.clone(),
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                source: None,
                tags: Box::new([]),
            };
            typed(
                "table",
                required(&CanonValue::from(&holder), "value")?.clone(),
            )
        }
        ModValue::Function(_) => return Err("a function result".to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_names_generated_untagged_skill_and_targeted_records() {
        assert_eq!(group("moddb#000001"), "generated");
        assert_eq!(group("moddb#U0001"), "generated untagged");
        assert_eq!(group("moddb#S000001"), "generated skill");
        assert_eq!(group("moddbt#fp-003"), "targeted fp");
    }

    #[test]
    fn report_lists_failures_and_failed_counts_them() {
        let pass = Score {
            records: 2,
            matched: 2,
            calc_ops: 3,
            failures: Vec::new(),
        };
        let fail = Score {
            records: 1,
            matched: 0,
            calc_ops: 0,
            failures: vec!["moddbt#fp-001: op 2: want x, got y".to_owned()],
        };
        let scores = Scores::from([
            (("L0-M1".to_owned(), "generated".to_owned()), pass),
            (("L0-M1".to_owned(), "targeted fp".to_owned()), fail),
        ]);
        assert_eq!(failed(&scores), 1);
        let report = report(&scores);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[1].ends_with("  pass"), "{report}");
        assert!(
            lines[2].ends_with("FAIL moddbt#fp-001: op 2: want x, got y"),
            "{report}"
        );
    }

    #[test]
    fn bits_accepts_integers_up_to_2_pow_53_only() {
        assert_eq!(
            bits(&CanonValue::Number(9_007_199_254_740_992.0)),
            Ok(1 << 53)
        );
        for bad in [-1.0, 0.5, 9_007_199_254_740_994.0, f64::NAN] {
            assert!(bits(&CanonValue::Number(bad)).is_err(), "{bad}");
        }
    }

    fn obj(fields: &[(&str, CanonValue)]) -> CanonValue {
        CanonValue::Object(fields.iter().map(|(k, v)| (key(k), v.clone())).collect())
    }

    fn s(text: &str) -> CanonValue {
        CanonValue::Str(text.to_owned())
    }

    fn n(x: f64) -> CanonValue {
        CanonValue::Number(x)
    }

    fn list(items: &[&str]) -> CanonValue {
        CanonValue::Array(items.iter().map(|item| s(item)).collect())
    }

    fn a_mod(name: &str, kind: ModKind, value: ModValue) -> CanonValue {
        CanonValue::from(&Modifier {
            name: ModName::from_pob(name),
            kind,
            value,
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: Box::new([]),
        })
    }

    fn num_mod(name: &str, kind: ModKind, x: f64) -> CanonValue {
        a_mod(name, kind, ModValue::Number(x))
    }

    /// Player `p` on ModDB `d` with ModList `l` and child ModDB `c`; its enemy `e` on `ed`.
    fn record(ops: Vec<CanonValue>) -> CanonValue {
        let db = |actor: &str, class: &str| obj(&[("actor", s(actor)), ("class", s(class))]);
        obj(&[
            ("id", s("moddbt#x-001")),
            (
                "actors",
                obj(&[
                    (
                        "p",
                        obj(&[("links", obj(&[("enemy", s("e"))])), ("modDB", s("d"))]),
                    ),
                    ("e", obj(&[("modDB", s("ed"))])),
                ]),
            ),
            (
                "dbs",
                obj(&[
                    ("d", db("p", "ModDB")),
                    ("ed", db("e", "ModDB")),
                    ("l", db("p", "ModList")),
                    (
                        "c",
                        obj(&[("actor", s("p")), ("class", s("ModDB")), ("parent", s("d"))]),
                    ),
                ]),
            ),
            ("ops", CanonValue::Array(ops)),
        ])
    }

    fn world() -> Replay {
        Replay::new(&record(Vec::new()), Precision::new(1).unwrap()).unwrap()
    }

    fn add(db: &str, the_mod: CanonValue) -> CanonValue {
        obj(&[("db", s(db)), ("mod", the_mod), ("op", s("NewMod"))])
    }

    fn query_op(
        db: &str,
        function: &str,
        names: &[&str],
        extra: &[(&str, CanonValue)],
    ) -> CanonValue {
        let mut fields = vec![
            ("db", s(db)),
            ("fn", s(function)),
            ("names", list(names)),
            ("op", s("query")),
        ];
        fields.extend(extra.iter().cloned());
        obj(&fields)
    }

    fn ask(replay: &mut Replay, op: &CanonValue) -> CanonValue {
        replay.apply(op).unwrap().unwrap()
    }

    fn base() -> (&'static str, CanonValue) {
        ("type", s("BASE"))
    }

    #[test]
    fn float_encodes_bits_and_class() {
        let encoded = |x: f64| canon::encode(&float(x));
        assert_eq!(
            encoded(1.5),
            r#"{"class":"finite","t":"f64","v":"3ff8000000000000"}"#
        );
        assert!(encoded(0.0).contains(r#""zero""#));
        assert!(encoded(f64::INFINITY).contains(r#""inf""#));
        assert!(encoded(f64::NAN).contains(r#""nan""#));
    }

    #[test]
    fn apply_adds_mods_and_answers_sum_more_and_the_calc_adapters() {
        let mut w = world();
        let ops = [
            add("d", num_mod("Life", ModKind::Base, 10.0)),
            obj(&[
                ("db", s("d")),
                (
                    "mods",
                    CanonValue::Array(vec![
                        num_mod("Life", ModKind::Base, 5.0),
                        num_mod("Life", ModKind::Inc, 20.0),
                        num_mod("Life", ModKind::More, 50.0),
                    ]),
                ),
                ("op", s("AddList")),
            ]),
        ];
        for op in &ops {
            assert_eq!(w.apply(op), Ok(None));
        }
        assert_eq!(
            ask(&mut w, &query_op("d", "Sum", &["Life"], &[base()])),
            float(15.0)
        );
        assert_eq!(
            ask(&mut w, &query_op("d", "More", &["Life"], &[])),
            float(1.5)
        );
        assert_eq!(
            ask(&mut w, &query_op("d", "HasMod", &["Life"], &[base()])),
            boolean(true)
        );
        assert_eq!(
            ask(&mut w, &query_op("d", "HasMod", &["Mana"], &[base()])),
            boolean(false)
        );
        assert_eq!(
            ask(&mut w, &query_op("d", "CalcMod", &["Life"], &[])),
            float(1.2 * 1.5)
        );
        assert_eq!(
            ask(&mut w, &query_op("d", "CalcVal", &["Life"], &[])),
            float(15.0 * (1.2 * 1.5))
        );
        let added = obj(&[("db", s("l")), ("from", s("d")), ("op", s("AddDB"))]);
        assert!(w.apply(&added).unwrap_err().contains("ModDB"));
        let doubled = obj(&[("db", s("d")), ("from", s("d")), ("op", s("AddDB"))]);
        assert_eq!(w.apply(&doubled), Ok(None));
        assert_eq!(
            ask(&mut w, &query_op("d", "Sum", &["Life"], &[base()])),
            float(30.0)
        );
    }

    #[test]
    fn apply_answers_flag_override_list_max_and_tabulate() {
        let mut w = world();
        assert_eq!(
            ask(&mut w, &query_op("d", "Flag", &["Onslaught"], &[])),
            nil()
        );
        assert_eq!(
            ask(&mut w, &query_op("d", "Override", &["Speed"], &[])),
            nil()
        );
        assert_eq!(ask(&mut w, &query_op("d", "Max", &["Cap"], &[])), nil());
        for the_mod in [
            a_mod("Onslaught", ModKind::Flag, ModValue::Bool(true)),
            num_mod("Speed", ModKind::Override, 3.0),
            a_mod("Keys", ModKind::List, ModValue::Str("a".into())),
            num_mod("Cap", ModKind::Max, 4.0),
            num_mod("Cap", ModKind::Max, 7.0),
        ] {
            assert_eq!(w.apply(&add("d", the_mod)), Ok(None));
        }
        assert_eq!(
            ask(&mut w, &query_op("d", "Flag", &["Onslaught"], &[])),
            boolean(true)
        );
        assert_eq!(
            ask(&mut w, &query_op("d", "Override", &["Speed"], &[])),
            float(3.0)
        );
        assert_eq!(
            ask(&mut w, &query_op("d", "List", &["Keys"], &[])),
            typed("list", CanonValue::Array(vec![typed("str", s("a"))]))
        );
        assert_eq!(
            ask(&mut w, &query_op("d", "Max", &["Cap"], &[])),
            float(7.0)
        );
        let row = |x: f64| {
            obj(&[
                ("mod", num_mod("Cap", ModKind::Max, x)),
                ("value", float(x)),
            ])
        };
        let rows = typed("tabulate", CanonValue::Array(vec![row(4.0), row(7.0)]));
        assert_eq!(ask(&mut w, &query_op("d", "Tabulate", &["Cap"], &[])), rows);
        let max = ("type", s("MAX"));
        assert_eq!(
            ask(&mut w, &query_op("d", "Tabulate", &["Cap"], &[max])),
            rows
        );
        let empty = typed("tabulate", CanonValue::Array(Vec::new()));
        assert_eq!(
            ask(&mut w, &query_op("d", "Tabulate", &["Cap"], &[base()])),
            empty
        );
    }

    #[test]
    fn apply_replaces_converts_and_scales_mods() {
        let mut w = world();
        let replace = |x: f64| {
            obj(&[
                ("db", s("d")),
                ("mod", num_mod("Life", ModKind::Base, x)),
                ("op", s("ReplaceMod")),
            ])
        };
        assert_eq!(w.apply(&replace(10.0)), Ok(Some(boolean(false))));
        assert_eq!(w.apply(&replace(12.0)), Ok(Some(boolean(true))));
        assert_eq!(
            ask(&mut w, &query_op("d", "Sum", &["Life"], &[base()])),
            float(12.0)
        );
        let convert = obj(&[
            ("db", s("d")),
            ("mod", num_mod("Mana", ModKind::Base, 4.0)),
            ("old_name", s("Life")),
            ("op", s("ConvertMod")),
        ]);
        assert_eq!(w.apply(&convert), Ok(Some(boolean(true))));
        assert_eq!(
            ask(&mut w, &query_op("d", "Sum", &["Mana"], &[base()])),
            float(4.0)
        );
        let scale = |rounding: bool| {
            obj(&[
                ("db", s("d")),
                ("mod", num_mod("Armour", ModKind::Base, 3.0)),
                ("op", s("ScaleAddMod")),
                ("roundToNearest", CanonValue::Bool(rounding)),
                ("scale", n(1.5)),
            ])
        };
        let stored = |x: f64| Some(typed("mod", num_mod("Armour", ModKind::Base, x)));
        assert_eq!(w.apply(&scale(false)), Ok(stored(4.0)));
        assert_eq!(w.apply(&scale(true)), Ok(stored(5.0)));
    }

    #[test]
    fn apply_sets_and_reads_conditions_multipliers_stats_and_the_enemy() {
        let mut w = world();
        let set = |op: &str, value: CanonValue| {
            obj(&[
                ("db", s("d")),
                ("op", s(op)),
                ("value", value),
                ("var", s("Moving")),
            ])
        };
        assert_eq!(
            w.apply(&set("SetCondition", CanonValue::Bool(true))),
            Ok(None)
        );
        assert_eq!(w.apply(&set("SetMultiplier", n(3.0))), Ok(None));
        let stat = obj(&[
            ("actor", s("p")),
            ("op", s("SetStat")),
            ("stat", s("Life")),
            ("value", n(80.0)),
        ]);
        assert_eq!(w.apply(&stat), Ok(None));
        let no_mod = ("noMod", CanonValue::Bool(true));
        assert_eq!(
            ask(
                &mut w,
                &query_op(
                    "d",
                    "GetCondition",
                    &["Moving"],
                    std::slice::from_ref(&no_mod)
                )
            ),
            boolean(true)
        );
        assert_eq!(
            ask(&mut w, &query_op("d", "GetMultiplier", &["Moving"], &[])),
            float(3.0)
        );
        assert_eq!(
            ask(&mut w, &query_op("d", "GetStat", &["Life"], &[])),
            float(80.0)
        );
        assert_eq!(
            ask(
                &mut w,
                &query_op("d", "GetCondition", &["Still"], &[no_mod])
            ),
            boolean(false)
        );
        let eval = ("mod", num_mod("Life", ModKind::Base, 5.0));
        assert_eq!(
            ask(&mut w, &query_op("d", "EvalMod", &[], &[eval])),
            float(5.0)
        );
        assert_eq!(
            w.apply(&add("ed", num_mod("Life", ModKind::Base, 7.0))),
            Ok(None)
        );
        let enemy = ("actor_lookup", s("enemy"));
        assert_eq!(
            ask(&mut w, &query_op("d", "Sum", &["Life"], &[base(), enemy])),
            float(7.0)
        );
        let minion = ("actor_lookup", s("minion"));
        let missing = w.apply(&query_op("d", "Sum", &["Life"], &[base(), minion]));
        assert!(missing.unwrap_err().contains("does not resolve"));
    }

    #[test]
    fn apply_rejects_unknown_ops_queries_and_stores() {
        let mut w = world();
        let unknown_op = obj(&[("db", s("d")), ("op", s("Explode"))]);
        assert_eq!(w.apply(&unknown_op), Err("unknown op Explode".to_owned()));
        let unknown_fn = query_op("d", "Guess", &["Life"], &[]);
        assert_eq!(w.apply(&unknown_fn), Err("unknown query Guess".to_owned()));
        let unknown_db = query_op("zz", "Sum", &["Life"], &[base()]);
        assert_eq!(w.apply(&unknown_db), Err("unknown db zz".to_owned()));
        let unnamed = query_op("d", "GetCondition", &[], &[]);
        assert_eq!(w.apply(&unnamed), Err("names is empty".to_owned()));
        let bad_kind = query_op("d", "Sum", &["Life"], &[("type", s("HUGE"))]);
        assert_eq!(w.apply(&bad_kind), Err("unknown mod type HUGE".to_owned()));
        let bad_list = obj(&[("db", s("d")), ("mods", s("x")), ("op", s("AddList"))]);
        assert_eq!(w.apply(&bad_list), Err("mods is not an array".to_owned()));
        let bad_mod = add("d", s("x"));
        assert!(w.apply(&bad_mod).unwrap_err().starts_with("bad mod"));
    }

    #[test]
    fn replay_rejects_malformed_worlds() {
        let precision = Precision::new(1).unwrap();
        let with = |name: &str, value: CanonValue| {
            let CanonValue::Object(mut fields) = record(Vec::new()) else {
                unreachable!()
            };
            fields.insert(key(name), value);
            CanonValue::Object(fields)
        };
        let cycle = obj(&[
            (
                "a",
                obj(&[("actor", s("p")), ("class", s("ModDB")), ("parent", s("b"))]),
            ),
            (
                "b",
                obj(&[("actor", s("p")), ("class", s("ModDB")), ("parent", s("a"))]),
            ),
            ("d", obj(&[("actor", s("p")), ("class", s("ModDB"))])),
            ("ed", obj(&[("actor", s("e")), ("class", s("ModDB"))])),
        ]);
        let class = obj(&[("d", obj(&[("actor", s("p")), ("class", s("Heap"))]))]);
        let link = obj(&[(
            "p",
            obj(&[("links", obj(&[("rival", s("p"))])), ("modDB", s("d"))]),
        )]);
        for (record, want) in [
            (with("dbs", cycle), "db parents form a cycle"),
            (with("dbs", class), "unknown class Heap"),
            (with("actors", link), "unknown actor link rival"),
            (with("ops", s("x")), "ops is not an array"),
            (with("actors", s("x")), "not a table"),
        ] {
            assert_eq!(replay(&record, &precision), Err(want.to_owned()));
        }
        let calc = query_op("d", "CalcMod", &["Life"], &[("result", float(1.0))]);
        assert_eq!(replay(&record(vec![calc]), &precision), Ok(1));
    }

    #[test]
    fn score_repo_scores_each_slice_record_and_rejects_repeated_ids() {
        let root = std::env::temp_dir().join(format!("tc-l0-moddb-{}", std::process::id()));
        let corpus_dir = root.join(CORPUS_DIR);
        fs::create_dir_all(&corpus_dir).unwrap();
        fs::create_dir_all(root.join(PRECISION).parent().unwrap()).unwrap();
        fs::create_dir_all(root.join(SLICE_DIR)).unwrap();
        fs::write(
            root.join(PRECISION),
            r#"{"defaultHighPrecision":1,"highPrecisionMods":{"Life":{"BASE":2}}}"#,
        )
        .unwrap();
        let line = |id: &str, result: &CanonValue| {
            let op = query_op("d", "Sum", &["Life"], &[base(), ("result", result.clone())]);
            let CanonValue::Object(mut fields) = record(vec![op]) else {
                unreachable!()
            };
            fields.insert(key("id"), s(id));
            canon::encode(&CanonValue::Object(fields))
        };
        let lines = [
            line("moddb#000001", &float(0.0)),
            line("moddbt#fp-001", &nil()),
            line("moddb#S000001", &float(0.0)),
        ];
        fs::write(
            corpus_dir.join("a.jsonl"),
            format!("{}\n{}\n{}\n", lines[0], lines[1], lines[2]),
        )
        .unwrap();
        fs::write(corpus_dir.join("notes.txt"), "not a corpus file").unwrap();
        fs::write(
            root.join(SLICE_DIR).join("L0-M1.toml"),
            "records = [\"moddb#000001\", \"moddbt#fp-001\", \"moddbt#fp-404\"]\n",
        )
        .unwrap();
        fs::write(
            root.join(SLICE_DIR).join("L0-M1-untagged.toml"),
            "records = []\n",
        )
        .unwrap();
        let scores = score_repo(&root);
        let one_slice = Corpus::load(&root).and_then(|corpus| corpus.score_slice(&root, "L0-M1"));
        fs::write(corpus_dir.join("b.jsonl"), format!("{}\n", lines[0])).unwrap();
        let repeated = Corpus::load(&root);
        fs::write(root.join(SLICE_DIR).join("L0-M1.toml"), "records = 1\n").unwrap();
        fs::remove_file(corpus_dir.join("b.jsonl")).unwrap();
        let bad_slice = score_repo(&root);
        fs::remove_dir_all(&root).unwrap();
        let scores = scores.unwrap();
        let generated = &scores[&("L0-M1".to_owned(), "generated".to_owned())];
        assert_eq!((generated.records, generated.matched), (1, 1));
        let targeted = &scores[&("L0-M1".to_owned(), "targeted fp".to_owned())];
        assert_eq!((targeted.records, targeted.matched), (2, 0));
        assert!(targeted.failures[0].starts_with("moddbt#fp-001: op 0: want"));
        assert_eq!(targeted.failures[1], "moddbt#fp-404: not in the corpus");
        let rest = &scores[&(REST.to_owned(), "generated skill".to_owned())];
        assert_eq!((rest.records, rest.matched), (1, 1));
        assert_eq!(scores.len(), 3);
        let in_slice = scores.iter().filter(|((slice, _), _)| slice == "L0-M1");
        let in_slice: Scores = in_slice
            .map(|(at, score)| (at.clone(), score.clone()))
            .collect();
        assert_eq!(one_slice.unwrap(), in_slice);
        assert_eq!(failed(&scores), 2);
        assert!(matches!(repeated, Err(Error::Invalid { .. })));
        assert!(matches!(bad_slice, Err(Error::Invalid { .. })));
        assert!(matches!(
            score_repo(Path::new("/nonexistent")),
            Err(Error::Io { .. })
        ));
    }

    #[test]
    fn replay_reports_a_differing_result_at_its_op() {
        let record = canon::decode(
            br#"{"actors":{"p":{"modDB":"d"}},"dbs":{"d":{"actor":"p","class":"ModDB"}},"id":"x","ops":[{"db":"d","fn":"Sum","names":["Life"],"op":"query","result":{"t":"nil"},"type":"BASE"}]}"#,
        )
        .unwrap();
        let precision = Precision::new(1).unwrap();
        let error = replay(&record, &precision).unwrap_err();
        assert!(error.starts_with("op 0: want"), "{error}");
    }

    /// The [`record`] world with `player` fields added to actor `p` and `top` fields to the
    /// record.
    fn record_with(player: &[(&str, CanonValue)], top: &[(&str, CanonValue)]) -> CanonValue {
        let CanonValue::Object(mut fields) = record(Vec::new()) else {
            unreachable!()
        };
        let Some(CanonValue::Object(actors)) = fields.get_mut(&key("actors")) else {
            unreachable!()
        };
        let Some(CanonValue::Object(p)) = actors.get_mut(&key("p")) else {
            unreachable!()
        };
        p.extend(
            player
                .iter()
                .map(|(name, value)| (key(name), value.clone())),
        );
        fields.extend(top.iter().map(|(name, value)| (key(name), value.clone())));
        CanonValue::Object(fields)
    }

    /// A BASE `Life` mod of `value` with the canon `tag`.
    fn tagged(tag: &str, value: u32) -> CanonValue {
        let json = format!(
            r##"{{"#1":{tag},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":{value}}}"##
        );
        canon::decode(json.as_bytes()).unwrap()
    }

    #[test]
    fn replay_gives_the_player_its_items_monster_tags_and_the_gem_ids() {
        let helmet = obj(&[
            ("name", s("Iron Hat")),
            ("rarity", s("UNIQUE")),
            ("search", list(&["life@helmet"])),
        ]);
        let gear = [
            ("items", obj(&[("Helmet", helmet)])),
            ("monsterTags", list(&["Undead"])),
        ];
        let gems = [(
            "gems",
            obj(&[("spark", s("Spark")), ("spark of the nova", s("Spark"))]),
        )];
        let mods = [
            r#"{"type":"MonsterTag","monsterTag":"undead"}"#,
            r#"{"type":"ItemCondition","itemSlot":"Helmet","rarityCond":"UNIQUE"}"#,
            r#"{"type":"ItemCondition","itemSlot":"Helmet","searchCond":"life"}"#,
            r#"{"type":"SkillName","skillName":"Spark","includeTransfigured":true}"#,
        ];
        let cfg = ("cfg", obj(&[("skillName", s("Spark of the Nova"))]));
        let sum = |record: &CanonValue| {
            let mut w = Replay::new(record, Precision::new(1).unwrap()).unwrap();
            for (tag, value) in mods.iter().zip([1, 10, 100, 1000]) {
                assert_eq!(w.apply(&add("d", tagged(tag, value))), Ok(None));
            }
            ask(
                &mut w,
                &query_op("d", "Sum", &["Life"], &[base(), cfg.clone()]),
            )
        };
        assert_eq!(sum(&record_with(&gear, &gems)), float(1111.0));
        assert_eq!(sum(&record_with(&gear, &[])), float(111.0));
        assert_eq!(sum(&record_with(&[], &gems)), float(1000.0));
        let no_tags = [("monsterTags", CanonValue::Empty)];
        assert_eq!(sum(&record_with(&no_tags, &[])), float(0.0));
    }

    #[test]
    fn replay_rejects_malformed_items_monster_tags_and_gem_ids() {
        let precision = Precision::new(1).unwrap();
        for (player, top, want) in [
            (
                vec![("monsterTags", s("Undead"))],
                vec![],
                "monsterTags is not a list",
            ),
            (
                vec![("monsterTags", CanonValue::Array(vec![n(1.0)]))],
                vec![],
                "not a string",
            ),
            (
                vec![("items", obj(&[("Helmet", obj(&[]))]))],
                vec![],
                "name is missing",
            ),
            (
                vec![],
                vec![("gems", obj(&[("spark", n(1.0))]))],
                "not a string",
            ),
            (vec![], vec![("gems", s("spark"))], "not a table"),
        ] {
            let record = record_with(&player, &top);
            assert_eq!(replay(&record, &precision), Err(want.to_owned()));
        }
    }
}
