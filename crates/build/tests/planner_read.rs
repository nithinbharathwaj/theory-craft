//! Reading BuildPlanner files: dkjson's grammar, PoB2's lenient types and the final-stage filter.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use tc_build::planner::{self, File, Passive, Skill, Value, WeaponSetChoice};
use tc_build::{BuildError, Limits, PlannerFault, WeaponSet};
use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, BudgetLimits, Counter, REQUEST_STAGE};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn read(bytes: &[u8]) -> Result<File, BuildError> {
    read_with(bytes, &Limits::default())
}

fn read_with(bytes: &[u8], limits: &Limits) -> Result<File, BuildError> {
    planner::read(bytes, limits, &mut RequestBudget::default())
}

fn fault(bytes: &[u8], limits: &Limits) -> PlannerFault {
    match read_with(bytes, limits) {
        Err(BuildError::InvalidPlanner(fault)) => fault,
        other => panic!("expected a planner fault, got {other:?}"),
    }
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn texts(ids: &[&str]) -> Vec<Value> {
    ids.iter().map(|id| text(id)).collect()
}

fn passive(id: Value, weapon_set: WeaponSetChoice, note: Option<&str>) -> Passive {
    Passive {
        id,
        weapon_set,
        note: note.map(|note| note.as_bytes().to_vec()),
    }
}

fn skill(id: Value, supports: Vec<Value>) -> Skill {
    Skill { id, supports }
}

fn passive_ids(file: &File) -> Vec<Value> {
    file.passives.iter().map(|p| p.id.clone()).collect()
}

fn passives_of(entries: &str) -> Vec<Value> {
    passive_ids(&read(format!(r#"{{"passives": [{entries}]}}"#).as_bytes()).unwrap())
}

#[test]
fn read_full_file_keeps_imported_fields_in_file_order() {
    let file = read(include_bytes!("data/planner/full.build")).unwrap();
    let want = File {
        name: Some(b"Test Plan".to_vec()),
        ascendancy: text("Testclass2"),
        passives: vec![
            passive(text("node_alpha"), WeaponSetChoice::None, None),
            passive(
                text("node_beta"),
                WeaponSetChoice::Set(WeaponSet::First),
                Some("<rgb(134, 189, 163)>{Dexterity}"),
            ),
            passive(text("node_gamma"), WeaponSetChoice::None, None),
            passive(
                text("node_delta"),
                WeaponSetChoice::Set(WeaponSet::Third),
                None,
            ),
        ],
        skills: vec![
            skill(
                text("Metadata/Items/Gems/SkillGemTestActive"),
                texts(&[
                    "Metadata/Items/Gems/SupportGemTestOne",
                    "Metadata/Items/Gems/SupportGemTestTwo",
                ]),
            ),
            skill(text("Metadata/Items/Gems/SkillGemTestBare"), vec![]),
        ],
    };
    assert_eq!(file, want);
}

#[test]
fn read_staged_file_keeps_only_final_stage_per_list() {
    let file = read(include_bytes!("data/planner/staged.build")).unwrap();
    assert_eq!(
        passive_ids(&file),
        texts(&["always", "late", "late_text", "lower_bound_only"])
    );
    assert_eq!(
        file.skills,
        vec![skill(
            text("Metadata/Items/Gems/SkillGemTestLate"),
            texts(&["Metadata/Items/Gems/SupportGemTestLate"]),
        )]
    );
}

#[test]
fn read_lenient_file_keeps_tables_and_stops_lists_at_null() {
    let file = read(include_bytes!("data/planner/lenient.build")).unwrap();
    let want = File {
        name: None,
        ascendancy: Value::Number(3.0),
        passives: vec![
            passive(text("bare"), WeaponSetChoice::None, None),
            passive(
                text("object"),
                WeaponSetChoice::Set(WeaponSet::Second),
                Some("note"),
            ),
            passive(Value::Nil, WeaponSetChoice::None, None),
            passive(Value::Nil, WeaponSetChoice::Set(WeaponSet::First), None),
            passive(Value::Number(5.0), WeaponSetChoice::None, None),
            passive(text("last"), WeaponSetChoice::None, None),
        ],
        skills: vec![
            skill(text("active"), vec![text("one"), text("two"), Value::Nil]),
            skill(text("object_supports"), vec![]),
            skill(text("string_supports"), vec![]),
        ],
    };
    assert_eq!(file, want);
}

#[test]
fn read_grammar_file_accepts_dkjson_leniencies() {
    let file = read(include_bytes!("data/planner/grammar.build")).unwrap();
    assert_eq!(file.name, Some(b"Grammar".to_vec()));
    assert_eq!(passive_ids(&file), texts(&["a", "b", "c", "d"]));
}

#[test]
fn read_minimal_tables_give_empty_files() {
    for (json, name) in [
        ("{}", None),
        ("[]", None),
        (r#"["name", "x"]"#, None),
        (r#"{"name": "Only"}"#, Some(&b"Only"[..])),
        (r#"{"name": "first", "name": "last"}"#, Some(b"last")),
        (r#"{"name": "first", "name": null}"#, None),
        (r#"{"passives": null, "skills": 3}"#, None),
        (r#"{"passives": {"1": "a"}, "skills": "a"}"#, None),
    ] {
        let file = read(json.as_bytes()).unwrap();
        assert_eq!(file.name.as_deref(), name, "{json}");
        assert_eq!(file.ascendancy, Value::Nil, "{json}");
        assert!(file.passives.is_empty() && file.skills.is_empty(), "{json}");
    }
}

#[test]
fn read_values_seen_by_lua() {
    for (json, want) in [
        ("null", Value::Nil),
        ("false", Value::Boolean(false)),
        ("-2.5", Value::Number(-2.5)),
        (".5e1", Value::Number(5.0)),
        ("1e999", Value::Number(f64::INFINITY)),
        (r#""Monk3""#, text("Monk3")),
        ("[1]", Value::Table),
        (r#"{"a": 1}"#, Value::Table),
    ] {
        let file = read(format!(r#"{{"ascendancy": {json}}}"#).as_bytes()).unwrap();
        assert_eq!(file.ascendancy, want, "{json}");
    }
}

#[test]
fn read_entries_without_string_id_are_kept() {
    let ids = passives_of(r#"["x"], {}, {"id": 5}, {"id": {}}, {"id": null}"#);
    assert_eq!(
        ids,
        vec![
            Value::Nil,
            Value::Nil,
            Value::Number(5.0),
            Value::Table,
            Value::Nil
        ]
    );
}

#[test]
fn read_weapon_set_uses_lua_tonumber() {
    let first = WeaponSetChoice::Set(WeaponSet::First);
    let second = WeaponSetChoice::Set(WeaponSet::Second);
    let third = WeaponSetChoice::Set(WeaponSet::Third);
    for (json, want) in [
        ("0", WeaponSetChoice::None),
        ("-0", WeaponSetChoice::None),
        ("null", WeaponSetChoice::None),
        ("true", WeaponSetChoice::None),
        (r#""x""#, WeaponSetChoice::None),
        ("[1]", WeaponSetChoice::None),
        ("1", first),
        ("1.0", first),
        (r#""1""#, first),
        (r#"" 0x2 ""#, second),
        ("3", third),
        ("4", WeaponSetChoice::Unsupported),
        ("-1", WeaponSetChoice::Unsupported),
        ("1.5", WeaponSetChoice::Unsupported),
        (r#""nan""#, WeaponSetChoice::Unsupported),
    ] {
        let doc = format!(r#"{{"passives": [{{"id": "n", "weapon_set": {json}}}]}}"#);
        let file = read(doc.as_bytes()).unwrap();
        assert_eq!(file.passives[0].weapon_set, want, "{json}");
    }
}

#[test]
fn read_level_interval_filter_edges() {
    for (name, entries, want) in [
        (
            "highest upper bound wins and lower bounds are ignored",
            r#"{"id": "a", "level_interval": [1, 100]}, {"id": "b", "level_interval": [99, 40]}"#,
            &["a"][..],
        ),
        (
            "numeric strings are read with tonumber",
            r#"{"id": "a", "level_interval": ["1", "40"]}, {"id": "b", "level_interval": [1, 20]}"#,
            &["a"],
        ),
        (
            "entries sharing the top level are all kept",
            r#"{"id": "a", "level_interval": [1, 50]}, {"id": "b", "level_interval": [2, 50.0]}"#,
            &["a", "b"],
        ),
        (
            "missing, single, scalar, empty, null and boolean bounds are infinite",
            r#"{"id": "a", "level_interval": [1, 90]}, {"id": "b"}, {"id": "c", "level_interval": [5]},
               {"id": "d", "level_interval": 40}, {"id": "e", "level_interval": []},
               {"id": "f", "level_interval": [1, null]}, {"id": "g", "level_interval": [1, true]}"#,
            &["a", "b", "c", "d", "e", "f", "g"],
        ),
        (
            "a null first bound still leaves the second",
            r#"{"id": "a", "level_interval": [null, 40]}, {"id": "b", "level_interval": [1, 30]}"#,
            &["a"],
        ),
        (
            "a negative upper bound is dropped even when it is the only finite one",
            r#"{"id": "a", "level_interval": [1, -5]}, "b""#,
            &["b"],
        ),
        (
            "an upper bound of zero is kept when no level is higher",
            r#"{"id": "a", "level_interval": [0, 0]}"#,
            &["a"],
        ),
        (
            "an upper bound of nan is always dropped",
            r#"{"id": "a", "level_interval": [1, "nan"]}, "b""#,
            &["b"],
        ),
        (
            "an infinite upper bound is kept and does not raise the top",
            r#"{"id": "a", "level_interval": [1, "inf"]}, {"id": "b", "level_interval": [1, 10]}"#,
            &["a", "b"],
        ),
    ] {
        assert_eq!(passives_of(entries), texts(want), "{name}");
    }
}

#[test]
fn read_level_interval_on_idless_entry_counts() {
    let ids = passives_of(r#"{"level_interval": [1, 60]}, {"id": "a", "level_interval": [1, 30]}"#);
    assert_eq!(ids, vec![Value::Nil]);
}

#[test]
fn read_rejects_roots_that_are_not_tables() {
    for json in ["\"x\"", "1", "true", "null", "null {}"] {
        assert_eq!(
            fault(json.as_bytes(), &Limits::default()),
            PlannerFault::NotABuild,
            "{json}"
        );
    }
}

#[test]
fn read_out_of_budget_names_the_planner_stage() {
    let doc = br#"{"passives": ["a", "b", "c"]}"#;
    let mut budget = RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 5));
    let err = planner::read(doc, &Limits::default(), &mut budget).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::BudgetExceeded(BudgetExceeded {
                stage: "import.planner",
                counter: Counter::Iterations,
            })
        ),
        "{err:?}"
    );
    assert_eq!(budget.stage(), REQUEST_STAGE);
    let mut budget = RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 6));
    assert!(planner::read(doc, &Limits::default(), &mut budget).is_ok());
}

#[test]
fn read_large_passive_list_over_memory_budget_names_the_planner_stage() {
    let entries = vec![r#""node""#; 2000].join(",");
    let doc = format!(r#"{{"passives": [{entries}]}}"#);
    let limit = |memory| RequestBudget::new(BudgetLimits::default().with(Counter::Memory, memory));
    let mut unlimited = limit(u64::MAX);
    let file = planner::read(doc.as_bytes(), &Limits::default(), &mut unlimited).unwrap();
    assert_eq!(file.passives.len(), 2000);
    let mut budget = limit(unlimited.used(Counter::Memory) - 1);
    let err = planner::read(doc.as_bytes(), &Limits::default(), &mut budget).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::BudgetExceeded(BudgetExceeded {
                stage: "import.planner",
                counter: Counter::Memory,
            })
        ),
        "{err:?}"
    );
}
