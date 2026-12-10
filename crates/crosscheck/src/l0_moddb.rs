//! Eval kind `l0-moddb` (docs/design/crosscheck.md §8.2, §14.5): replays the L0 ModDB corpus
//! against `tc-moddb` and compares every recorded result with ours, bit for bit, through the
//! canonical encoding.
//!
//! The corpus (`.cache/harness/gen_l0/`) and the precision table it needs
//! (`.cache/harness/dump_data/`) are not committed: `cargo xtask harness run gen_l0` and
//! `cargo xtask harness run dump_data` generate them. The scored records are the committed
//! slices in [`SLICES`]. A record passes when every op's result matches, and fails at its first
//! op that differs or errors.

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

use crate::Error;

const CORPUS_DIR: &str = ".cache/harness/gen_l0";
const PRECISION: &str = ".cache/harness/dump_data/high_precision_mods.json";
const SLICE_DIR: &str = "tests/crosscheck/fixtures-inventory/slices";

/// The slices the kind scores, until M2-06 widens it to every record.
pub const SLICES: &[&str] = &["L0-M1", "L0-M1-untagged"];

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
        let precision = precision(&decode(&read(&root.join(PRECISION))?, "precision table")?)
            .map_err(|reason| Error::invalid("precision table", &reason))?;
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
        let mut scores = Scores::new();
        for id in slice_ids(root, name)? {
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
        Ok(scores)
    }
}

/// Scores every slice in [`SLICES`] under the repository `root`.
///
/// # Errors
///
/// As [`Corpus::load`] and [`Corpus::score_slice`].
pub fn score_repo(root: &Path) -> Result<Scores, Error> {
    let corpus = Corpus::load(root)?;
    let mut scores = Scores::new();
    for name in SLICES {
        scores.append(&mut corpus.score_slice(root, name)?);
    }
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

/// The group a record id reports under: `generated`, `generated untagged`, or `targeted <kind>`.
#[must_use]
pub fn group(id: &str) -> String {
    match id.strip_prefix("moddbt#") {
        Some(rest) => format!("targeted {}", rest.split('-').next().unwrap_or(rest)),
        None if id.starts_with("moddb#U") => "generated untagged".to_owned(),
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

/// `data.highPrecisionMods` and `data.defaultHighPrecision` from the data dump.
fn precision(table: &CanonValue) -> Replayed<Precision> {
    let digits = |value: &CanonValue| {
        u8::try_from(bits(value)?).map_err(|_| "precision over 255 digits".to_owned())
    };
    let default = digits(required(table, "defaultHighPrecision")?)?;
    let mut precision = Precision::new(default).map_err(|error| error.to_string())?;
    for (name, kinds) in entries(field(table, "highPrecisionMods"))? {
        for (kind_name, value) in entries(Some(kinds))? {
            let digits = digits(value)?;
            (precision.set(ModName::from_pob(name), kind(kind_name)?, digits))
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(precision)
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
        for (name, spec) in &specs {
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

/// An unlimited-enough budget: the corpus is not about metering.
fn budget() -> RequestBudget {
    RequestBudget::default()
}

fn err(error: tc_moddb::Error) -> String {
    error.to_string()
}

/// The cfg fields queries and the M1 tags read; the others are read only by M2 tags.
fn cfg(value: Option<&CanonValue>) -> Replayed<QueryCfg> {
    let mut cfg = QueryCfg::default();
    for (name, value) in entries(value)? {
        match name {
            "flags" => cfg.flags = ModFlags::from_bits_retain(bits(value)?),
            "keywordFlags" => cfg.keyword_flags = KeywordFlags::from_bits_retain(bits(value)?),
            "source" => cfg.source = Some(text_of(value)?.to_owned()),
            "ignoreSourceInCheckConditions" => {
                cfg.ignore_source_in_conditions = truthy(Some(value));
            }
            "overrideCond" => {
                for (var, value) in entries(Some(value))? {
                    let CanonValue::Bool(value) = value else {
                        return Err(format!("bad override of {var}"));
                    };
                    cfg.override_condition(VarId::from_pob(var), *value);
                }
            }
            "skillStats" => {
                for (stat, value) in entries(Some(value))? {
                    cfg.set_skill_stat(OutputName::from_pob(stat), number(value)?);
                }
            }
            "actor" => cfg.actor = Some(link(text_of(value)?)?),
            "skillCond" => {
                for (var, value) in entries(Some(value))? {
                    cfg.set_skill_condition(VarId::from_pob(var), truthy(Some(value)));
                }
            }
            "skillName" | "skillPart" | "skillTypes" | "slotName" => {}
            other => return Err(format!("unknown cfg field {other}")),
        }
    }
    Ok(cfg)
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
    fn group_names_generated_untagged_and_targeted_records() {
        assert_eq!(group("moddb#000001"), "generated");
        assert_eq!(group("moddb#U0001"), "generated untagged");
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
}
