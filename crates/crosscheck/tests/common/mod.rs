//! Synthetic checkpoint maps, capture instances and fixtures shared by the attribution and
//! report tests.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]
#![allow(dead_code, reason = "each test crate uses a different part")]

use std::collections::BTreeMap;

use tc_core::canon::TypedPath;
use tc_crosscheck::attribution::{
    self, Attribution, CheckpointMap, FixtureRun, Instance, Owners, Trace, Unscored,
};
use tc_crosscheck::baseline::{self, PrKind, Ratchet, Runs};
use tc_crosscheck::inventory::{InventoryDiff, ItemChange, ItemRef, Selection};
use tc_crosscheck::records::{Actor, Mode, RecordKey, Records, Status};
use tc_crosscheck::report::Attributions;
use tc_crosscheck::tolerance::{ConfigErrorKind, Level, Tolerance};

/// A reliable setup boundary, a reliable attribute boundary PoB passes twice, and a coupled
/// defence boundary.
pub const MAP: &str = r#"
schema = "checkpoint-map.v1"

[[map]]
pob = { point = "initEnv.exit", actor = "player", pass = "main" }
ours = { checkpoint = "SetupModDb", actor = "player", pass = "main" }
stages = ["setup.character", "setup.tree"]
boundary = "reliable"

[[map]]
pob = { point = "attributes.exit", actor = "player", pass = "main" }
ours = { checkpoint = "AfterAttributes", actor = "player", pass = "main" }
stages = ["perform.attributes"]
boundary = "reliable"

[[map]]
pob = { point = "defence.exit", actor = "player", pass = "main" }
ours = { checkpoint = "AfterDefence", actor = "player", pass = "main" }
stages = ["defence.pools", "defence.resists"]
boundary = "coupled"
"#;

/// The points of one fixture run, in execution order, on PoB's side and on ours.
pub const SCHEDULE: [(&str, &str, u32); 4] = [
    ("initEnv.exit", "SetupModDb", 1),
    ("attributes.exit", "AfterAttributes", 1),
    ("attributes.exit", "AfterAttributes", 2),
    ("defence.exit", "AfterDefence", 1),
];

/// The applicable keys of the synthetic slice.
pub const KEYS: [&str; 3] = ["/Life", "/Str", "/FireResist"];

pub fn map() -> CheckpointMap {
    CheckpointMap::from_toml(MAP).unwrap()
}

pub fn tolerance() -> Tolerance {
    Tolerance::from_toml("schema = \"tolerance.v1\"\n[default]\nulps = 4\n").unwrap()
}

pub fn paths(texts: &[&str]) -> Vec<TypedPath> {
    texts
        .iter()
        .map(|text| TypedPath::parse(text).unwrap())
        .collect()
}

/// The player's instances in the `trace.v1` capture form, one per `(point, occurrence, output)`,
/// each output a flattened JSON object, `{}` standing for an empty one.
pub fn instances(entries: &[(&str, u32, &str)]) -> Vec<Instance> {
    let entries: Vec<(&str, &str, u32, &str)> = (entries.iter())
        .map(|(point, occurrence, output)| ("player", *point, *occurrence, *output))
        .collect();
    instances_of(&entries)
}

/// Instances in the `trace.v1` capture form, one per `(actor, point, occurrence, output)`.
pub fn instances_of(entries: &[(&str, &str, u32, &str)]) -> Vec<Instance> {
    let items: Vec<String> = entries
        .iter()
        .map(|(actor, point, occurrence, output)| {
            let output = if *output == "{}" { r#"{"$t":"empty"}"# } else { output };
            format!(
                r#"{{"point":"{point}","actor":"{actor}","skill":null,"hand":null,"pass":"main","occurrence":{occurrence},"call_seq":1,"output":{output}}}"#
            )
        })
        .collect();
    attribution::parse_instances(format!("[{}]", items.join(",")).as_bytes()).unwrap()
}

/// PoB's run and ours over [`SCHEDULE`]: PoB's output at each point is `pob`, ours is `pob`
/// except where `ours` overrides it for that step.
pub fn runs(pob: [&str; 4], ours: &BTreeMap<usize, &str>) -> (Vec<Instance>, Vec<Instance>) {
    let theirs: Vec<(&str, u32, &str)> = SCHEDULE
        .iter()
        .zip(pob)
        .map(|((point, _, occurrence), output)| (*point, *occurrence, output))
        .collect();
    let mine: Vec<(&str, u32, &str)> = SCHEDULE
        .iter()
        .zip(pob)
        .enumerate()
        .map(|(step, ((_, checkpoint, occurrence), output))| {
            (
                *checkpoint,
                *occurrence,
                ours.get(&step).copied().unwrap_or(output),
            )
        })
        .collect();
    (instances(&theirs), instances(&mine))
}

/// PoB's outputs along [`SCHEDULE`]: the setup has no output yet, each attribute pass adds
/// `/Str`, and defence adds `/Life` and `/FireResist`.
pub const POB: [&str; 4] = [
    "{}",
    r#"{"/Str":20}"#,
    r#"{"/Str":22}"#,
    r#"{"/FireResist":-50,"/Life":120,"/Str":22}"#,
];

/// The player's paths `texts`.
pub fn player(texts: &[&str]) -> Vec<(Actor, TypedPath)> {
    paths(texts)
        .into_iter()
        .map(|path| (Actor::Player, path))
        .collect()
}

pub fn owners() -> Owners {
    Owners {
        writes: BTreeMap::from([
            (
                "defence.pools".parse().unwrap(),
                player(&["/Life", "/Mana"]),
            ),
            (
                "minion.pools".parse().unwrap(),
                vec![(Actor::Minion, paths(&["/Life"])[0].clone())],
            ),
            ("offence.hit".parse().unwrap(), player(&["/MainHand"])),
            ("offence.dps".parse().unwrap(), player(&["/MainHand/Speed"])),
        ]),
        pob_writers: BTreeMap::from([(
            player(&["/MainHand/Speed"])[0].clone(),
            vec![
                "Modules/CalcOffence.lua:2210".to_owned(),
                "Modules/CalcOffence.lua:2312 `|<b>".to_owned(),
            ],
        )]),
    }
}

/// Attributes a run of the synthetic slice whose failing record paths are the player's
/// `failing`.
pub fn attribute(pob: &[Instance], ours: &[Instance], failing: &[&str]) -> Attribution {
    let run = Run {
        map: map(),
        trace: Trace::Valid,
        actors: &[Actor::Player, Actor::Minion],
        failing: player(failing),
    };
    run.attribute(pob, ours)
}

/// The fixture-level inputs of one attribution.
pub struct Run<'a> {
    pub map: CheckpointMap,
    pub trace: Trace,
    pub actors: &'a [Actor],
    pub failing: Vec<(Actor, TypedPath)>,
}

impl Run<'_> {
    pub fn attribute(&self, pob: &[Instance], ours: &[Instance]) -> Attribution {
        let keys = paths(&KEYS);
        let run = FixtureRun {
            level: Level::L4,
            actors: self.actors,
            keys: &keys,
            exact_keys: &[],
            failing: &self.failing,
            trace: self.trace,
            pob,
            ours,
        };
        attribution::attribute(&self.map, &tolerance(), &owners(), &run).unwrap()
    }
}

/// A record key from its five written fields.
pub fn key(item: &str, assertion: &str) -> RecordKey {
    RecordKey {
        mode: Mode::Oracle,
        level: tc_crosscheck::records::Level::L4,
        item: item.parse().unwrap(),
        actor: Actor::Player,
        assertion: assertion.parse().unwrap(),
    }
}

pub fn records(pairs: &[(&str, &str, Status)]) -> Records {
    let mut records = Records::default();
    for (item, assertion, status) in pairs {
        records.insert(key(item, assertion), *status).unwrap();
    }
    records
}

pub fn item(id: &str) -> ItemRef {
    ItemRef {
        level: tc_crosscheck::records::Level::L4,
        id: id.parse().unwrap(),
    }
}

/// The fixture whose id is hostile to markdown.
pub const HOSTILE: &str = "evil`|<b>@user";

/// The `proposed` run of [`scenario`]: what the pull request's engine scores now.
pub fn proposed() -> Records {
    use Status::{Fail, Missing, Pass};
    records(&[
        ("fx-a", "/FireResist", Pass),
        ("fx-a", "/Life", Fail),
        ("fx-a", "/MainHand/Speed", Fail),
        ("fx-a", "/Str", Fail),
        ("fx-b", "/Life", Pass),
        ("fx-b", "/Mana", Pass),
        ("fx-b", "dispatch", Fail),
        (HOSTILE, "/Life", Missing),
    ])
}

/// A pull request that regresses `/Life` and `/Str` of `fx-a`, improves `/FireResist`, adds a
/// passing `/Mana` record to `fx-b` and adds the fixture [`HOSTILE`], with a stale baseline and
/// no approvals. `fx-a`'s second attribute pass diverges first; `fx-b` diverges the same way
/// under an invalid trace, with one path the tolerance cannot score.
pub fn scenario() -> (Ratchet, Attributions) {
    use Status::{Fail, Pass};
    let base = records(&[
        ("fx-a", "/FireResist", Fail),
        ("fx-a", "/Life", Pass),
        ("fx-a", "/MainHand/Speed", Fail),
        ("fx-a", "/Str", Pass),
        ("fx-b", "/Life", Pass),
        ("fx-b", "dispatch", Fail),
    ]);
    let proposed = proposed();
    let mut regression = Records::default();
    for (key, status) in proposed
        .iter()
        .filter(|(key, _)| key.item.as_str() != HOSTILE)
    {
        regression.insert(key.clone(), status).unwrap();
    }
    let selection = Selection::Twice {
        regression: vec![item("fx-a"), item("fx-b")],
        proposed: vec![item("fx-a"), item("fx-b"), item(HOSTILE)],
    };
    let diff = InventoryDiff {
        items: BTreeMap::from([(item(HOSTILE), ItemChange::Added)]),
        ..InventoryDiff::default()
    };
    let committed: BTreeMap<String, Vec<u8>> = baseline::files(&base)
        .into_iter()
        .map(|(path, text)| (path, text.into_bytes()))
        .collect();
    let named = Runs::Twice {
        regression,
        proposed,
    };
    let ratchet = Ratchet::evaluate(
        &base,
        &selection,
        &named,
        diff,
        &committed,
        PrKind::Ordinary,
    )
    .unwrap();
    let ours = BTreeMap::from([
        (2, r#"{"/Str":20}"#),
        (3, r#"{"/FireResist":-50,"/Life":119,"/Str":20}"#),
    ]);
    let (pob, mine) = runs(POB, &ours);
    let fx_a = attribute(&pob, &mine, &["/Life", "/MainHand/Speed", "/Str"]);
    let untrusted = Run {
        map: map(),
        trace: Trace::Invalid,
        actors: &[Actor::Player],
        failing: Vec::new(),
    };
    let mut fx_b = untrusted.attribute(&pob, &mine);
    fx_b.unscored.push(Unscored {
        ours: mine[0].key.clone(),
        path: paths(&["/Str"]).remove(0),
        kind: ConfigErrorKind::AmbiguousOverride,
    });
    let attributions = BTreeMap::from([
        ((Mode::Oracle, item("fx-a")), fx_a),
        ((Mode::Oracle, item("fx-b")), fx_b),
    ]);
    (ratchet, attributions)
}
