//! Eval kind `l4-oracle`: a scenario fixture's goldens, the slices that apply to it, and the
//! records a candidate's answer scores to (docs/design/crosscheck.md §5, §6, §9.3, §9.5).
//!
//! The candidate answers a fixture's `build.xml` with [`Answer`]'s shape: the player's output
//! after the calculation, nested, and each actor's ModDB after setup as a `mods.json` entry.
//! Its records are `oracle` records at `L4`: one per applicable key of each actor the fixture's
//! slices name, one per extra path under a closed prefix, and `setup-mods` when a slice asks
//! for it.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use tc_canon::{self as canon, CanonKey, CanonValue, TypedPath};

use crate::Error;
use crate::compare::{Applicable, ClosedPrefixes, Scope, compare};
use crate::inventory::SliceName;
use crate::records::{Actor, Assertion, ItemId, Level, Mode, RecordKey, Records, Status};
use crate::tolerance::{self, Tolerance};

/// The eval kind of every L4 scenario fixture in oracle mode.
pub const KIND: &str = "l4-oracle";

/// A slice file, `slice.v1` (crosscheck §6), in either form.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SliceFile {
    #[serde(rename = "schema")]
    _schema: SliceSchema,
    name: String,
    mode: Vec<SliceMode>,
    fixtures: Option<Vec<String>>,
    actors: Option<Vec<SliceActor>>,
    keys: Option<Vec<String>>,
    exact_keys: Option<Vec<String>>,
    absent_keys: Option<Vec<String>>,
    setup_mods: Option<bool>,
    injected: Option<InjectedPoints>,
    level: Option<RecordLevel>,
    records: Option<Vec<String>>,
}

/// The capture points an injected run of a slice enters and leaves at, in one pass.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InjectedPoints {
    #[serde(rename = "entry")]
    _entry: String,
    #[serde(rename = "exit")]
    _exit: Vec<String>,
    #[serde(rename = "pass")]
    _pass: String,
    #[serde(rename = "hand", default)]
    _hand: Option<String>,
}

#[derive(Deserialize)]
enum SliceSchema {
    #[serde(rename = "slice.v1")]
    V1,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SliceMode {
    Oracle,
    Parser,
    Injected,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SliceActor {
    Player,
    Minion,
}

#[derive(Deserialize)]
enum RecordLevel {
    L0,
    L1,
    L2,
    L3,
}

/// The assertion class of an applicable key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyClass {
    Present,
    Exact,
    Absent,
}

/// A fixture slice that applies in oracle mode: its fixtures, actors and assertions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slice {
    fixtures: BTreeSet<String>,
    actors: Vec<Actor>,
    keys: Vec<(String, KeyClass)>,
    setup_mods: bool,
}

impl Slice {
    /// Parses the slice file `<name>.toml`. Returns `None` for a record slice, or a fixture slice
    /// whose modes leave out `oracle`: neither applies to this kind.
    ///
    /// # Errors
    ///
    /// [`Error::Schema`] for a document that is not `slice.v1`; [`Error::Invalid`] for a `name`
    /// that is not a slice name or not `name`, a slice in neither or both forms, an empty or
    /// repeated `mode`, `fixtures` or `actors` list, an empty `records` list, or `injected`
    /// points on a slice whose modes leave out `injected`, or missing from one whose modes list
    /// it.
    pub fn parse(name: &SliceName, text: &str) -> Result<Option<Self>, Error> {
        let file: SliceFile = toml::from_str(text).map_err(|source| Error::Schema {
            what: "slice",
            source: source.into(),
        })?;
        if file.name != name.as_str() {
            return Err(Error::invalid("slice name", &file.name));
        }
        if file.mode.is_empty() || has_repeat(&file.mode) {
            return Err(Error::invalid("slice mode", name.as_str()));
        }
        if file.mode.contains(&SliceMode::Injected) != file.injected.is_some() {
            return Err(Error::invalid("slice injected", name.as_str()));
        }
        let fixture_form = [
            file.fixtures.is_some(),
            file.actors.is_some(),
            file.keys.is_some(),
            file.exact_keys.is_some(),
            file.absent_keys.is_some(),
            file.setup_mods.is_some(),
            file.injected.is_some(),
        ];
        let record_form = [file.level.is_some(), file.records.is_some()];
        match (fixture_form.contains(&true), record_form.contains(&true)) {
            (false, true)
                if file.level.is_some() && file.records.as_ref().is_some_and(|r| !r.is_empty()) =>
            {
                Ok(None)
            }
            (true, false) => Self::fixture_slice(name, file),
            _ => Err(Error::invalid("slice form", name.as_str())),
        }
    }

    fn fixture_slice(name: &SliceName, file: SliceFile) -> Result<Option<Self>, Error> {
        let invalid = |field| Error::invalid(field, name.as_str());
        let fixtures = file.fixtures.unwrap_or_default();
        let actors = file.actors.unwrap_or_default();
        if fixtures.is_empty() || has_repeat(&fixtures) {
            return Err(invalid("slice fixtures"));
        }
        if actors.is_empty() || has_repeat(&actors) {
            return Err(invalid("slice actors"));
        }
        let classes = [
            (file.keys, KeyClass::Present),
            (file.exact_keys, KeyClass::Exact),
            (file.absent_keys, KeyClass::Absent),
        ];
        let keys: Vec<(String, KeyClass)> = classes
            .into_iter()
            .flat_map(|(list, class)| {
                list.unwrap_or_default()
                    .into_iter()
                    .map(move |k| (k, class))
            })
            .collect();
        let slice = Self {
            fixtures: fixtures.into_iter().collect(),
            actors: actors
                .into_iter()
                .map(|actor| match actor {
                    SliceActor::Player => Actor::Player,
                    SliceActor::Minion => Actor::Minion,
                })
                .collect(),
            keys,
            setup_mods: file.setup_mods.unwrap_or(false),
        };
        applicable(slice.keys.iter().map(|(key, class)| (key.as_str(), *class)))?;
        Ok(file.mode.contains(&SliceMode::Oracle).then_some(slice))
    }
}

fn has_repeat<T: PartialEq>(list: &[T]) -> bool {
    list.iter()
        .enumerate()
        .any(|(at, item)| list.iter().skip(at + 1).any(|other| other == item))
}

/// The assertions of `keys`, each a typed path with its class.
fn applicable<'k>(keys: impl Iterator<Item = (&'k str, KeyClass)>) -> Result<Applicable, Error> {
    let (mut present, mut exact, mut absent) = (Vec::new(), Vec::new(), Vec::new());
    for (key, class) in keys {
        match class {
            KeyClass::Present => present.push(key),
            KeyClass::Exact => exact.push(key),
            KeyClass::Absent => absent.push(key),
        }
    }
    Applicable::new(&present, &exact, &absent)
}

/// What applies to one fixture: the union of the oracle-mode slices that list it.
#[derive(Clone, Debug)]
pub struct Applicability {
    actors: BTreeMap<Actor, (Applicable, Vec<TypedPath>)>,
    setup_mods: bool,
}

impl Applicability {
    /// The assertions `slices` make about fixture `fixture`, per actor, and whether any of them
    /// asks for the `setup-mods` record. A key two slices list with one class counts once.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] for a key two slices list with different classes, or an applicable key
    /// under an absent key of another slice.
    pub fn of<'s>(
        fixture: &ItemId,
        slices: impl IntoIterator<Item = &'s Slice>,
    ) -> Result<Self, Error> {
        let mut keys: BTreeMap<Actor, BTreeMap<&str, KeyClass>> = BTreeMap::new();
        let mut setup_mods = false;
        for slice in slices {
            if !slice.fixtures.contains(fixture.as_str()) {
                continue;
            }
            setup_mods |= slice.setup_mods;
            for actor in &slice.actors {
                let actor_keys = keys.entry(*actor).or_default();
                for (key, class) in &slice.keys {
                    if *actor_keys.entry(key).or_insert(*class) != *class {
                        return Err(Error::invalid("slice key class", key));
                    }
                }
            }
        }
        let actors = keys
            .into_iter()
            .map(|(actor, keys)| {
                let paths = keys
                    .keys()
                    .map(|key| TypedPath::parse(key).map_err(|_| Error::invalid("key", key)))
                    .collect::<Result<_, _>>()?;
                let assertions = applicable(keys.into_iter())?;
                Ok((actor, (assertions, paths)))
            })
            .collect::<Result<_, Error>>()?;
        Ok(Self { actors, setup_mods })
    }

    /// The keys of the item's applicable records: each applicable key of each actor, and
    /// `setup-mods`.
    fn record_keys(&self, item: &ItemId) -> Vec<RecordKey> {
        let key = |actor, assertion| RecordKey {
            mode: Mode::Oracle,
            level: Level::L4,
            item: item.clone(),
            actor,
            assertion,
        };
        let paths = self.actors.iter().flat_map(|(actor, (_, paths))| {
            paths
                .iter()
                .filter_map(|path| Assertion::try_from(path.clone()).ok())
                .map(|assertion| key(*actor, assertion))
        });
        let setup = self
            .setup_mods
            .then(|| key(Actor::Player, Assertion::SetupMods));
        paths.chain(setup).collect()
    }
}

/// A fixture's goldens: PoB's player and minion outputs (`golden.json`) and its ModDBs after
/// setup (`mods.json`).
#[derive(Clone, Debug, PartialEq)]
pub struct Golden {
    player: CanonValue,
    minion: Option<CanonValue>,
    mods: BTreeMap<CanonKey, CanonValue>,
}

impl Golden {
    /// Reads `golden.json` (`golden-build.v1`) and `mods.json` (`golden-mods.v1`).
    ///
    /// # Errors
    ///
    /// [`Error::Schema`] for JSON that does not parse; [`Error::Invalid`] for another schema, or
    /// actors that are not output tables or `mods.json` actor entries.
    pub fn parse(golden: &[u8], mods: &[u8]) -> Result<Self, Error> {
        let golden: serde_json::Value =
            serde_json::from_slice(golden).map_err(|source| Error::Schema {
                what: "golden.json",
                source: source.into(),
            })?;
        if golden["schema"] != "golden-build.v1" {
            return Err(Error::invalid(
                "golden.json schema",
                &golden["schema"].to_string(),
            ));
        }
        let actors = &golden["actors"];
        let player = flat_output(&actors["player"]["output"])?;
        let minion = match &actors["minion"] {
            serde_json::Value::Null => None,
            minion => Some(flat_output(&minion["output"])?),
        };
        let mods = canon::decode(mods).map_err(|_| Error::invalid("mods.json", "not canon"))?;
        if field(&mods, "schema") != Some(&CanonValue::Str("golden-mods.v1".to_owned())) {
            return Err(Error::invalid("mods.json schema", "not golden-mods.v1"));
        }
        let Some(CanonValue::Object(mods)) = field(&mods, "actors") else {
            return Err(Error::invalid("mods.json actors", "not a table"));
        };
        for entry in mods.values() {
            layers(entry).ok_or_else(|| Error::invalid("mods.json actor", "no layers"))?;
        }
        Ok(Self {
            player,
            minion,
            mods: mods.clone(),
        })
    }
}

/// A flattened output in `golden.json`, decoded into its nested table.
fn flat_output(output: &serde_json::Value) -> Result<CanonValue, Error> {
    let bytes = serde_json::to_vec(output).map_err(|source| Error::Schema {
        what: "golden.json",
        source: source.into(),
    })?;
    canon::decode_flat(&bytes).map_err(|_| Error::invalid("golden.json output", "not flat canon"))
}

fn field<'v>(value: &'v CanonValue, key: &str) -> Option<&'v CanonValue> {
    match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.to_owned())),
        _ => None,
    }
}

/// Each layer's `mods` of a `mods.json` actor entry, encoded in canon.
fn layers(entry: &CanonValue) -> Option<Vec<String>> {
    let Some(CanonValue::Array(layers)) = field(entry, "layers") else {
        return None;
    };
    layers
        .iter()
        .map(|layer| field(layer, "mods").map(canon::encode))
        .collect()
}

/// A candidate's answer for one fixture: `{"output": <player output, nested>, "mods":
/// {<actor>: <mods.json actor entry>...}}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    output: CanonValue,
    mods: BTreeMap<CanonKey, CanonValue>,
}

impl Answer {
    /// Reads the answer from a response's `output`.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] for an output that is not in the canonical form, or not this shape.
    pub fn from_output(output: &serde_json::Value) -> Result<Self, Error> {
        let invalid = |what| Error::invalid("l4-oracle answer", what);
        let bytes = serde_json::to_vec(output).map_err(|_| invalid("not JSON"))?;
        let answer = canon::decode(&bytes).map_err(|_| invalid("not canon"))?;
        let CanonValue::Object(mut fields) = answer else {
            return Err(invalid("not a table"));
        };
        let output = fields.remove(&CanonKey::Str("output".to_owned()));
        let mods = fields.remove(&CanonKey::Str("mods".to_owned()));
        match (output, mods) {
            (Some(output), Some(CanonValue::Object(mods))) if fields.is_empty() => {
                Ok(Self { output, mods })
            }
            _ => Err(invalid("not {output, mods}")),
        }
    }
}

/// What the fixture's records are scored with: the side's tolerance and closed prefixes.
#[derive(Clone, Copy, Debug)]
pub struct Policy<'p> {
    /// The tolerance file.
    pub tolerance: &'p Tolerance,
    /// The closed output prefixes.
    pub closed: &'p ClosedPrefixes,
}

/// The records of fixture `item`: its applicable records, scored from `answer` against
/// `golden` under `policy`, or all `ERROR` when the candidate gave no answer (`None`), an
/// answer of the wrong shape, or an output path no record can hold (crosscheck §9.5).
///
/// Spec: crosscheck.md §5.2, §9.3, §9.5.
///
/// # Errors
///
/// [`Error::Config`] when the comparison aborts: a stale slice, an ambiguous or excluded
/// override.
pub fn score(
    item: &ItemId,
    applicability: &Applicability,
    golden: &Golden,
    answer: Option<&serde_json::Value>,
    policy: Policy<'_>,
) -> Result<Records, Error> {
    let answer = answer.and_then(|output| Answer::from_output(output).ok());
    if let Some(answer) = answer
        && let Some(records) = scored(item, applicability, golden, &answer, policy)?
    {
        return Ok(records);
    }
    let mut records = Records::default();
    for key in applicability.record_keys(item) {
        records.insert(key, Status::Error)?;
    }
    Ok(records)
}

/// The scored records, or `None` when the answer cannot be scored.
fn scored(
    item: &ItemId,
    applicability: &Applicability,
    golden: &Golden,
    answer: &Answer,
    policy: Policy<'_>,
) -> Result<Option<Records>, Error> {
    let mut records = Records::default();
    let key = |actor, assertion| RecordKey {
        mode: Mode::Oracle,
        level: Level::L4,
        item: item.clone(),
        actor,
        assertion,
    };
    for (actor, (assertions, _)) in &applicability.actors {
        let (expected, actual) = match actor {
            Actor::Minion => (golden.minion.as_ref(), None),
            Actor::Player | Actor::None => (Some(&golden.player), Some(&answer.output)),
        };
        let Ok(actual) = actual.map_or(Ok(BTreeMap::new()), canon::flatten) else {
            return Ok(None);
        };
        let expected = expected
            .map_or(Ok(BTreeMap::new()), canon::flatten)
            .map_err(|_| Error::invalid("golden output", "not a table"))?;
        let scope = Scope {
            level: tolerance::Level::L4,
            applicable: assertions,
            closed: policy.closed,
        };
        let comparison = compare(policy.tolerance, &scope, &expected, &actual)?;
        for (path, verdict) in comparison.gate {
            let Ok(assertion) = Assertion::try_from(path) else {
                return Ok(None);
            };
            records.insert(key(*actor, assertion), Status::from(verdict))?;
        }
    }
    if applicability.setup_mods {
        let status = if setup_mods_match(&golden.mods, &answer.mods) {
            Status::Pass
        } else {
            Status::Fail
        };
        records.insert(key(Actor::Player, Assertion::SetupMods), status)?;
    }
    Ok(Some(records))
}

/// The `setup-mods` rule: the same actors, and for each the same number of layers with every
/// layer's `mods` byte-identical in canon, order included (crosscheck §5.2).
fn setup_mods_match(
    golden: &BTreeMap<CanonKey, CanonValue>,
    answer: &BTreeMap<CanonKey, CanonValue>,
) -> bool {
    golden.len() == answer.len()
        && golden.iter().all(|(actor, entry)| {
            answer
                .get(actor)
                .and_then(layers)
                .is_some_and(|ours| layers(entry) == Some(ours))
        })
}

/// The closed output prefixes `outputs.toml` declares (crosscheck §5.1): `/<pob>` of each closed
/// list collection and table, and `/<key>` of each key of a closed keyed collection.
///
/// # Errors
///
/// [`Error::Schema`] for text that is not TOML; [`Error::Invalid`] for a closed entry without
/// its `pob` name or keys, or a prefix that is not a typed path.
pub fn closed_prefixes(outputs: &str) -> Result<ClosedPrefixes, Error> {
    let table: toml::Table = toml::from_str(outputs).map_err(|source| Error::Schema {
        what: "outputs.toml",
        source: source.into(),
    })?;
    let entries = |name: &str| {
        table
            .get(name)
            .and_then(toml::Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
    };
    let mut prefixes = Vec::new();
    for entry in entries("collection").iter().chain(entries("table")) {
        if entry.get("closed").and_then(toml::Value::as_bool) != Some(true) {
            continue;
        }
        let names = match entry.get("shape").and_then(toml::Value::as_str) {
            Some("keyed") => entry
                .get("keys")
                .and_then(toml::Value::as_array)
                .map(Vec::as_slice),
            _ => entry.get("pob").map(std::slice::from_ref),
        };
        let names = names.ok_or_else(|| Error::invalid("closed entry", "no pob or keys"))?;
        for name in names {
            let name = name
                .as_str()
                .ok_or_else(|| Error::invalid("closed entry", "name is not a string"))?;
            prefixes.push(format!("/{name}"));
        }
    }
    let prefixes: Vec<&str> = prefixes.iter().map(String::as_str).collect();
    ClosedPrefixes::new(&prefixes)
}

#[cfg(test)]
mod tests;
