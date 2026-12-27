//! The gem list and support compatibility on native and on `wasm32` (Node): every gem's fields
//! are its records' own, and the supports a skill takes are those PoB 868135ae's gem selector
//! offers for it.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde_json::{Value, json};
use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_data::FileName;
use tc_wasm::{GEMS_VERSION, SupportGems, gems_json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, data_dir, read};

static SUPPORT_GEMS: LazyLock<SupportGems> = LazyLock::new(|| SupportGems::new(&DATA).unwrap());

const GEM: &str = "Metadata/Items/Gems/SkillGem";

fn records(file: FileName) -> BTreeMap<String, Value> {
    let path = &DATA.manifest().file(file).unwrap().path;
    String::from_utf8(read(&format!("{}/{path}", data_dir())))
        .unwrap()
        .lines()
        .map(|line| {
            let record: Value = serde_json::from_str(line).unwrap();
            (record["id"].as_str().unwrap().to_owned(), record)
        })
        .collect()
}

fn keys(set: &Value) -> Value {
    set.as_object()
        .map_or_else(Vec::new, |set| set.keys().cloned().collect())
        .into()
}

fn skill_json(record: &Value) -> Value {
    let icon = match &record["icon"] {
        Value::String(icon) if !icon.is_empty() => json!(icon),
        _ => Value::Null,
    };
    let sets = record["statSets"].as_array().map_or(&[][..], Vec::as_slice);
    let labels: Vec<&Value> = sets.iter().map(|set| &set["label"]).collect();
    json!({
        "id": record["id"],
        "name": record["name"],
        "icon": icon,
        "fromItem": record["fromItem"] == true,
        "fromTree": record["fromTree"] == true,
        "statSets": labels,
    })
}

#[test]
fn gems_json_gives_every_gem_and_its_skills_their_records_fields() {
    let gems = records(FileName::Gems);
    let skills = records(FileName::Skills);
    let exported: Value = serde_json::from_str(&gems_json(&DATA).unwrap()).unwrap();
    assert_eq!(exported["version"], GEMS_VERSION);
    let ours = exported["gems"].as_array().unwrap();
    let ids: Vec<&str> = ours.iter().map(|gem| gem["id"].as_str().unwrap()).collect();
    assert_eq!(ids, gems.keys().map(String::as_str).collect::<Vec<_>>());
    for gem in ours {
        let record = &gems[gem["id"].as_str().unwrap()];
        let granted = record["grantedEffectIds"].as_array().unwrap();
        let first = &skills[record["grantedEffectId"].as_str().unwrap()];
        let support = first["support"] == true;
        assert_eq!(support, record["gemType"] == "Support", "{}", gem["id"]);
        let want = json!({
            "id": record["id"],
            "name": record["name"],
            "gemType": record["gemType"],
            "support": support,
            "tags": keys(&record["tags"]),
            "tagString": record["tagString"],
            "reqStr": record["reqStr"],
            "reqDex": record["reqDex"],
            "reqInt": record["reqInt"],
            "naturalMaxLevel": record["naturalMaxLevel"],
            "skills": granted
                .iter()
                .map(|id| skill_json(&skills[id.as_str().unwrap()]))
                .collect::<Vec<_>>(),
        });
        assert_eq!(gem, &want);
    }
}

fn supports(skill: &str, linked: &[&str]) -> Value {
    let json = SUPPORT_GEMS
        .supports_json(&DATA, skill, linked, &mut RequestBudget::default())
        .unwrap();
    serde_json::from_str(&json).unwrap()
}

fn offers(skill: &str, linked: &[&str], gem: &str) -> bool {
    let id = format!("{GEM}{gem}");
    supports(skill, linked)
        .as_array()
        .unwrap()
        .iter()
        .any(|offered| offered == id.as_str())
}

/// Each row's answer is what PoB's `calcLib.canGrantedEffectSupportActiveSkill` gave for the
/// skill as `calcs.createActiveSkill` built it with the linked supports.
#[test]
fn supports_json_offers_what_pobs_gem_selector_offers() {
    let rows: [(&str, &[&str], &str, bool); 7] = [
        ("FireballPlayer", &[], "ChainSupport", true),
        ("FireballPlayer", &[], "AncestralCallSupport", false),
        ("FireballPlayer", &[], "ProlongedDurationSupport", false),
        (
            "FireballPlayer",
            &["SupportArcaneSurgePlayer"],
            "ProlongedDurationSupport",
            true,
        ),
        ("FireballPlayer", &[], "UnleashSupport", true),
        (
            "FireballPlayer",
            &["SupportExpandPlayer"],
            "UnleashSupport",
            false,
        ),
        ("RaiseZombiePlayer", &[], "AddedFireDamageSupport", true),
    ];
    for (skill, linked, gem, want) in rows {
        assert_eq!(offers(skill, linked, gem), want, "{skill} {linked:?} {gem}");
    }
}

#[test]
fn supports_json_gives_pobs_count_ascending() {
    let offered = supports("FireballPlayer", &[]);
    let ids: Vec<&str> = offered
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 239);
    assert!(ids.is_sorted());
}

#[test]
fn supports_json_unsupportable_skill_is_offered_none() {
    assert_eq!(supports("TriggeredAbyssalApparitionPlayer", &[]), json!([]));
}

#[test]
fn supports_json_passes_over_linked_ids_that_are_no_support_skill() {
    let alone = supports("FireballPlayer", &[]);
    assert_eq!(
        supports("FireballPlayer", &["IceStrikePlayer", "NoSuchSkill"]),
        alone
    );
}

#[test]
fn supports_json_unknown_skill_is_null() {
    assert_eq!(
        supports("NoSuchSkill", &["SupportExpandPlayer"]),
        Value::Null
    );
}

fn exhausted(counter: Counter, limit: u64, linked: &[&str]) -> Option<String> {
    let mut budget = RequestBudget::new(BudgetLimits::default().with(counter, limit));
    let result = SUPPORT_GEMS.supports_json(&DATA, "FireballPlayer", linked, &mut budget);
    assert_eq!(budget.stage(), "request");
    result.err().map(|error| error.to_json())
}

#[test]
fn supports_json_charges_reads_and_passes_before_they_run() {
    let linked = ["SupportExpandPlayer", "SupportArcaneSurgePlayer"];
    assert_eq!(exhausted(Counter::Iterations, 8, &linked), None);
    let payload = |counter| {
        format!(
            r#"{{"source":"calc","error":{{"kind":"BudgetExceeded","stage":"supports","counter":"{counter}"}}}}"#
        )
    };
    assert_eq!(
        exhausted(Counter::Iterations, 7, &linked),
        Some(payload("Iterations"))
    );
    assert_eq!(exhausted(Counter::Memory, 1, &[]), Some(payload("Memory")));
}
