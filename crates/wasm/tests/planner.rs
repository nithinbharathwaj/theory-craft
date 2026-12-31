//! BuildPlanner import on native and on `wasm32` (Node): `import_planner` on the committed tree,
//! its `planner-import.v1` JSON, and the build XML the web writes from that JSON loading back.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::BTreeMap;

use tc_build::planner::AscendancyWarning;
use tc_build::{
    AscendancyId, Attribute, Build, BuildError, ClassId, EffectId, Limits, NodeId, PlannerFault,
    VariantOverride, WeaponSet,
};
use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, BudgetLimits, Counter};
use tc_wasm::{BuildInput, Error, ImportedPlanner, calculate, import_planner, planner_import_json};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, REPO, read};

fn sample(name: &str) -> Vec<u8> {
    read(&format!("{REPO}/crates/wasm/tests/samples/{name}"))
}

fn duelist() -> ImportedPlanner<'static> {
    import_planner(
        &DATA,
        &sample("planner-duelist.build"),
        &mut RequestBudget::default(),
    )
    .unwrap()
}

fn ids(ids: &[u32]) -> Vec<NodeId> {
    ids.iter().copied().map(NodeId).collect()
}

#[test]
fn import_planner_duelist_plan_allocates_the_connected_passives_with_their_choices() {
    let imported = duelist();
    let import = &imported.import;
    assert_eq!(imported.file_passives, 8);
    assert!(imported.unsupported.is_empty());
    assert_eq!(import.name.as_deref(), Some(r#"Round <Trip> & "Plan""#));
    assert_eq!(import.spec.class, ClassId(3));
    assert_eq!(
        import.spec.ascendancy,
        Some(AscendancyId("Duelist1".to_owned()))
    );
    assert_eq!(
        import.spec.nodes,
        ids(&[635, 2349, 7741, 42350, 42459, 50986, 59779, 59915, 62386])
    );
    assert_eq!(
        import.spec.weapon_sets,
        BTreeMap::from([
            (NodeId(7741), WeaponSet::First),
            (NodeId(42350), WeaponSet::Second),
        ])
    );
    assert_eq!(
        import.spec.attribute_overrides,
        BTreeMap::from([
            (NodeId(7741), Attribute::Intelligence),
            (NodeId(42350), Attribute::Strength),
            (NodeId(56216), Attribute::Dexterity),
        ])
    );
    assert_eq!(
        import.spec.variant_overrides,
        [VariantOverride {
            node: NodeId(635),
            effect: EffectId(20051),
        }]
    );
    assert_eq!(
        import.notes,
        BTreeMap::from([
            (NodeId(7741), "Intelligence\nline two".to_owned()),
            (NodeId(56216), "Dex & <more>".to_owned()),
        ])
    );
    assert_eq!(import.warnings.disconnected, ids(&[56216]));
    assert_eq!(import.warnings.unknown_passives, ["nope"]);
    assert_eq!(import.warnings.unknown_gems, ["nosupport"]);
    assert_eq!(import.warnings.ascendancy, None);
}

#[test]
fn import_planner_ascendancy_warning_is_written_with_its_kind() {
    let rows: [(&[u8], AscendancyWarning, &str); 2] = [
        (
            br#"{"ascendancy": "Duelist9", "passives": ["projectiles18"]}"#,
            AscendancyWarning::Unknown {
                id: "Duelist9".to_owned(),
            },
            r#""ascendancy":{"kind":"unknown","id":"Duelist9"}"#,
        ),
        (
            br#"{"passives": ["projectiles18"]}"#,
            AscendancyWarning::Missing,
            r#""ascendancy":{"kind":"missing"}"#,
        ),
    ];
    for (bytes, warning, written) in rows {
        let imported = import_planner(&DATA, bytes, &mut RequestBudget::default()).unwrap();
        assert_eq!(imported.import.warnings.ascendancy, Some(warning));
        let json = planner_import_json(&imported, &DATA, &mut RequestBudget::default()).unwrap();
        assert!(json.contains(written), "{json}");
    }
}

#[test]
fn import_planner_rejected_files_fail_with_their_fault() {
    let rows: [(&str, &[u8], PlannerFault); 3] = [
        ("empty", b"", PlannerFault::NotJson),
        ("a number", b"1", PlannerFault::NotABuild),
        (
            "weapon set 4",
            br#"{"passives": [{"id": "projectiles18", "weapon_set": 4}]}"#,
            PlannerFault::WeaponSet,
        ),
    ];
    for (name, bytes, fault) in rows {
        let error = import_planner(&DATA, bytes, &mut RequestBudget::default()).unwrap_err();
        assert!(
            matches!(error, Error::Build(BuildError::InvalidPlanner(got)) if got == fault),
            "{name}: {error:?}"
        );
    }
}

#[test]
fn planner_import_json_out_of_memory_fails_in_the_import_stage() {
    let imported = duelist();
    let budget = &mut RequestBudget::new(BudgetLimits::default().with(Counter::Memory, 64));
    let error = planner_import_json(&imported, &DATA, budget).unwrap_err();
    let want = BudgetExceeded {
        stage: "import.planner",
        counter: Counter::Memory,
    };
    assert!(
        matches!(error, Error::Build(BuildError::BudgetExceeded(got)) if got == want),
        "{error:?}"
    );
    assert_eq!(budget.stage(), "request");
}

#[test]
fn planner_xml_sample_written_by_the_web_loads_as_the_imported_build() {
    let imported = duelist();
    let xml = sample("planner-duelist.xml");
    let build = Build::from_xml(&xml, &Limits::default(), &mut RequestBudget::default()).unwrap();
    assert_eq!(build.passive_spec, imported.import.spec);
    let gems: Vec<Vec<(Option<&str>, Option<f64>)>> = build
        .skills
        .groups
        .iter()
        .map(|group| {
            group
                .gems
                .iter()
                .map(|gem| (gem.gem_id.as_deref(), gem.level))
                .collect()
        })
        .collect();
    let want: Vec<Vec<(Option<&str>, Option<f64>)>> = imported
        .import
        .groups
        .iter()
        .map(|group| {
            group
                .gems
                .iter()
                .map(|gem| (Some(&*gem.gem.game_id), Some(f64::from(gem.level))))
                .collect()
        })
        .collect();
    assert_eq!(gems, want);
    let xml = String::from_utf8(xml).unwrap();
    let calculation = calculate(
        &DATA,
        DATA.oracle(),
        BuildInput::Xml(&xml),
        &mut RequestBudget::default(),
    )
    .unwrap();
    assert!(
        !calculation.diagnostics().iter().any(|diagnostic| matches!(
            diagnostic.kind,
            tc_engine::DiagnosticKind::PrunedNodes { .. }
        )),
        "{:?}",
        calculation.diagnostics()
    );
}
