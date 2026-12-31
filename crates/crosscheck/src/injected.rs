//! The injected checkpoint of a `trace.v2` capture (docs/design/crosscheck.md §7.4, design note
//! 0011 §2, §3): the capture's state, with its references resolved through the object pool, in
//! the form [`tc_engine::testkit::ctx_from_checkpoint`] builds a state from.

mod pass_state;
mod skill_state;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{Modifier, OutputName, VarId};
use tc_data::GameData;
use tc_engine::testkit::{ActorCheckpoint, Checkpoint, Layer, SkillCheckpoint};
use tc_engine::{ActorRef, Hand, HandStat, OutStat, SkillId, ValueKind};

use crate::Error;
use crate::attribution::{INSTANCES_CAP, InstanceKey, Name, parse_trace_captures};

/// The env actors a capture's state may hold layers of, in [`ActorRef`] order.
const ACTORS: [(&str, ActorRef); 3] = [
    ("player", ActorRef::Player),
    ("enemy", ActorRef::Enemy),
    ("minion", ActorRef::Minion),
];

/// The checkpoint of the capture `key` in the `trace.v2` document `bytes`, in
/// [`Checkpoint::canonical`] order: each env actor's ModDb and output numbers (its own from the
/// capture's output, the others' from its `stats`), and the capture's skill with its ModList
/// layers.
///
/// # Errors
///
/// [`Error::TooLarge`] above [`INSTANCES_CAP`]; [`Error::Schema`] for a document that is not
/// JSON; [`Error::Invalid`] for a document that is not `trace.v2`, no capture at `key` or one
/// whose state lacks `data`, `refs`, `stats`, the layers of its actor, another actor's stats or
/// the ModList of its skill; an unresolved reference, a layer of another class, a cycle of
/// layers, a layer without its `mods`, `conditions` or `multipliers`, or a mod, condition or
/// multiplier the model does not read.
pub fn checkpoint(bytes: &[u8], key: &InstanceKey) -> Result<Checkpoint, Error> {
    decode(bytes, key, None)
}

/// The checkpoint of the capture `key`, as [`checkpoint`] reads it, with the skill's flags,
/// data and cfgs and its actor's weapons from the capture's skill state, resolved through
/// `data`.
///
/// # Errors
///
/// Every error of [`checkpoint`]; [`Error::Invalid`] for a skill state field the model does not
/// read, a reference the game data does not hold, a hand cfg whose `skillCond` does not inherit
/// the skill cfg's, or a value of the wrong type.
pub fn checkpoint_with(
    bytes: &[u8],
    key: &InstanceKey,
    data: &GameData,
) -> Result<Checkpoint, Error> {
    decode(bytes, key, Some(data))
}

fn decode(bytes: &[u8], key: &InstanceKey, data: Option<&GameData>) -> Result<Checkpoint, Error> {
    let trace: Value = crate::driver::parse_capped("trace", bytes, INSTANCES_CAP)?;
    if trace["schema"] != "trace.v2" {
        return Err(Error::invalid(
            "trace.v2 schema",
            &trace["schema"].to_string(),
        ));
    }
    let wanted = key.to_string();
    let capture = trace["captures"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|capture| instance_id(capture) == wanted)
        .ok_or_else(|| Error::invalid("capture", &wanted))?;
    let state = &capture["state"];
    for kind in ["data", "refs", "stats"] {
        if state.get(kind).is_none() {
            return Err(Error::invalid(
                "capture state",
                &format!("{wanted}: no {kind}"),
            ));
        }
    }
    let refs = refs(&state["refs"])?;
    if !refs.contains_key(&format!("/layers/{}", key.actor)) {
        return Err(Error::invalid("actor layers", &wanted));
    }
    let pool = Pool(trace["objects"].as_object());
    let (mut actors, layer_ids) = env_actors(capture, key, &refs, &pool)?;
    let skill = match (&key.skill, refs.get("/skill/modList")) {
        (Some(skill), Some(id)) => {
            let actor = ACTORS
                .iter()
                .find(|(name, _)| *name == key.actor.as_str())
                .map(|(_, actor)| *actor)
                .ok_or_else(|| Error::invalid("skill actor", key.actor.as_str()))?;
            let mod_db = layer_ids.get(key.actor.as_str()).copied();
            let skill_id = SkillId::new(skill.as_str())
                .map_err(|_| Error::invalid("skill", skill.as_str()))?;
            let entry = actors.iter_mut().find(|entry| entry.actor == actor);
            let calc = match data {
                Some(data) => skill_calc(&state["data"], key, &refs, &pool, data, entry)?,
                None => None,
            };
            Some(SkillCheckpoint {
                id: skill_id,
                actor,
                layers: pool.skill_layers(id, mod_db)?,
                calc,
            })
        }
        (Some(_), None) => return Err(Error::invalid("skill modList", &wanted)),
        (None, _) => None,
    };
    let (env, locals) = match data {
        Some(_) => (env(&state["data"])?, locals(&state["data"])?),
        None => (None, Vec::new()),
    };
    Ok(Checkpoint {
        actors,
        skill,
        env,
        locals,
    }
    .canonical())
}

/// The env actors of `capture` with their layers and outputs, and each one's layer id.
fn env_actors<'r>(
    capture: &Value,
    key: &InstanceKey,
    refs: &'r BTreeMap<String, String>,
    pool: &Pool<'_>,
) -> Result<(Vec<ActorCheckpoint>, BTreeMap<&'static str, &'r str>), Error> {
    let state = &capture["state"];
    let mut actors = Vec::new();
    let mut layer_ids = BTreeMap::new();
    for (name, actor) in ACTORS {
        let Some(id) = refs.get(&format!("/layers/{name}")) else {
            continue;
        };
        let output = if key.actor.as_str() == name {
            &capture["output"]
        } else {
            state["stats"]
                .get(name)
                .ok_or_else(|| Error::invalid("actor stats", name))?
        };
        let outputs = outputs(output)?;
        actors.push(ActorCheckpoint {
            actor,
            layers: pool.mod_db_layers(id)?,
            stats: outputs.numbers,
            weapons: [None, None],
            weapon_ranges: [None, None],
            flags: outputs.flags,
            hands: outputs.hands,
            offence: None,
        });
        layer_ids.insert(name, id.as_str());
    }
    Ok((actors, layer_ids))
}

/// The skill's calc from the capture's skill state, if captured, with its actor's weapons and
/// offence call set on `actor`.
fn skill_calc(
    data: &Value,
    key: &InstanceKey,
    refs: &BTreeMap<String, String>,
    pool: &Pool<'_>,
    game: &GameData,
    actor: Option<&mut ActorCheckpoint>,
) -> Result<Option<tc_engine::testkit::SkillCalcCheckpoint>, Error> {
    let Some(skill_state) = data.get("skill") else {
        return Ok(None);
    };
    let skill_state = canon_of(skill_state, "skill state")?;
    let (calc, weapons) = skill_state::decode(&skill_state, refs, pool, game, key.actor.as_str())?;
    let offence = offence(data, key, &calc.flags)?;
    if let Some(actor) = actor {
        (actor.weapons, actor.weapon_ranges) = weapons;
        actor.offence = offence;
    }
    Ok(Some(calc))
}

/// The offence call the capture's locals hold: the pass list, checked against the current
/// pass, if the point lists it.
fn offence(
    data: &Value,
    key: &InstanceKey,
    flags: &tc_engine::SkillFlags,
) -> Result<Option<tc_engine::testkit::OffenceCheckpoint>, Error> {
    let locals = &data["locals"];
    if let Some(pass) = locals.get("pass") {
        let hand = key.hand.as_ref().map(Name::as_str);
        pass_state::check_pass(&canon_of(pass, "pass")?, hand)?;
    }
    let Some(passes) = locals.get("passList") else {
        return Ok(None);
    };
    pass_state::offence(&canon_of(passes, "pass list")?, flags).map(Some)
}

/// The capture's env inputs, if captured.
fn env(data: &Value) -> Result<Option<tc_engine::testkit::EnvCheckpoint>, Error> {
    data.get("env")
        .map(|env| pass_state::env(&canon_of(env, "env")?))
        .transpose()
}

/// The capture's number locals.
fn locals(data: &Value) -> Result<Vec<(Box<str>, f64)>, Error> {
    match data.get("locals") {
        Some(locals) => Ok(pass_state::number_locals(&canon_of(locals, "locals")?)),
        None => Ok(Vec::new()),
    }
}

/// The id `point|actor|skill|hand|pass|occurrence` of a capture.
fn instance_id(capture: &Value) -> String {
    let part = |name: &str| match &capture[name] {
        Value::String(text) => text.clone(),
        Value::Null => "-".to_owned(),
        other => other.to_string(),
    };
    ["point", "actor", "skill", "hand", "pass", "occurrence"]
        .map(part)
        .join("|")
}

/// A `refs` member: typed path to reference, or the empty marker.
fn refs(value: &Value) -> Result<BTreeMap<String, String>, Error> {
    let Some(members) = value.as_object() else {
        return Err(Error::invalid("refs", &value.to_string()));
    };
    if members.contains_key("$t") {
        return Ok(BTreeMap::new());
    }
    members
        .iter()
        .map(|(path, target)| match target.as_str() {
            Some(target) => Ok((path.clone(), target.to_owned())),
            None => Err(Error::invalid("reference", path)),
        })
        .collect()
}

/// A trace's object pool.
struct Pool<'t>(Option<&'t Map<String, Value>>);

impl Pool<'_> {
    /// The pooled object `reference` names, with its references.
    fn object(&self, reference: &str) -> Result<(&Value, BTreeMap<String, String>), Error> {
        let object = reference
            .strip_prefix("object:")
            .and_then(|id| self.0?.get(id))
            .ok_or_else(|| Error::invalid("object reference", reference))?;
        Ok((object, refs(&object["refs"])?))
    }

    /// The ModDb `reference` and its parent ModDbs, the nearest first.
    fn mod_db_layers(&self, reference: &str) -> Result<Vec<Layer>, Error> {
        let mut layers = Vec::new();
        let mut seen = BTreeSet::new();
        let mut at = Some(reference.to_owned());
        while let Some(reference) = at {
            if !seen.insert(reference.clone()) {
                return Err(Error::invalid("layer cycle", &reference));
            }
            let (object, refs) = self.object(&reference)?;
            if object["class"] != "ModDB" {
                return Err(Error::invalid("ModDb layer", &reference));
            }
            layers.push(layer(&object["data"], LayerClass::ModDb)?);
            at = refs.get("/parent").cloned();
            if at.is_none() && object["data"]["parent"] != false {
                return Err(Error::invalid("ModDb parent", &reference));
            }
        }
        Ok(layers)
    }

    /// The ModList layers from `reference` up to the ModDb `mod_db`, which is not listed.
    fn skill_layers(&self, reference: &str, mod_db: Option<&str>) -> Result<Vec<Layer>, Error> {
        let mut layers = Vec::new();
        let mut seen = BTreeSet::new();
        let mut at = reference.to_owned();
        while Some(at.as_str()) != mod_db {
            if !seen.insert(at.clone()) {
                return Err(Error::invalid("layer cycle", &at));
            }
            let (object, refs) = self.object(&at)?;
            if object["class"] != "ModList" {
                return Err(Error::invalid("skill layer", &at));
            }
            layers.push(layer(&object["data"], LayerClass::ModList)?);
            at = refs
                .get("/parent")
                .cloned()
                .ok_or_else(|| Error::invalid("skill layer parent", &at))?;
        }
        Ok(layers)
    }
}

/// How a layer keeps its mods.
#[derive(Clone, Copy)]
enum LayerClass {
    ModDb,
    ModList,
}

/// A layer from a pooled object's `data`: a ModDb's `mods` by name or a ModList's array part,
/// and its `conditions` and `multipliers`.
fn layer(data: &Value, class: LayerClass) -> Result<Layer, Error> {
    let data = canon_of(data, "layer data")?;
    let entries = table(&data);
    let field = |name: &'static str| {
        entries
            .get(&CanonKey::Str(name.to_owned()))
            .ok_or_else(|| Error::invalid("layer field", name))
    };
    let decode = |value: &CanonValue| {
        Modifier::try_from(value).map_err(|err| Error::invalid("mod", &err.to_string()))
    };
    let mods = match class {
        LayerClass::ModDb => table(field("mods")?)
            .values()
            .flat_map(items)
            .map(decode)
            .collect::<Result<_, _>>()?,
        LayerClass::ModList => match &data {
            CanonValue::Array(list) => list.iter().map(decode).collect::<Result<_, _>>()?,
            _ => entries
                .iter()
                .filter(|(key, _)| matches!(key, CanonKey::Int(_)))
                .map(|(_, value)| decode(value))
                .collect::<Result<_, _>>()?,
        },
    };
    let vars = |name: &'static str| -> Result<Vec<(VarId, CanonValue)>, Error> {
        let named = table(field(name)?);
        let vars = named.into_iter().map(|(key, value)| match key {
            CanonKey::Str(var) => Ok((VarId::from_pob(&var), value)),
            CanonKey::Int(_) => Err(Error::invalid("var", name)),
        });
        vars.collect()
    };
    let conditions = vars("conditions")?
        .into_iter()
        .map(|(var, value)| match value {
            CanonValue::Bool(set) => Ok((var, set)),
            _ => Err(Error::invalid("condition", var.pob_name())),
        })
        .collect::<Result<_, _>>()?;
    let multipliers = vars("multipliers")?
        .into_iter()
        .map(|(var, value)| match value {
            CanonValue::Number(n) => Ok((var, n)),
            _ => Err(Error::invalid("multiplier", var.pob_name())),
        })
        .collect::<Result<_, _>>()?;
    Ok(Layer {
        mods,
        conditions,
        multipliers,
    })
}

/// A value of a capture's state, in canon nested form.
fn canon_of(value: &Value, field: &'static str) -> Result<CanonValue, Error> {
    canon::decode(value.to_string().as_bytes()).map_err(|_| Error::invalid(field, "not canon"))
}

/// The entries of a table; none for any other value.
fn table(value: &CanonValue) -> BTreeMap<CanonKey, CanonValue> {
    match value {
        CanonValue::Object(entries) => entries.clone(),
        CanonValue::Array(items) => (1..)
            .zip(items)
            .filter_map(|(index, item)| {
                let key = canon::IntKey::try_from(index).ok()?;
                Some((CanonKey::Int(key), item.clone()))
            })
            .collect(),
        _ => BTreeMap::new(),
    }
}

/// The items of a sequence; none for any other value.
fn items(value: &CanonValue) -> Vec<&CanonValue> {
    match value {
        CanonValue::Array(items) => items.iter().collect(),
        _ => Vec::new(),
    }
}

/// What a flattened output holds that the engine state models.
#[derive(Default)]
struct Outputs {
    /// The numbers at the top level, by name.
    numbers: Vec<(OutputName, f64)>,
    /// The flags at the top level.
    flags: Vec<(OutStat, bool)>,
    /// The hand tables.
    hands: [Option<Vec<(HandStat, f64)>>; 2],
}

/// The numbers, flags and hand tables of a flattened output; none for an absent or empty output.
/// Top-level values the engine state does not model, strings, other tables and booleans that
/// are not flags, are left out.
fn outputs(output: &Value) -> Result<Outputs, Error> {
    let mut outputs = Outputs::default();
    if !output.as_object().is_some_and(|o| !o.contains_key("$t")) {
        return Ok(outputs);
    }
    let nested = canon::decode_flat(output.to_string().as_bytes())
        .map_err(|_| Error::invalid("output", "not in the flattened form"))?;
    for (key, value) in table(&nested) {
        let CanonKey::Str(name) = key else { continue };
        let hand = Hand::ALL.into_iter().find(|hand| hand.pob_name() == name);
        match (value, hand) {
            (CanonValue::Number(n), None) => outputs.numbers.push((OutputName::from_pob(&name), n)),
            (CanonValue::Bool(set), None) => {
                if let Some(stat) = OutStat::from_pob(&name).filter(|s| s.kind() == ValueKind::Bool)
                {
                    outputs.flags.push((stat, set));
                }
            }
            (value, Some(hand)) => {
                outputs.hands[usize::from(hand == Hand::OffHand)] = Some(hand_table(&value, hand)?);
            }
            _ => {}
        }
    }
    Ok(outputs)
}

/// The stats of `hand`'s table `value`, each a number.
fn hand_table(value: &CanonValue, hand: Hand) -> Result<Vec<(HandStat, f64)>, Error> {
    table(value)
        .into_iter()
        .map(|(key, value)| {
            let at = format!("{}/{key:?}", hand.pob_name());
            match (key, value) {
                (CanonKey::Str(name), CanonValue::Number(n)) => HandStat::from_pob(&name)
                    .map(|stat| (stat, n))
                    .ok_or_else(|| Error::invalid("hand stat", &at)),
                _ => Err(Error::invalid("hand stat", &at)),
            }
        })
        .collect()
}

/// The pass of the entry instances an injected slice runs from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliceHand {
    /// The `Skill` pass, which has no hand.
    Skill,
    /// The main hand's pass.
    MainHand,
    /// The off hand's pass.
    OffHand,
}

impl SliceHand {
    /// Whether an instance of `hand` belongs to this pass.
    fn holds(self, hand: Option<&Name>) -> bool {
        let hand = hand.map(Name::as_str);
        match self {
            Self::Skill => hand.is_none(),
            Self::MainHand => hand == Some(Hand::MainHand.pob_name()),
            Self::OffHand => hand == Some(Hand::OffHand.pob_name()),
        }
    }
}

impl std::str::FromStr for SliceHand {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        match text {
            "skill" => Ok(Self::Skill),
            "main-hand" => Ok(Self::MainHand),
            "off-hand" => Ok(Self::OffHand),
            other => Err(Error::invalid("slice hand", other)),
        }
    }
}

/// The capture points an injected slice runs between (docs/design/crosscheck.md §6, §7.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InjectedPoints {
    /// The point whose state is injected.
    pub entry: Name,
    /// The points the run may leave at: an entry instance's exit is the next capture of its
    /// actor, skill and pass at the entry point or one of these.
    pub exit: Vec<Name>,
    /// The pass both instances belong to.
    pub pass: Name,
    /// The pass of the entry instances the slice runs from, for a per-pass entry point; other
    /// entry instances are not paired.
    pub hand: Option<SliceHand>,
}

/// The `(entry, exit)` instance pairs of `actor` in `points.pass` in the trace `bytes`, in
/// capture order: each entry instance in `points.hand`, if given, with the next capture of the
/// same skill at the entry point or an exit point, which must be at an exit point.
///
/// # Errors
///
/// Every error of [`parse_trace_captures`]; [`Error::Invalid`] for a trace that is not
/// `trace.v2`, when the entry point has no instance of `actor` in the pass, an entry instance
/// carries no state, or the next capture after an entry instance is missing or not at an exit
/// point.
pub fn instance_pairs(
    bytes: &[u8],
    points: &InjectedPoints,
    actor: &Name,
) -> Result<Vec<(InstanceKey, InstanceKey)>, Error> {
    let trace: Value = crate::driver::parse_capped("trace", bytes, INSTANCES_CAP)?;
    if trace["schema"] != "trace.v2" {
        return Err(Error::invalid(
            "trace.v2 schema",
            &trace["schema"].to_string(),
        ));
    }
    let captures = trace["captures"].as_array().map_or(&[][..], Vec::as_slice);
    let at_points: Vec<(InstanceKey, bool)> = parse_trace_captures(bytes)?
        .into_iter()
        .zip(captures)
        .map(|(instance, capture)| (instance.key, capture.get("state").is_some()))
        .filter(|(key, _)| {
            key.actor == *actor
                && key.pass == points.pass
                && (key.point == points.entry || points.exit.contains(&key.point))
        })
        .collect();
    let mut pairs = Vec::new();
    for (at, (entry, has_state)) in at_points.iter().enumerate() {
        let held = points
            .hand
            .is_none_or(|hand| hand.holds(entry.hand.as_ref()));
        if entry.point != points.entry || !held {
            continue;
        }
        if !has_state {
            return Err(Error::invalid("injected entry state", &entry.to_string()));
        }
        let exit = at_points
            .iter()
            .skip(at + 1)
            .map(|(key, _)| key)
            .find(|key| key.skill == entry.skill)
            .filter(|key| points.exit.contains(&key.point))
            .ok_or_else(|| Error::invalid("injected exit", &entry.to_string()))?;
        pairs.push((entry.clone(), exit.clone()));
    }
    if pairs.is_empty() {
        return Err(Error::invalid("injected entry", &points.entry.to_string()));
    }
    Ok(pairs)
}
