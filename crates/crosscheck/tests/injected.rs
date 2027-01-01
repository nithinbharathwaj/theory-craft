//! PLAN M3-02: the injected state of an `offence.entry` capture, re-projected, equals the
//! capture, on three pass-validation fixtures (a dual wield, Full DPS with two skills, and a
//! minion with the enemy).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde_json::Value;
use tc_core::canon::{self, CanonKey, CanonValue, IntKey};
use tc_core::model::ModValue;
use tc_core::model::{OutputName, VarId};
use tc_crosscheck::Error;
use tc_crosscheck::attribution::{InstanceKey, Name, parse_trace_captures};
use tc_crosscheck::data::load_dir;
use tc_crosscheck::injected::{
    InjectedPoints, SliceHand, checkpoint, checkpoint_with, instance_pairs,
};
use tc_data::GameData;
use tc_engine::offence::{AttackHands, PassList};
use tc_engine::testkit::{Checkpoint, ConfigValue, Layer, ctx_from_checkpoint};
use tc_engine::{ActorRef, Hand, HandStat};
use tc_moddb::Precision;

const FIXTURES: [&str; 3] = [
    "pass-dual-wield-maces-warrior-l50",
    "pass-fulldps-two-skills-sorceress-l50",
    "pass-minion-enemy-witch-l50",
];

fn trace(id: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path: PathBuf = root.join(format!("tests/crosscheck/golden/L4/{id}/trace.json"));
    fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

/// The `offence.entry` keys of a trace, in capture order.
fn entry_keys(bytes: &[u8]) -> Vec<InstanceKey> {
    let captures = parse_trace_captures(bytes).unwrap();
    captures
        .into_iter()
        .map(|instance| instance.key)
        .filter(|key| key.point.as_str() == "offence.entry")
        .collect()
}

/// The capture `key` of the trace document.
fn capture<'d>(doc: &'d Value, key: &InstanceKey) -> &'d Value {
    doc["captures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|capture| {
            capture["point"] == key.point.as_str()
                && capture["pass"] == key.pass.as_str()
                && capture["actor"] == key.actor.as_str()
                && capture["skill"] == key.skill.as_ref().map_or("", |s| s.as_str())
                && capture["occurrence"] == key.occurrence.get()
        })
        .unwrap()
}

/// The pooled object `reference` names.
fn object<'d>(doc: &'d Value, reference: &str) -> &'d Value {
    &doc["objects"][reference.strip_prefix("object:").unwrap()]
}

/// The canon of each layer object's data from `reference` until `stop`, as the trace holds it,
/// without a ModDb's `parent` marker and `actor` (an empty table on Full DPS's setup ModDb).
fn raw_layers(doc: &Value, reference: &str, stop: Option<&str>) -> Vec<String> {
    let mut layers = Vec::new();
    let mut at = Some(reference);
    while let Some(reference) = at.filter(|at| Some(*at) != stop) {
        let object = object(doc, reference);
        let mut data = object["data"].clone();
        let fields = data.as_object_mut().unwrap();
        fields.remove("parent");
        fields.remove("actor");
        let data = canon::decode(data.to_string().as_bytes()).unwrap();
        layers.push(canon::encode(&data));
        at = object["refs"]["/parent"].as_str();
    }
    layers
}

/// A table's value as canon holds it: empty, a sequence for keys `1..n`, or an object.
fn table_value(entries: BTreeMap<CanonKey, CanonValue>) -> CanonValue {
    let sequence = (1..).zip(entries.keys()).all(|(index, key)| {
        matches!(key, CanonKey::Int(_)) && *key == CanonKey::Int(IntKey::try_from(index).unwrap())
    });
    match () {
        () if entries.is_empty() => CanonValue::Empty,
        () if sequence => CanonValue::Array(entries.into_values().collect()),
        () => CanonValue::Object(entries),
    }
}

/// A var table: each var by its PoB name.
fn vars<'v, T: 'v>(
    vars: impl IntoIterator<Item = &'v (VarId, T)>,
    value: impl Fn(&T) -> CanonValue,
) -> CanonValue {
    let entries = vars
        .into_iter()
        .map(|(var, v)| (CanonKey::Str(var.pob_name().to_owned()), value(v)));
    table_value(entries.collect())
}

/// A layer projected back to PoB's table: a ModDb's mods as a list per name or a ModList's mods
/// as its array part, then its conditions and multipliers.
fn projected_layer(layer: &Layer, class: &str) -> String {
    let mut entries = BTreeMap::new();
    if class == "ModDB" {
        let mut by_name: BTreeMap<CanonKey, Vec<CanonValue>> = BTreeMap::new();
        for modifier in &layer.mods {
            let name = CanonKey::Str(modifier.name.to_pob());
            by_name.entry(name).or_default().push(modifier.into());
        }
        let lists = by_name.into_iter().map(|(k, v)| (k, CanonValue::Array(v)));
        entries.insert(
            CanonKey::Str("mods".to_owned()),
            table_value(lists.collect()),
        );
    } else {
        for (index, modifier) in (1..).zip(&layer.mods) {
            entries.insert(
                CanonKey::Int(IntKey::try_from(index).unwrap()),
                modifier.into(),
            );
        }
    }
    let conditions = vars(&layer.conditions, |set| CanonValue::Bool(*set));
    let multipliers = vars(&layer.multipliers, |n| CanonValue::Number(*n));
    entries.insert(CanonKey::Str("conditions".to_owned()), conditions);
    entries.insert(CanonKey::Str("multipliers".to_owned()), multipliers);
    canon::encode(&table_value(entries))
}

/// The numbers at the top level of a flattened output, each decoded on its own, by typed path.
fn raw_stats(output: &Value) -> BTreeMap<String, f64> {
    let entries = output.as_object().into_iter().flatten();
    let top = entries.filter(|(path, _)| path.matches('/').count() == 1);
    let number = |value: &Value| match canon::decode(value.to_string().as_bytes()) {
        Ok(CanonValue::Number(n)) => Some(n),
        _ => None,
    };
    top.filter_map(|(path, value)| Some((path.clone(), number(value)?)))
        .collect()
}

/// Output numbers by typed path.
fn projected_stats(stats: &[(OutputName, f64)]) -> BTreeMap<String, f64> {
    stats
        .iter()
        .map(|(name, n)| (format!("/{}", name.pob_name()), *n))
        .collect()
}

/// Checks the checkpoint of `key` against the raw trace: each actor's layers, conditions and
/// multipliers, its output numbers, and the skill's ModList layers.
fn assert_matches_trace(doc: &Value, key: &InstanceKey, got: &Checkpoint) {
    let capture = capture(doc, key);
    let refs = &capture["state"]["refs"];
    for actor in &got.actors {
        let name = actor.actor.name();
        let id = refs[format!("/layers/{name}")].as_str().unwrap();
        let projected: Vec<String> = actor
            .layers
            .iter()
            .map(|l| projected_layer(l, "ModDB"))
            .collect();
        assert_eq!(projected, raw_layers(doc, id, None), "{key}: {name} layers");
        let output = if name == key.actor.as_str() {
            &capture["output"]
        } else {
            &capture["state"]["stats"][name]
        };
        assert_eq!(
            projected_stats(&actor.stats),
            raw_stats(output),
            "{key}: {name} stats"
        );
    }
    let skill = got.skill.as_ref().unwrap();
    let mod_db = refs[format!("/layers/{}", key.actor)].as_str();
    let list = refs["/skill/modList"].as_str().unwrap();
    let projected: Vec<String> = skill
        .layers
        .iter()
        .map(|l| projected_layer(l, "ModList"))
        .collect();
    assert_eq!(
        projected,
        raw_layers(doc, list, mod_db),
        "{key}: skill layers"
    );
}

#[test]
fn injected_offence_entry_state_re_projects_to_the_capture() {
    let mut checked = 0;
    for id in FIXTURES {
        let bytes = trace(id);
        let doc: Value = serde_json::from_slice(&bytes).unwrap();
        let keys = entry_keys(&bytes);
        assert!(!keys.is_empty(), "{id}: no offence.entry capture");
        for key in keys {
            let wanted = checkpoint(&bytes, &key).unwrap_or_else(|err| panic!("{key}: {err}"));
            assert!(wanted.skill.is_some(), "{key}: no skill");
            let injected = ctx_from_checkpoint(&wanted, Precision::new(2).unwrap()).unwrap();
            let got = injected.checkpoint().unwrap();
            assert_eq!(got, wanted, "{key}");
            assert_matches_trace(&doc, &key, &got);
            checked += 1;
        }
    }
    assert!(checked >= FIXTURES.len(), "{checked}");
}

/// The checkpoint of the first `offence.entry` capture of the dual-wield trace after `edit`
/// changes its state and objects.
fn edited(edit: impl FnOnce(&mut Value, &str, &str)) -> Result<Checkpoint, Error> {
    let bytes = trace(FIXTURES[0]);
    let key = entry_keys(&bytes).remove(0);
    let mut doc: Value = serde_json::from_slice(&bytes).unwrap();
    let refs = capture(&doc, &key)["state"]["refs"].clone();
    let player = refs["/layers/player"].as_str().unwrap();
    let list = refs["/skill/modList"].as_str().unwrap();
    edit(&mut doc, player, list);
    checkpoint(serde_json::to_vec(&doc).unwrap().as_slice(), &key)
}

fn invalid_field<T: std::fmt::Debug>(result: Result<T, Error>) -> &'static str {
    match result {
        Err(Error::Invalid { field, .. }) => field,
        other => panic!("expected an Invalid error, got {other:?}"),
    }
}

fn object_mut<'d>(doc: &'d mut Value, reference: &str) -> &'d mut Value {
    &mut doc["objects"][reference.strip_prefix("object:").unwrap()]
}

#[test]
fn checkpoint_refuses_a_cycle_of_layers() {
    let self_parent = edited(|doc, player, _| {
        object_mut(doc, player)["refs"] =
            serde_json::json!({ "/actor": "actor:player", "/parent": player });
    });
    assert_eq!(invalid_field(self_parent), "layer cycle");
    let list_cycle = edited(|doc, _, list| {
        object_mut(doc, list)["refs"]["/parent"] = Value::from(list);
    });
    assert_eq!(invalid_field(list_cycle), "layer cycle");
}

#[test]
fn checkpoint_refuses_state_whose_kinds_are_missing() {
    let no_conditions = edited(|doc, player, _| {
        object_mut(doc, player)["data"]
            .as_object_mut()
            .unwrap()
            .remove("conditions");
    });
    assert_eq!(invalid_field(no_conditions), "layer field");
    let no_mods = edited(|doc, player, _| {
        object_mut(doc, player)["data"]
            .as_object_mut()
            .unwrap()
            .remove("mods");
    });
    assert_eq!(invalid_field(no_mods), "layer field");
    let no_multipliers = edited(|doc, _, list| {
        object_mut(doc, list)["data"]
            .as_object_mut()
            .unwrap()
            .remove("multipliers");
    });
    assert_eq!(invalid_field(no_multipliers), "layer field");
    let no_skill = edited(|doc, _, _| {
        for capture in doc["captures"].as_array_mut().unwrap() {
            if let Some(refs) = capture["state"]["refs"].as_object_mut() {
                refs.remove("/skill/modList");
            }
        }
    });
    assert_eq!(invalid_field(no_skill), "skill modList");
    let no_stats = edited(|doc, _, _| {
        for capture in doc["captures"].as_array_mut().unwrap() {
            if let Some(state) = capture["state"].as_object_mut() {
                state.remove("stats");
            }
        }
    });
    assert_eq!(invalid_field(no_stats), "capture state");
}

#[test]
fn a_minion_entry_injects_the_minion_with_its_skill_on_its_own_mod_db() {
    let bytes = trace("pass-minion-enemy-witch-l50");
    let key = entry_keys(&bytes)
        .into_iter()
        .find(|key| key.actor.as_str() == "minion")
        .expect("a minion offence.entry");
    let state = checkpoint(&bytes, &key).unwrap();
    let actors: Vec<ActorRef> = state.actors.iter().map(|actor| actor.actor).collect();
    assert_eq!(
        actors,
        [ActorRef::Player, ActorRef::Enemy, ActorRef::Minion]
    );
    assert_eq!(state.skill.as_ref().unwrap().actor, ActorRef::Minion);
}

#[test]
fn checkpoint_refuses_a_missing_key_and_a_trace_v1() {
    let bytes = trace(FIXTURES[0]);
    let mut key = entry_keys(&bytes).remove(0);
    key.occurrence = key.occurrence.saturating_add(9);
    assert!(matches!(
        checkpoint(&bytes, &key),
        Err(Error::Invalid {
            field: "capture",
            ..
        })
    ));
    let v1 = trace("empty-warrior-l1");
    let key = parse_trace_captures(&v1).unwrap().remove(0).key;
    assert!(matches!(
        checkpoint(&v1, &key),
        Err(Error::Invalid {
            field: "trace.v2 schema",
            ..
        })
    ));
}

fn points(entry: &str, exit: &str, pass: &str) -> InjectedPoints {
    InjectedPoints {
        entry: entry.parse().unwrap(),
        exit: exit
            .split(' ')
            .map(|point| point.parse().unwrap())
            .collect(),
        pass: pass.parse().unwrap(),
        hand: None,
    }
}

/// The `(entry, exit)` pairs of the player's main pass in the dual-wield trace, as
/// `point|hand` texts.
fn dual_wield_pairs(entry: &str, exit: &str) -> Vec<(String, String)> {
    let player = "player".parse().unwrap();
    let pairs = instance_pairs(&trace(FIXTURES[0]), &points(entry, exit, "main"), &player);
    let at = |key: &InstanceKey| {
        format!(
            "{}|{}",
            key.point,
            key.hand.as_ref().map_or("-", |h| h.as_str())
        )
    };
    pairs
        .unwrap()
        .iter()
        .map(|(entry, exit)| (at(entry), at(exit)))
        .collect()
}

#[test]
fn an_entry_pairs_with_the_next_exit_capture_of_its_call_across_hands() {
    let pair = |entry: &str, exit: &str| (entry.to_owned(), exit.to_owned());
    assert_eq!(
        dual_wield_pairs("offence.pass_list", "offence.hand_buffs"),
        [pair("offence.pass_list|-", "offence.hand_buffs|MainHand")]
    );
    assert_eq!(
        dual_wield_pairs(
            "offence.average_dps",
            "offence.hand_buffs offence.combine_leech"
        ),
        [
            pair("offence.average_dps|MainHand", "offence.hand_buffs|OffHand"),
            pair("offence.average_dps|OffHand", "offence.combine_leech|-"),
        ]
    );
    assert_eq!(
        dual_wield_pairs("offence.crit", "offence.damage_effects"),
        [
            pair("offence.crit|MainHand", "offence.damage_effects|MainHand"),
            pair("offence.crit|OffHand", "offence.damage_effects|OffHand"),
        ]
    );
}

#[test]
fn a_slice_hand_pairs_only_the_entry_instances_of_its_pass() {
    let player = "player".parse().unwrap();
    let bytes = trace(FIXTURES[0]);
    let mut crit = points("offence.crit", "offence.damage_effects", "main");
    crit.hand = Some("off-hand".parse().unwrap());
    let pairs = instance_pairs(&bytes, &crit, &player).unwrap();
    let hands: Vec<_> = pairs
        .iter()
        .map(|(entry, exit)| (entry.hand.clone(), exit.hand.clone()))
        .collect();
    let off = Some("OffHand".parse().unwrap());
    assert_eq!(hands, [(off.clone(), off)]);
    crit.hand = Some(SliceHand::Skill);
    let err = instance_pairs(&bytes, &crit, &player).unwrap_err();
    assert!(
        matches!(
            err,
            Error::Invalid {
                field: "injected entry",
                ..
            }
        ),
        "{err}"
    );
    assert!(matches!(
        "both".parse::<SliceHand>(),
        Err(Error::Invalid {
            field: "slice hand",
            ..
        })
    ));
}

#[test]
fn offence_entry_and_exit_pair_on_every_skill_of_the_round_trip_fixtures() {
    let offence = points("offence.entry", "offence.exit", "main");
    for id in FIXTURES {
        let pairs = instance_pairs(&trace(id), &offence, &"player".parse().unwrap()).unwrap();
        assert!(!pairs.is_empty(), "{id}");
        for (entry, exit) in pairs {
            assert_eq!(
                (entry.point.as_str(), exit.point.as_str()),
                ("offence.entry", "offence.exit")
            );
            assert_eq!(
                (entry.skill, entry.hand, entry.occurrence),
                (exit.skill, exit.hand, exit.occurrence)
            );
        }
    }
}

#[test]
fn a_slice_whose_entry_or_exit_point_lacks_an_instance_is_rejected() {
    let bytes = trace(FIXTURES[0]);
    let player = "player".parse().unwrap();
    let cases = [
        (
            points("offence.entry", "buildDefenceEstimations.exit", "fulldps"),
            "injected exit",
        ),
        (
            points("buildDefenceEstimations.entry", "offence.exit", "fulldps"),
            "injected entry",
        ),
        (
            points("offence.entry", "offence.exit", "nopass"),
            "injected entry",
        ),
        (
            points("defence.entry", "defence.exit", "main"),
            "injected entry state",
        ),
        (
            points("offence.entry", "defence.exit", "main"),
            "injected exit",
        ),
        (
            points("offence.hand_buffs", "offence.combine_dps", "main"),
            "injected exit",
        ),
    ];
    for (points, field) in cases {
        let err = instance_pairs(&bytes, &points, &player).unwrap_err();
        assert!(
            matches!(err, Error::Invalid { field: f, .. } if f == field),
            "{points:?}: {err}"
        );
    }
    let v1 = trace("empty-warrior-l1");
    let offence = points("offence.entry", "offence.exit", "main");
    let err = instance_pairs(&v1, &offence, &player).unwrap_err();
    assert!(
        matches!(
            err,
            Error::Invalid {
                field: "trace.v2 schema",
                ..
            }
        ),
        "{err}"
    );
}

/// The checkpoint of the first `offence.entry` capture of the dual-wield trace after `edit_key`
/// changes its key and `edit` changes the capture itself.
fn edited_capture(
    edit_key: impl FnOnce(&mut InstanceKey),
    edit: impl FnOnce(&mut Value),
) -> Result<Checkpoint, Error> {
    let bytes = trace(FIXTURES[0]);
    let mut key = entry_keys(&bytes).remove(0);
    let mut doc: Value = serde_json::from_slice(&bytes).unwrap();
    let at = doc["captures"]
        .as_array()
        .unwrap()
        .iter()
        .position(|c| std::ptr::eq(c, capture(&doc, &key)))
        .unwrap();
    edit(&mut doc["captures"][at]);
    edit_key(&mut key);
    checkpoint(serde_json::to_vec(&doc).unwrap().as_slice(), &key)
}

fn refs_mut(capture: &mut Value) -> &mut serde_json::Map<String, Value> {
    capture["state"]["refs"].as_object_mut().unwrap()
}

#[test]
fn checkpoint_refuses_a_capture_without_its_actor_layers_or_another_actors_stats() {
    let no_layers = edited_capture(
        |_| {},
        |capture| {
            refs_mut(capture).remove("/layers/player");
        },
    );
    assert_eq!(invalid_field(no_layers), "actor layers");
    let no_enemy_stats = edited_capture(
        |_| {},
        |capture| {
            capture["state"]["stats"]
                .as_object_mut()
                .unwrap()
                .remove("enemy");
        },
    );
    assert_eq!(invalid_field(no_enemy_stats), "actor stats");
}

#[test]
fn checkpoint_refuses_a_skill_of_an_actor_outside_the_env() {
    let totem = edited_capture(
        |key| key.actor = "totem".parse().unwrap(),
        |capture| {
            capture["actor"] = Value::from("totem");
            let refs = refs_mut(capture);
            let player = refs.remove("/layers/player").unwrap();
            refs.insert("/layers/totem".to_owned(), player);
        },
    );
    assert_eq!(invalid_field(totem), "skill actor");
}

#[test]
fn a_capture_without_a_skill_injects_its_actors_only() {
    let state = edited_capture(
        |key| key.skill = None,
        |capture| capture["skill"] = Value::Null,
    )
    .unwrap();
    assert_eq!(state.skill, None);
    let actors: Vec<ActorRef> = state.actors.iter().map(|actor| actor.actor).collect();
    assert_eq!(actors, [ActorRef::Player, ActorRef::Enemy]);
}

#[test]
fn checkpoint_refuses_refs_that_do_not_resolve() {
    let not_a_table = edited_capture(|_| {}, |capture| capture["state"]["refs"] = Value::from(5));
    assert_eq!(invalid_field(not_a_table), "refs");
    let not_a_string = edited_capture(
        |_| {},
        |capture| {
            refs_mut(capture).insert("/layers/enemy".to_owned(), Value::from(5));
        },
    );
    assert_eq!(invalid_field(not_a_string), "reference");
    for target in ["object:0000000000000000", "gem:Metadata/Items/Gems/X"] {
        let unresolved = edited_capture(
            |_| {},
            |capture| {
                refs_mut(capture).insert("/layers/enemy".to_owned(), Value::from(target));
            },
        );
        assert_eq!(invalid_field(unresolved), "object reference", "{target}");
    }
}

#[test]
fn checkpoint_refuses_layers_of_the_wrong_class_or_parent() {
    let list_as_mod_db = edited(|doc, player, _| {
        object_mut(doc, player)["class"] = Value::from("ModList");
    });
    assert_eq!(invalid_field(list_as_mod_db), "ModDb layer");
    let lost_parent = edited(|doc, player, _| {
        object_mut(doc, player)["data"]["parent"] = Value::from(true);
    });
    assert_eq!(invalid_field(lost_parent), "ModDb parent");
    let mod_db_as_list = edited(|doc, _, list| {
        object_mut(doc, list)["class"] = Value::from("ModDB");
    });
    assert_eq!(invalid_field(mod_db_as_list), "skill layer");
    let orphan_list = edited(|doc, _, list| {
        object_mut(doc, list)["refs"]
            .as_object_mut()
            .unwrap()
            .remove("/parent");
    });
    assert_eq!(invalid_field(orphan_list), "skill layer parent");
}

#[test]
fn checkpoint_refuses_layer_data_the_model_does_not_read() {
    let not_canon = edited(|doc, player, _| {
        object_mut(doc, player)["data"]["multipliers"] = Value::Null;
    });
    assert_eq!(invalid_field(not_canon), "layer data");
    let bad_db_mod = edited(|doc, player, _| {
        object_mut(doc, player)["data"]["mods"]["Life"] = serde_json::json!([5]);
    });
    assert_eq!(invalid_field(bad_db_mod), "mod");
    let bad_list_mod = edited(|doc, _, list| {
        object_mut(doc, list)["data"]["#1"] = Value::from(5);
    });
    assert_eq!(invalid_field(bad_list_mod), "mod");
    let bad_array_mod = edited(|doc, _, list| {
        object_mut(doc, list)["data"] = serde_json::json!([5]);
    });
    assert_eq!(invalid_field(bad_array_mod), "mod");
    let int_var = edited(|doc, player, _| {
        object_mut(doc, player)["data"]["conditions"] = serde_json::json!({ "#2": true });
    });
    assert_eq!(invalid_field(int_var), "var");
    let number_condition = edited(|doc, player, _| {
        object_mut(doc, player)["data"]["conditions"]["Combat"] = Value::from(1);
    });
    assert_eq!(invalid_field(number_condition), "condition");
    let bool_multiplier = edited(|doc, _, list| {
        object_mut(doc, list)["data"]["multipliers"] = serde_json::json!({ "Rage": true });
    });
    assert_eq!(invalid_field(bool_multiplier), "multiplier");
}

#[test]
fn a_mod_db_name_with_an_empty_list_contributes_no_mods() {
    let state = edited(|doc, player, _| {
        object_mut(doc, player)["data"]["mods"] = serde_json::json!({ "Life": { "$t": "empty" } });
    })
    .unwrap();
    let player = state
        .actors
        .iter()
        .find(|actor| actor.actor == ActorRef::Player)
        .unwrap();
    assert!(player.layers[0].mods.is_empty(), "{:?}", player.layers[0]);
}

#[test]
fn an_empty_output_gives_an_actor_no_stats_and_a_non_flat_one_is_refused() {
    let state = edited_capture(
        |_| {},
        |capture| capture["state"]["stats"]["enemy"] = serde_json::json!({ "$t": "empty" }),
    )
    .unwrap();
    let enemy = state
        .actors
        .iter()
        .find(|actor| actor.actor == ActorRef::Enemy)
        .unwrap();
    assert!(enemy.stats.is_empty(), "{:?}", enemy.stats);
    let null_leaf = edited_capture(
        |_| {},
        |capture| capture["state"]["stats"]["enemy"] = serde_json::json!({ "/Life": null }),
    );
    assert_eq!(invalid_field(null_leaf), "output");
}

static DATA: LazyLock<GameData> = LazyLock::new(|| {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let dir = fs::read_dir(&data)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("pob-")
        })
        .unwrap();
    load_dir(&dir).unwrap()
});

/// The checkpoint with skill state of the first `offence.entry` capture of `id`.
fn with_skill_state(id: &str) -> Checkpoint {
    let bytes = trace(id);
    let key = entry_keys(&bytes).remove(0);
    checkpoint_with(&bytes, &key, &DATA).unwrap_or_else(|err| panic!("{key}: {err}"))
}

fn own(conditions: &[(VarId, bool)]) -> Vec<(&'static str, bool)> {
    conditions
        .iter()
        .map(|(var, held)| (var.pob_name(), *held))
        .collect()
}

#[test]
fn the_dual_wield_skill_state_decodes_both_hands_cfgs_and_weapons() {
    let got = with_skill_state(FIXTURES[0]);
    let calc = got.skill.as_ref().unwrap().calc.as_ref().unwrap();
    assert!(calc.flags.contains("bothWeaponAttack"));
    assert_eq!(calc.data.number("doubleHitsWhenDualWielding"), Some(-30.0));
    assert!(calc.cfg.conditions.is_empty());
    assert_eq!(calc.cfg.skill.name.as_deref(), Some("Boneshatter"));
    assert_eq!(calc.cfg.skill.id.as_deref(), Some("BoneshatterPlayer"));
    assert!(calc.cfg.skill.gem.is_some());
    assert_eq!(calc.cfg.skill.distance, Some(20.0));
    assert_eq!(calc.cfg.skill.types.len(), 7);
    let [main, off] = &calc.hands;
    assert_eq!(
        own(&main.as_ref().unwrap().conditions),
        [("MainHandAttack", true)]
    );
    assert_eq!(
        own(&off.as_ref().unwrap().conditions),
        [("OffHandAttack", true)]
    );
    assert_eq!(main.as_ref().unwrap().flags, calc.cfg.flags);
    let player = got
        .actors
        .iter()
        .find(|a| a.actor == ActorRef::Player)
        .unwrap();
    let [main, off] = &player.weapons;
    let (main, off) = (main.as_ref().unwrap(), off.as_ref().unwrap());
    assert_eq!(main.weapon_type.as_deref(), Some("One Hand Mace"));
    assert_eq!(main.attack_rate, Some(1.45));
    assert_eq!(main.crit_chance, Some(ModValue::Number(5.0)));
    assert_eq!(main.range, Some(13.0));
    assert_eq!(
        main.extra.get("name"),
        Some(&ModValue::Str("Wooden Club".into()))
    );
    let physical = tc_core::calc::damage::DamageType::Physical;
    assert_eq!(
        (off.damage[physical].min, off.damage[physical].max),
        (Some(34.0), Some(56.0))
    );
    let enemy = got
        .actors
        .iter()
        .find(|a| a.actor == ActorRef::Enemy)
        .unwrap();
    assert_eq!(enemy.weapons, [None, None]);
}

#[test]
fn a_spell_skill_state_has_no_hand_cfgs_but_its_actors_weapons() {
    let got = with_skill_state(FIXTURES[1]);
    let calc = got.skill.as_ref().unwrap().calc.as_ref().unwrap();
    assert!(!calc.flags.contains("attack"));
    assert_eq!(calc.hands, [None, None]);
    let weapons = |actor: ActorRef| {
        let entry = got.actors.iter().find(|a| a.actor == actor).unwrap();
        entry.weapons.clone()
    };
    let [main, off] = weapons(ActorRef::Player);
    let main = main.unwrap();
    assert_eq!(main.weapon_type.as_deref(), Some("None"));
    assert_eq!(main.attack_rate, Some(1.65));
    assert_eq!(off, Some(tc_engine::WeaponSource::default()));
    assert_eq!(weapons(ActorRef::Enemy), [None, None]);
}

#[test]
fn an_injected_skill_state_reads_back_as_its_canonical_form() {
    for id in FIXTURES {
        let wanted = with_skill_state(id);
        let injected = ctx_from_checkpoint(&wanted, Precision::new(2).unwrap()).unwrap();
        assert_eq!(injected.checkpoint().unwrap(), wanted, "{id}");
        let state = injected.state();
        let calc = state.skill_calc(injected.skill().unwrap()).unwrap();
        let attack = calc.flags.contains("weapon1Attack");
        assert_eq!(calc.hand_cfg(Hand::MainHand).is_some(), attack, "{id}");
    }
}

#[test]
fn checkpoint_with_refuses_an_unknown_cfg_field_and_a_broken_inheritance() {
    let bytes = trace(FIXTURES[0]);
    let key = entry_keys(&bytes).remove(0);
    let decode = |edit: &dyn Fn(&mut Value)| {
        let mut doc: Value = serde_json::from_slice(&bytes).unwrap();
        edit(&mut doc);
        checkpoint_with(serde_json::to_vec(&doc).unwrap().as_slice(), &key, &DATA)
    };
    let at = |doc: &Value| {
        let captures = doc["captures"].as_array().unwrap();
        captures
            .iter()
            .position(|c| c.get("state").is_some())
            .unwrap()
    };
    let unknown = decode(&|doc| {
        let index = at(doc);
        doc["captures"][index]["state"]["data"]["skill"]["cfg"]["skillPart"] = Value::from(1);
    });
    assert_eq!(invalid_field(unknown), "cfg field");
    let broken = decode(&|doc| {
        let refs = &doc["captures"][at(doc)]["state"]["refs"];
        let cond = refs["/skill/weapons/MainHand/cfg/skillCond"]
            .as_str()
            .unwrap();
        let index = object(doc, cond)["index"].as_str().unwrap().to_owned();
        object_mut(doc, &index)["data"] = serde_json::json!({ "Extra": true });
    });
    assert_eq!(invalid_field(broken), "hand skillCond index");
}

#[test]
fn checkpoint_with_decodes_the_supports_with_their_gem_colours() {
    let bytes = trace(FIXTURES[0]);
    let key = entry_keys(&bytes).remove(0);
    let shock = DATA
        .gems()
        .iter()
        .find(|gem| &*gem.granted_effect == "SupportShockPlayer")
        .unwrap();
    let decode = |gem: Option<&str>, level: Value| {
        let mut doc: Value = serde_json::from_slice(&bytes).unwrap();
        let captures = doc["captures"].as_array_mut().unwrap();
        let capture = captures
            .iter_mut()
            .find(|c| c.get("state").is_some())
            .unwrap();
        let state = &mut capture["state"];
        state["data"]["skill"]["supports"] = serde_json::json!([{ "level": level, "quality": 20 }]);
        let refs = state["refs"].as_object_mut().unwrap();
        refs.insert(
            "/skill/supports/#1/skill".into(),
            "skill:SupportShockPlayer".into(),
        );
        if let Some(gem) = gem {
            refs.insert("/skill/supports/#1/gem".into(), format!("gem:{gem}").into());
        }
        checkpoint_with(serde_json::to_vec(&doc).unwrap().as_slice(), &key, &DATA)
    };
    let got = decode(Some(&shock.id), Value::from(3)).unwrap();
    let calc = got.skill.unwrap().calc.unwrap();
    let support = calc.supports.first().unwrap();
    assert_eq!(&*support.skill, "SupportShockPlayer");
    assert_eq!(support.colour, Some(tc_data::Colour::Green));
    assert_eq!((support.level, support.quality), (3.0, Some(20.0)));
    let no_gem = decode(None, Value::from(3))
        .unwrap()
        .skill
        .unwrap()
        .calc
        .unwrap();
    assert_eq!(no_gem.supports.first().unwrap().colour, None);
    assert_eq!(
        invalid_field(decode(Some("NoSuchGem"), Value::from(3))),
        "support gem"
    );
    assert_eq!(
        invalid_field(decode(None, Value::from("3"))),
        "support number"
    );
}

fn in_hand(point: &str, hand: &str, edit: impl FnOnce(&mut Value)) -> Result<Checkpoint, Error> {
    captured(point, hand, |capture| {
        if let Some(output) = capture["output"].as_object_mut() {
            output.retain(|path, _| {
                let stat =
                    (path.strip_prefix("/MainHand/")).or_else(|| path.strip_prefix("/OffHand/"));
                stat.is_none_or(|stat| HandStat::from_pob(stat).is_some())
            });
        }
        edit(capture);
    })
}

/// The dual wield's first capture of `point` in `hand`, inside loop B, decoded after `edit`.
fn captured(point: &str, hand: &str, edit: impl FnOnce(&mut Value)) -> Result<Checkpoint, Error> {
    let bytes = trace(FIXTURES[0]);
    let mut doc: Value = serde_json::from_slice(&bytes).unwrap();
    let keys = parse_trace_captures(&bytes).unwrap().into_iter();
    let (at, key) = (keys.map(|instance| instance.key).enumerate())
        .find(|(_, key)| {
            key.point.as_str() == point && key.hand.as_ref().map(Name::as_str) == Some(hand)
        })
        .unwrap();
    edit(&mut doc["captures"][at]);
    checkpoint_with(serde_json::to_vec(&doc).unwrap().as_slice(), &key, &DATA)
}

fn off_hand_buffs(edit: impl FnOnce(&mut Value)) -> Result<Checkpoint, Error> {
    in_hand("offence.hand_buffs", "OffHand", edit)
}

#[test]
fn a_loop_b_capture_decodes_the_pass_list_hand_tables_attached_cfgs_and_env() {
    let got = off_hand_buffs(|_| {}).unwrap();
    let player = got
        .actors
        .iter()
        .find(|a| a.actor == ActorRef::Player)
        .unwrap();
    let offence = player.offence.as_ref().unwrap();
    assert_eq!(offence.passes, PassList::Attack(AttackHands::Both));
    let rates = (offence.sources.each_ref()).map(|s| s.as_ref().unwrap().attack_rate);
    assert_eq!(rates, [Some(1.45), Some(1.4)]);
    let main = player.hands[0].as_ref().unwrap();
    assert!(main.iter().any(|(stat, _)| *stat == HandStat::TotalDPS));
    let calc = got.skill.as_ref().unwrap().calc.as_ref().unwrap();
    assert_eq!((calc.attached, calc.level), ([true, true], Some(1)));
    let env = got.env.as_ref().unwrap();
    assert!(env.mode_effective);
    assert_eq!(&*env.mode, "MAIN");
    let repeat = ("repeatMode".into(), ConfigValue::Text("AVERAGE".into()));
    assert!(env.config.contains(&repeat));
}

#[test]
fn checkpoint_with_refuses_skill_stats_a_pass_or_a_hand_table_that_do_not_fit() {
    let swapped = off_hand_buffs(|capture| {
        let at = "/skill/weapons/MainHand/cfg/skillStats";
        refs_mut(capture).insert(at.to_owned(), "output:player/OffHand".into());
    });
    assert_eq!(invalid_field(swapped), "cfg reference");
    let relabelled = off_hand_buffs(|capture| {
        capture["state"]["data"]["locals"]["pass"]["label"] = "Main Hand".into();
    });
    assert_eq!(invalid_field(relabelled), "pass label");
    let reordered = off_hand_buffs(|capture| {
        let passes = &mut capture["state"]["data"]["locals"]["passList"];
        passes.as_array_mut().unwrap().reverse();
    });
    assert_eq!(invalid_field(reordered), "pass list");
    let hand_text = off_hand_buffs(|capture| {
        capture["output"]["/MainHand/TotalDPS"] = "text".into();
    });
    assert_eq!(invalid_field(hand_text), "hand stat");
}

tc_crosscheck::at_pin!(the_off_hand_buffs_capture_decodes_as_captured);
fn the_off_hand_buffs_capture_decodes_as_captured() {
    captured("offence.hand_buffs", "OffHand", |_| {}).unwrap();
}

tc_crosscheck::at_pin!(the_average_dps_capture_decodes_as_captured);
fn the_average_dps_capture_decodes_as_captured() {
    captured("offence.average_dps", "MainHand", |_| {}).unwrap();
}

#[test]
fn the_average_dps_capture_decodes_the_hit_damage_totals() {
    let got = in_hand("offence.average_dps", "MainHand", |_| {}).unwrap();
    let names: Vec<&str> = got.locals.iter().map(|(name, _)| &**name).collect();
    let totals = ["totalCritAvg", "totalHitAvg", "totalHitMax", "totalHitMin"];
    assert_eq!(names, totals);
}
