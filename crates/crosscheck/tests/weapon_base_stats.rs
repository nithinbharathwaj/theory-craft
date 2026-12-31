//! The weapon base stats the attribute stage writes, against the player output of every L4
//! fixture's golden.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{CanonKey, CanonValue};
use tc_crosscheck::data::{load_dir, mod_source};
use tc_data::GameData;
use tc_engine::{OutFamily, OutStat, calculate};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

static DATA: LazyLock<GameData> = LazyLock::new(|| {
    let data = repo().join("data");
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

fn stats() -> impl Iterator<Item = OutStat> {
    OutStat::ALL
        .into_iter()
        .filter(|stat| stat.family() == OutFamily::WeaponBaseStats)
}

fn ours(fixture: &Path) -> Vec<(&'static str, Option<f64>)> {
    let xml = fs::read(fixture.join("build.xml")).unwrap();
    let budget = &mut RequestBudget::default();
    let build = Build::from_xml(&xml, &Limits::default(), budget).unwrap();
    let result = calculate(&build, &DATA, mod_source(&DATA), budget).unwrap();
    let CanonValue::Object(output) = result.output() else {
        panic!("{:?}", result.output());
    };
    stats()
        .map(|stat| {
            let value = match output.get(&CanonKey::Str(stat.pob_name().into())) {
                Some(CanonValue::Number(value)) => Some(*value),
                None => None,
                Some(other) => panic!("{stat:?}: {other:?}"),
            };
            (stat.pob_name(), value)
        })
        .collect()
}

fn pobs(fixture: &Path) -> Vec<(&'static str, Option<f64>)> {
    let bytes = fs::read(fixture.join("golden.json")).unwrap();
    let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let output = &doc["actors"]["player"]["output"];
    stats()
        .map(|stat| {
            let path = format!("/{}", stat.pob_name());
            (
                stat.pob_name(),
                output.get(&path).map(|v| v.as_f64().unwrap()),
            )
        })
        .collect()
}

fn main_hand_counts_as_dual_wielding(fixture: &Path) -> bool {
    let xml = fs::read_to_string(fixture.join("build.xml")).unwrap();
    let Some(slot) = xml
        .lines()
        .find(|line| line.contains(r#"name="Weapon 1"/>"#))
    else {
        return false;
    };
    let id = slot.split(r#"itemId=""#).nth(1).unwrap();
    let id = id.split('"').next().unwrap();
    xml.split_once(&format!(r#"<Item id="{id}">"#))
        .and_then(|(_, rest)| rest.split_once("</Item>"))
        .is_some_and(|(text, _)| text.contains("Counts as Dual Wielding"))
}

#[test]
fn weapon_base_stats_match_pobs_on_every_fixture() {
    let mut ids: Vec<String> = fs::read_dir(repo().join("tests/crosscheck/golden/L4"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    ids.sort();
    let mut failures = Vec::new();
    let mut written = Vec::new();
    let mut dual_sourced = Vec::new();
    for id in &ids {
        let fixture = repo().join("tests/crosscheck/golden/L4").join(id);
        let (got, want) = (ours(&fixture), pobs(&fixture));
        if got != want {
            failures.push(format!("{id}: ours {got:?}, PoB {want:?}"));
        }
        let off_hand_written = want
            .iter()
            .any(|&(name, value)| name == "PhysicalMinOnWeapon 2" && value.is_some());
        if off_hand_written && main_hand_counts_as_dual_wielding(&fixture) {
            dual_sourced.push(id);
        }
        written.extend(
            want.into_iter()
                .filter_map(|(name, value)| Some((name, value?))),
        );
    }
    assert!(failures.is_empty(), "{failures:#?}");
    for name in [
        "PhysicalMinOnWeapon 1",
        "AccuracyOnWeapon 1",
        "PhysicalMaxOnWeapon 2",
        "AccuracyOnWeapon 2",
    ] {
        assert!(
            written.iter().any(|&(written, _)| written == name),
            "no fixture writes {name}"
        );
    }
    assert!(
        written.iter().any(|&(_, value)| value > 0.0),
        "every written value is 0"
    );
    for name in ["AccuracyOnWeapon 1", "AccuracyOnWeapon 2"] {
        assert!(
            written
                .iter()
                .any(|&(written, value)| written == name && value > 0.0),
            "no fixture writes a non-zero {name}"
        );
    }
    assert!(
        !dual_sourced.is_empty(),
        "no fixture writes hand 2 from a main hand that counts as dual wielding"
    );
}
