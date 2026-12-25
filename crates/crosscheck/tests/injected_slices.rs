//! PLAN M3-24: every entry instance of every committed injected slice decodes with its skill
//! state and injects; and the per-pass state a stage inside loop B reads decodes from the
//! dual-wield golden.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde_json::Value;
use tc_crosscheck::Error;
use tc_crosscheck::attribution::{InstanceKey, Name, parse_trace_captures};
use tc_crosscheck::data::load_dir;
use tc_crosscheck::injected::{InjectedPoints, checkpoint_with, instance_pairs};
use tc_data::GameData;
use tc_engine::offence::{AttackHands, PassList};
use tc_engine::testkit::{Checkpoint, ConfigValue, ctx_from_checkpoint};
use tc_engine::{ActorRef, HandStat};
use tc_moddb::Precision;

const DUAL: &str = "pass-dual-wield-maces-warrior-l50";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn trace(id: &str) -> Vec<u8> {
    let path = root().join(format!("tests/crosscheck/golden/L4/{id}/trace.json"));
    fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

static DATA: LazyLock<GameData> = LazyLock::new(|| {
    let data = root().join("data");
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

fn name(text: &str) -> Name {
    text.parse().unwrap()
}

/// Each committed injected slice: its name, fixtures, actors and points.
fn injected_slices() -> Vec<(String, Vec<String>, Vec<String>, InjectedPoints)> {
    let dir = root().join("tests/crosscheck/fixtures-inventory/slices");
    let mut slices = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        let slice: toml::Table = toml::from_str(&text).unwrap();
        let Some(injected) = slice.get("injected") else {
            continue;
        };
        let strings = |value: &toml::Value| -> Vec<String> {
            let items = value.as_array().unwrap().iter();
            items
                .map(|item| item.as_str().unwrap().to_owned())
                .collect()
        };
        let points = InjectedPoints {
            entry: name(injected["entry"].as_str().unwrap()),
            exit: strings(&injected["exit"]).iter().map(|e| name(e)).collect(),
            pass: name(injected["pass"].as_str().unwrap()),
            hand: injected
                .get("hand")
                .map(|hand| hand.as_str().unwrap().parse().unwrap()),
        };
        slices.push((
            slice["name"].as_str().unwrap().to_owned(),
            strings(&slice["fixtures"]),
            strings(&slice["actors"]),
            points,
        ));
    }
    slices.sort_by(|a, b| a.0.cmp(&b.0));
    slices
}

#[test]
fn every_injected_slice_entry_instance_injects_and_reads_back() {
    let mut traces = BTreeMap::new();
    let mut checked = 0;
    for (slice, fixtures, actors, points) in injected_slices() {
        for fixture in &fixtures {
            let bytes = traces
                .entry(fixture.clone())
                .or_insert_with(|| trace(fixture));
            for actor in &actors {
                let pairs = instance_pairs(bytes, &points, &name(actor))
                    .unwrap_or_else(|err| panic!("{slice} {fixture} {actor}: {err}"));
                for (entry, _) in pairs {
                    let at = format!("{slice} {fixture} {entry}");
                    let wanted = checkpoint_with(bytes, &entry, &DATA)
                        .unwrap_or_else(|err| panic!("{at}: {err}"));
                    let injected = ctx_from_checkpoint(&wanted, Precision::new(2).unwrap())
                        .unwrap_or_else(|err| panic!("{at}: {err}"));
                    assert_eq!(injected.checkpoint().unwrap(), wanted, "{at}");
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 0);
}

/// The key of the first capture of `point` in `hand` on the fixture `id`.
fn key_of(id: &str, point: &str, hand: &str) -> InstanceKey {
    let captures = parse_trace_captures(&trace(id)).unwrap();
    let mut keys = captures.into_iter().map(|instance| instance.key);
    keys.find(|key| {
        key.point.as_str() == point && key.hand.as_ref().map(Name::as_str) == Some(hand)
    })
    .unwrap()
}

fn dual_key(point: &str, hand: &str) -> InstanceKey {
    key_of(DUAL, point, hand)
}

fn dual(point: &str, hand: &str) -> Checkpoint {
    checkpoint_with(&trace(DUAL), &dual_key(point, hand), &DATA).unwrap()
}

#[test]
fn a_loop_b_entry_decodes_the_pass_list_hand_tables_attached_cfgs_and_env() {
    let got = dual("offence.hand_buffs", "OffHand");
    let player = got
        .actors
        .iter()
        .find(|a| a.actor == ActorRef::Player)
        .unwrap();
    let offence = player.offence.as_ref().unwrap();
    assert_eq!(offence.passes, PassList::Attack(AttackHands::Both));
    let rates = offence
        .sources
        .each_ref()
        .map(|s| s.as_ref().unwrap().attack_rate);
    assert_eq!(rates, [Some(1.45), Some(1.4)]);
    let main = player.hands[0].as_ref().unwrap();
    assert!(main.iter().any(|(stat, _)| *stat == HandStat::TotalDPS));
    let calc = got.skill.as_ref().unwrap().calc.as_ref().unwrap();
    assert_eq!(calc.attached, [true, true]);
    assert_eq!(calc.level, Some(1));
    let env = got.env.as_ref().unwrap();
    assert!(env.mode_effective);
    assert_eq!(&*env.mode, "MAIN");
    assert!(
        env.config
            .contains(&("repeatMode".into(), ConfigValue::Text("AVERAGE".into())))
    );
}

#[test]
fn the_average_dps_entry_decodes_the_hit_damage_totals() {
    let got = dual("offence.average_dps", "MainHand");
    let names: Vec<&str> = got.locals.iter().map(|(name, _)| &**name).collect();
    assert_eq!(
        names,
        ["totalCritAvg", "totalHitAvg", "totalHitMax", "totalHitMin"]
    );
}

#[test]
fn a_one_hand_attack_holds_an_empty_off_hand_table_and_a_main_hand_pass_list() {
    let id = "port-attacks-crit-damage-ranger-l50";
    let key = key_of(id, "offence.hand_buffs", "MainHand");
    let got = checkpoint_with(&trace(id), &key, &DATA).unwrap();
    let player = got
        .actors
        .iter()
        .find(|a| a.actor == ActorRef::Player)
        .unwrap();
    assert_eq!(player.hands[1].as_deref(), Some(&[][..]));
    let offence = player.offence.as_ref().unwrap();
    assert_eq!(offence.passes, PassList::Attack(AttackHands::MainHand));
    assert!(offence.sources[1].is_none());
    let calc = got.skill.as_ref().unwrap().calc.as_ref().unwrap();
    assert_eq!(calc.attached, [true, false]);
}

/// The dual wield's off-hand `offence.hand_buffs` capture, edited by `edit`, decoded.
fn edited(edit: impl FnOnce(&mut Value)) -> Result<Checkpoint, Error> {
    let key = dual_key("offence.hand_buffs", "OffHand");
    let mut doc: Value = serde_json::from_slice(&trace(DUAL)).unwrap();
    let wanted = key.to_string();
    let capture = doc["captures"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| {
            let part = |n: &str| match &c[n] {
                Value::String(text) => text.clone(),
                Value::Null => "-".to_owned(),
                other => other.to_string(),
            };
            ["point", "actor", "skill", "hand", "pass", "occurrence"]
                .map(part)
                .join("|")
                == wanted
        })
        .unwrap();
    edit(capture);
    checkpoint_with(&serde_json::to_vec(&doc).unwrap(), &key, &DATA)
}

fn invalid_field(result: Result<Checkpoint, Error>) -> &'static str {
    match result {
        Err(Error::Invalid { field, .. }) => field,
        other => panic!("not invalid: {other:?}"),
    }
}

#[test]
fn checkpoint_with_refuses_another_hands_state_and_party_members_with_mods() {
    let swapped = edited(|capture| {
        let refs = capture["state"]["refs"].as_object_mut().unwrap();
        let at = "/skill/weapons/MainHand/cfg/skillStats";
        refs.insert(at.to_owned(), "output:player/OffHand".into());
    });
    assert_eq!(invalid_field(swapped), "cfg reference");
    let relabelled = edited(|capture| {
        capture["state"]["data"]["locals"]["pass"]["label"] = "Main Hand".into();
    });
    assert_eq!(invalid_field(relabelled), "pass label");
    let reordered = edited(|capture| {
        let passes = &mut capture["state"]["data"]["locals"]["passList"];
        passes.as_array_mut().unwrap().reverse();
    });
    assert_eq!(invalid_field(reordered), "pass list");
    let hand_text = edited(|capture| {
        capture["output"]["/MainHand/TotalDPS"] = "text".into();
    });
    assert_eq!(invalid_field(hand_text), "hand stat");
    let party = edited(|capture| capture["state"]["data"]["env"]["partyMods"] = 2.into());
    assert_eq!(invalid_field(party), "party members");
    let uncounted = edited(|capture| {
        let env = capture["state"]["data"]["env"].as_object_mut().unwrap();
        env.remove("partyMods");
    });
    assert_eq!(invalid_field(uncounted), "party members");
}
