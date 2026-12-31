//! BuildPlanner import on native and on `wasm32` (Node): `import_planner` on the committed tree,
//! its `planner-import.v1` JSON, and the build XML the web writes from that JSON loading back.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::BTreeMap;

use tc_build::planner::{AscendancyWarning, ImportedGroup};
use tc_build::{
    AscendancyId, Attribute, Build, BuildError, ClassId, EffectId, Element, Limits,
    Node as XmlNode, NodeId, PlannerFault, SocketGroup, VariantOverride, WeaponSet,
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

fn children<'e>(element: &'e Element, name: &'e str) -> impl Iterator<Item = &'e Element> {
    element
        .children
        .iter()
        .filter_map(move |child| match child {
            XmlNode::Element(child) if child.name == name => Some(child),
            _ => None,
        })
}

fn only<'e>(element: &'e Element, name: &'e str) -> &'e Element {
    let mut found = children(element, name);
    let child = found.next().unwrap_or_else(|| panic!("no {name}"));
    assert!(found.next().is_none(), "more than one {name}");
    child
}

fn attribute<'e>(element: &'e Element, name: &str) -> Option<&'e str> {
    (element.attributes.iter())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

// Behaviour reference: src/Modules/BuildExportPoE2.lua ImportSkills, importGem;
// src/Classes/SkillsTab.lua ProcessSocketGroup, Save @ 60e8e7c4
fn assert_saved_groups(saved: &[SocketGroup], groups: &[ImportedGroup<'_>]) {
    assert_eq!(saved.len(), groups.len());
    for (saved, group) in saved.iter().zip(groups) {
        assert_eq!(saved.label.as_deref(), Some(""));
        assert!(saved.enabled);
        assert!(!saved.include_in_full_dps);
        assert_eq!(saved.weapon_sets, [Some(true); 3]);
        assert!((saved.main_active_skill - 1.0).abs() < f64::EPSILON);
        let gems: Vec<_> = (saved.gems.iter())
            .map(|gem| {
                (
                    gem.gem_id.as_deref(),
                    gem.variant_id.as_deref(),
                    &*gem.name_spec,
                    gem.level,
                    gem.quality,
                    gem.enabled,
                    gem.enable_global,
                    gem.count,
                    gem.corrupted,
                )
            })
            .collect();
        let want: Vec<_> = (group.gems.iter())
            .map(|imported| {
                let gem = imported.gem;
                (
                    Some(&*gem.game_id),
                    Some(&*gem.variant_id),
                    &*gem.name,
                    Some(f64::from(gem.natural_max_level)),
                    Some(0.0),
                    true,
                    [true, true],
                    1.0,
                    false,
                )
            })
            .collect();
        assert_eq!(gems, want);
    }
}

#[test]
fn planner_xml_sample_written_by_the_web_loads_as_the_imported_build() {
    let imported = duelist();
    let xml = sample("planner-duelist.xml");
    let build = Build::from_xml(&xml, &Limits::default(), &mut RequestBudget::default()).unwrap();
    assert_eq!(build.passive_spec, imported.import.spec);

    let groups = &imported.import.groups;
    assert_saved_groups(&build.skills.groups, groups);

    let root = tc_build::parse(&xml, &Limits::default(), &mut RequestBudget::default()).unwrap();
    let skill_set = only(only(&root, "Skills"), "SkillSet");
    let skill_ids: Vec<Vec<Option<&str>>> = children(skill_set, "Skill")
        .map(|skill| {
            children(skill, "Gem")
                .map(|gem| attribute(gem, "skillId"))
                .collect()
        })
        .collect();
    let want: Vec<Vec<Option<&str>>> = (groups.iter())
        .map(|group| {
            (group.gems.iter())
                .map(|gem| Some(&*gem.gem.granted_effect))
                .collect()
        })
        .collect();
    assert_eq!(skill_ids, want);
    let notes: BTreeMap<NodeId, String> =
        children(only(only(only(&root, "Tree"), "Spec"), "Notes"), "Note")
            .map(|note| {
                let id = attribute(note, "nodeId").unwrap().parse().unwrap();
                let [XmlNode::Text(text)] = note.children.as_slice() else {
                    panic!("note {id} is not one text run");
                };
                (NodeId(id), text.clone())
            })
            .collect();
    assert_eq!(notes, imported.import.notes);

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
