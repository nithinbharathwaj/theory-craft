//! Replays the L0 ModDB corpus (crosscheck.md §8.2) against `tc-moddb` and compares every
//! recorded result with ours, bit for bit, through the canonical encoding.
//!
//! The corpus is not committed. Generate it, and the precision table it needs, first:
//! `cargo xtask harness run gen_l0 && cargo xtask harness run dump_data`.

#![cfg(not(target_arch = "wasm32"))]
// Tests may unwrap, panic and index (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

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
    ActorId, KindFilter, ModLookup, Precision, QueryCfg, Rounding, StoreClass, StoreId, World,
};

/// An unlimited-enough budget: these tests are not about metering.
fn budget() -> RequestBudget {
    RequestBudget::default()
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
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

fn entries(value: Option<&CanonValue>) -> impl Iterator<Item = (&str, &CanonValue)> {
    let entries = match value {
        Some(CanonValue::Object(entries)) => Some(entries),
        None | Some(CanonValue::Empty) => None,
        Some(other) => panic!("not a table: {other:?}"),
    };
    entries.into_iter().flatten().map(|(key, value)| match key {
        CanonKey::Str(name) => (name.as_str(), value),
        CanonKey::Int(_) => panic!("integer key in a named table"),
    })
}

fn text<'v>(op: &'v CanonValue, name: &str) -> &'v str {
    text_of(field(op, name).unwrap_or_else(|| panic!("{name} is missing")))
}

fn text_of(value: &CanonValue) -> &str {
    match value {
        CanonValue::Str(text) => text,
        other => panic!("not a string: {other:?}"),
    }
}

fn number(value: &CanonValue) -> f64 {
    match value {
        CanonValue::Number(x) => *x,
        other => panic!("not a number: {other:?}"),
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "flags are canon integers in [0, 2^53], checked by the round trip"
)]
fn bits(value: &CanonValue) -> u64 {
    let x = number(value);
    let bits = x as u64;
    assert!(
        (0.0..=9_007_199_254_740_992.0).contains(&x) && (bits as f64).to_bits() == x.to_bits(),
        "bad flags {x}"
    );
    bits
}

fn truthy(value: Option<&CanonValue>) -> bool {
    !matches!(value, None | Some(CanonValue::Bool(false)))
}

fn modifier(value: &CanonValue) -> Modifier {
    Modifier::try_from(value).unwrap()
}

fn records_in(dir: &Path, ids: &BTreeSet<String>) -> Vec<CanonValue> {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    let lines: Vec<String> = paths
        .iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .flat_map(|path| {
            fs::read_to_string(path)
                .unwrap()
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    lines
        .iter()
        .map(|line| canon::decode(line.as_bytes()).unwrap())
        .filter(|record| ids.contains(text(record, "id")))
        .collect()
}

fn slice_ids(name: &str) -> BTreeSet<String> {
    let path = root().join(format!(
        "tests/crosscheck/fixtures-inventory/slices/{name}.toml"
    ));
    let slice: toml::Table = fs::read_to_string(path).unwrap().parse().unwrap();
    let records = slice["records"].as_array().unwrap();
    records
        .iter()
        .map(|id| id.as_str().unwrap().to_owned())
        .collect()
}

/// `data.highPrecisionMods` and `data.defaultHighPrecision` from the data dump.
fn precision() -> Precision {
    let path = root().join(".cache/harness/dump_data/high_precision_mods.json");
    let table = canon::decode(&fs::read(path).unwrap()).unwrap();
    let digits = |value: &CanonValue| u8::try_from(bits(value)).unwrap();
    let mut precision =
        Precision::new(digits(field(&table, "defaultHighPrecision").unwrap())).unwrap();
    for (name, kinds) in entries(field(&table, "highPrecisionMods")) {
        for (kind, value) in entries(Some(kinds)) {
            let kind = ModKind::from_pob(kind).unwrap();
            precision
                .set(ModName::from_pob(name), kind, digits(value))
                .unwrap();
        }
    }
    precision
}

/// A record's world: its actors, their links and their stores.
struct Replay {
    world: World,
    actors: BTreeMap<String, ActorId>,
    stores: BTreeMap<String, (StoreId, ActorId)>,
}

impl Replay {
    fn new(record: &CanonValue, precision: Precision) -> Self {
        let mut world = World::new(precision);
        let specs = field(record, "actors");
        let actors: BTreeMap<_, _> = entries(specs)
            .map(|(name, _)| (name.to_owned(), world.add_actor(&mut budget()).unwrap()))
            .collect();
        for (name, spec) in entries(specs) {
            for (link, target) in entries(field(spec, "links")) {
                let target = actors[match target {
                    CanonValue::Str(target) => target.as_str(),
                    other => panic!("bad link {other:?}"),
                }];
                world
                    .link(
                        actors[name],
                        ActorLink::from_pob(link).unwrap(),
                        target,
                        &mut budget(),
                    )
                    .unwrap();
            }
        }
        let mut replay = Self {
            world,
            actors,
            stores: BTreeMap::new(),
        };
        let dbs: BTreeMap<_, _> = entries(field(record, "dbs")).collect();
        for id in dbs.keys() {
            replay.store(id, &dbs);
        }
        for (name, spec) in entries(specs) {
            let (store, _) = replay.stores[text(spec, "modDB")];
            replay.world.set_mod_db(replay.actors[name], store).unwrap();
        }
        replay
    }

    fn store(&mut self, id: &str, dbs: &BTreeMap<&str, &CanonValue>) -> (StoreId, ActorId) {
        if let Some(&store) = self.stores.get(id) {
            return store;
        }
        let spec = dbs[id];
        let class = match text(spec, "class") {
            "ModDB" => StoreClass::ModDb,
            "ModList" => StoreClass::ModList,
            other => panic!("unknown class {other}"),
        };
        let actor = self.actors[text(spec, "actor")];
        let store = match field(spec, "parent") {
            Some(CanonValue::Str(parent)) => {
                let (parent, _) = self.store(parent, dbs);
                self.world
                    .add_child_store(parent, class, &mut budget())
                    .unwrap()
            }
            _ => self.world.add_store(actor, class, &mut budget()).unwrap(),
        };
        self.stores.insert(id.to_owned(), (store, actor));
        (store, actor)
    }

    /// Applies one op and returns its typed result, if it records one.
    fn apply(&mut self, op: &CanonValue) -> Result<Option<CanonValue>, tc_moddb::Error> {
        let budget = &mut budget();
        let op_name = text(op, "op");
        if op_name == "SetStat" {
            let stat = OutputName::from_pob(text(op, "stat"));
            let value = number(field(op, "value").unwrap());
            self.world
                .set_stat(self.actors[text(op, "actor")], stat, value, budget)?;
            return Ok(None);
        }
        let (store, actor) = self.stores[text(op, "db")];
        let the_mod = || modifier(field(op, "mod").unwrap());
        let world = &mut self.world;
        Ok(match op_name {
            "query" => {
                let store = match field(op, "actor_lookup") {
                    Some(CanonValue::Str(link)) => {
                        let link = ActorLink::from_pob(link).unwrap();
                        world.mod_db(world.resolve(actor, link).unwrap()).unwrap()
                    }
                    _ => store,
                };
                Some(query(world, store, op)?)
            }
            "NewMod" => world.add_mod(store, the_mod(), budget).map(|()| None)?,
            "AddList" => {
                let CanonValue::Array(mods) = field(op, "mods").unwrap() else {
                    panic!("bad mods")
                };
                world
                    .add_list(store, mods.iter().map(modifier), budget)
                    .map(|()| None)?
            }
            "AddDB" => world
                .add_db(store, self.stores[text(op, "from")].0, budget)
                .map(|()| None)?,
            "ReplaceMod" => Some(boolean(world.replace_mod(store, the_mod(), budget)?)),
            "ConvertMod" => {
                let old = ModName::from_pob(text(op, "old_name"));
                Some(boolean(world.convert_mod(
                    store,
                    &old,
                    the_mod(),
                    budget,
                )?))
            }
            "ScaleAddMod" => {
                let scale = number(field(op, "scale").unwrap());
                let rounding = if truthy(field(op, "roundToNearest")) {
                    Rounding::Nearest
                } else {
                    Rounding::Truncate
                };
                let stored = world.scale_add_mod(store, the_mod(), scale, rounding, budget)?;
                Some(typed("mod", CanonValue::from(stored)))
            }
            "SetCondition" => {
                let value = matches!(field(op, "value"), Some(CanonValue::Bool(true)));
                world
                    .set_condition(store, VarId::from_pob(text(op, "var")), value, budget)
                    .map(|()| None)?
            }
            "SetMultiplier" => {
                let value = number(field(op, "value").unwrap());
                world
                    .set_multiplier(store, VarId::from_pob(text(op, "var")), value, budget)
                    .map(|()| None)?
            }
            other => panic!("unknown op {other}"),
        })
    }
}

/// The cfg fields queries and the M1 tags read; the others are read only by M2 tags.
fn cfg(value: Option<&CanonValue>) -> QueryCfg {
    let mut cfg = QueryCfg::default();
    for (name, value) in entries(value) {
        match name {
            "flags" => cfg.flags = ModFlags::from_bits_retain(bits(value)),
            "keywordFlags" => cfg.keyword_flags = KeywordFlags::from_bits_retain(bits(value)),
            "source" => match value {
                CanonValue::Str(source) => cfg.source = Some(source.clone()),
                other => panic!("bad source {other:?}"),
            },
            "ignoreSourceInCheckConditions" => {
                cfg.ignore_source_in_conditions = truthy(Some(value))
            }
            "overrideCond" => {
                for (var, value) in entries(Some(value)) {
                    let CanonValue::Bool(value) = value else {
                        panic!("bad override {value:?}")
                    };
                    cfg.override_condition(VarId::from_pob(var), *value);
                }
            }
            "skillStats" => {
                for (stat, value) in entries(Some(value)) {
                    cfg.set_skill_stat(OutputName::from_pob(stat), number(value));
                }
            }
            "actor" => cfg.actor = Some(ActorLink::from_pob(text_of(value)).unwrap()),
            "skillCond" => {
                for (var, value) in entries(Some(value)) {
                    cfg.set_skill_condition(VarId::from_pob(var), truthy(Some(value)));
                }
            }
            "skillName" | "skillPart" | "skillTypes" | "slotName" => {}
            other => panic!("unknown cfg field {other}"),
        }
    }
    cfg
}

fn query(world: &World, store: StoreId, op: &CanonValue) -> Result<CanonValue, tc_moddb::Error> {
    let raw: Vec<&str> = match field(op, "names") {
        Some(CanonValue::Array(names)) => names
            .iter()
            .map(|name| match name {
                CanonValue::Str(name) => name.as_str(),
                other => panic!("bad name {other:?}"),
            })
            .collect(),
        _ => Vec::new(),
    };
    let names: Vec<ModName> = raw.iter().map(|name| ModName::from_pob(name)).collect();
    let var = || VarId::from_pob(raw[0]);
    let kind = || ModKind::from_pob(text(op, "type")).unwrap();
    let lookup = if truthy(field(op, "noMod")) {
        ModLookup::VarsOnly
    } else {
        ModLookup::VarsAndMods
    };
    let cfg = cfg(field(op, "cfg"));
    Ok(match text(op, "fn") {
        "Sum" => float(world.sum(store, kind(), &cfg, &names, &mut budget())?),
        "More" => float(world.more(store, &cfg, &names, &mut budget())?),
        "Flag" => {
            if world.flag(store, &cfg, &names, &mut budget())? {
                boolean(true)
            } else {
                nil()
            }
        }
        "Override" => world
            .override_value(store, &cfg, &names, &mut budget())?
            .map_or_else(nil, |found| value(&found)),
        "List" => {
            let values = world.list(store, &cfg, &names, &mut budget())?;
            typed(
                "list",
                CanonValue::Array(values.iter().map(|found| value(found)).collect()),
            )
        }
        "Tabulate" => {
            let kinds = match field(op, "type") {
                Some(_) => KindFilter::Only(kind()),
                None => KindFilter::Any,
            };
            let rows = world
                .tabulate(store, kinds, &cfg, &names, &mut budget())?
                .into_iter()
                .map(|row| {
                    let mut entry = BTreeMap::from([
                        (key("mod"), CanonValue::from(row.modifier)),
                        (key("value"), value(&row.value)),
                    ]);
                    if row.converted {
                        entry.insert(key("converted"), CanonValue::Bool(true));
                    }
                    CanonValue::Object(entry)
                });
            typed("tabulate", CanonValue::Array(rows.collect()))
        }
        "Max" => world
            .max(store, &cfg, &names, &mut budget())?
            .map_or_else(nil, float),
        "HasMod" => boolean(world.has_mod(store, kind(), &cfg, &names, &mut budget())?),
        "GetCondition" => world
            .condition(store, &var(), &cfg, lookup, &mut budget())?
            .map_or_else(nil, boolean),
        "GetMultiplier" => float(world.multiplier(store, &var(), &cfg, lookup, &mut budget())?),
        "GetStat" => float(world.stat(store, &OutputName::from_pob(raw[0]), &cfg)?),
        "EvalMod" => world
            .eval_mod(
                store,
                &modifier(field(op, "mod").unwrap()),
                &cfg,
                &mut budget(),
            )?
            .map_or_else(nil, |found| value(&found)),
        "CalcMod" => float(calc_mod(world, store, &cfg, &names, &mut budget())?),
        "CalcVal" => float(calc_val(world, store, &names[0], &cfg, &mut budget())?),
        other => panic!("unknown query {other}"),
    })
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
    let mut result = typed("f64", CanonValue::Str(format!("{:016x}", x.to_bits())));
    if let CanonValue::Object(entries) = &mut result {
        entries.insert(key("class"), CanonValue::Str(class.to_owned()));
    }
    result
}

fn value(value: &ModValue) -> CanonValue {
    match value {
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
                field(&CanonValue::from(&holder), "value").unwrap().clone(),
            )
        }
        ModValue::Function(_) => panic!("a function result"),
    }
}

/// Whether `op` queries `CalcVal` or `CalcMod`, which PLAN M1-09 gates.
fn is_calc(op: &CanonValue) -> bool {
    matches!(field(op, "fn"), Some(CanonValue::Str(f)) if f == "CalcVal" || f == "CalcMod")
}

/// What replaying one record found: its calc ops, and how many of them differ or fail.
#[derive(Default)]
struct Gated {
    ops: usize,
    differing: usize,
}

/// Replays a record. A calc op that differs or fails is counted (PLAN M1-09 gates it); any other
/// such op is the error. Queries change no state, so replay goes on past a differing calc op.
fn replay(record: &CanonValue, precision: &Precision) -> Result<Gated, String> {
    let mut replay = Replay::new(record, precision.clone());
    let CanonValue::Array(ops) = field(record, "ops").unwrap() else {
        panic!("bad ops")
    };
    let mut gated = Gated::default();
    for (index, op) in ops.iter().enumerate() {
        let calc = is_calc(op);
        gated.ops += usize::from(calc);
        let outcome = replay
            .apply(op)
            .map_err(|error| format!("op {index}: {error}"));
        let outcome = outcome.and_then(|got| {
            let want = field(op, "result");
            let (got, want) = (got.as_ref().map(canon::encode), want.map(canon::encode));
            if got == want {
                Ok(())
            } else {
                Err(format!("op {index}: want {want:?}, got {got:?}"))
            }
        });
        match outcome {
            Ok(()) => {}
            Err(_) if calc => gated.differing += 1,
            Err(error) => return Err(error),
        }
    }
    Ok(gated)
}

/// The records `ids` names, each exactly once.
fn records_named(ids: &BTreeSet<String>) -> Vec<CanonValue> {
    let records = records_in(&root().join(".cache/harness/gen_l0"), ids);
    let found: BTreeSet<String> = records.iter().map(|r| text(r, "id").to_owned()).collect();
    assert_eq!(&found, ids, "the corpus lacks records or repeats them");
    assert_eq!(records.len(), ids.len(), "the corpus repeats records");
    records
}

/// The group a record id reports under: generated, generated untagged, or a targeted group.
fn group(id: &str) -> String {
    match id.strip_prefix("moddbt#") {
        Some(rest) => format!("targeted {}", rest.split('-').next().unwrap()),
        None if id.starts_with("moddb#U") => "generated untagged".to_owned(),
        None => "generated".to_owned(),
    }
}

/// Replays every record of slice `name`: every op must match, except calc ops (PLAN M1-09),
/// which are counted.
fn replay_slice(name: &str) {
    let ids = slice_ids(name);
    let records = records_named(&ids);
    let precision = precision();
    let mut tally: BTreeMap<String, [usize; 2]> = BTreeMap::new();
    let mut failures = Vec::new();
    let mut gated = Gated::default();
    for record in &records {
        let id = text(record, "id");
        let row = tally.entry(group(id)).or_default();
        row[1] += 1;
        match replay(record, &precision) {
            Ok(found) => {
                row[0] += 1;
                gated.ops += found.ops;
                gated.differing += found.differing;
            }
            Err(error) => failures.push(format!("{id}: {error}")),
        }
    }
    for (label, [passed, total]) in &tally {
        eprintln!("{name} {label}: {passed} of {total} records match outside calc ops");
    }
    eprintln!(
        "{name}: {} of {} calc ops (gated by M1-09) differ",
        gated.differing, gated.ops
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
#[ignore = "needs the generated corpus: cargo xtask harness run gen_l0 and dump_data"]
fn l0_untagged_slice_matches_pob_bit_for_bit() {
    replay_slice("L0-M1-untagged");
}

#[test]
#[ignore = "needs the generated corpus: cargo xtask harness run gen_l0 and dump_data"]
fn l0_m1_slice_matches_pob_bit_for_bit_except_calc_ops() {
    replay_slice("L0-M1");
}

/// `globalLimit` is M2-06's, so this record is outside L0-M1: a fresh total per store level, one
/// total shared across a query's names, and both name orders.
#[test]
#[ignore = "needs the generated corpus: cargo xtask harness run gen_l0 and dump_data"]
fn l0_global_limit_record_matches_pob_bit_for_bit() {
    let ids = BTreeSet::from(["moddbt#globallimit-001".to_owned()]);
    let records = records_named(&ids);
    let gated = replay(&records[0], &precision()).unwrap();
    assert_eq!(gated.ops, 0, "the record has no calc op to exempt");
}
