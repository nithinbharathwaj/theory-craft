//! `setup::resolve` against the committed game data: each rejection and its passing neighbour,
//! and the stats each allocated node takes.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::fs;

use tc_build::{Build, WeaponSet};
use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_data::{FileEntry, FileName, GameData, Manifest, NodeId, NodeOptions};
use tc_engine::setup::{Setup, resolve};
use tc_engine::{CalcError, InvalidBuild};

use common::{DATA, WITCH, Xml};

/// A build whose active spec has the attributes `spec` and the child elements `children`, after
/// the inactive specs `inactive`.
fn build(spec: &str, children: &str, inactive: &[&str]) -> Build {
    let spec_children = children;
    Xml {
        spec,
        spec_children,
        inactive,
        ..Xml::default()
    }
    .build()
}

fn resolved(build: &Build) -> Result<Setup<'static>, CalcError> {
    resolve(
        build,
        &DATA,
        &mut RequestBudget::new(BudgetLimits::default()),
    )
}

fn rejection(build: &Build) -> InvalidBuild {
    match resolved(build) {
        Err(CalcError::InvalidBuild(invalid)) => invalid,
        other => panic!("{other:?}"),
    }
}

fn ids(setup: &Setup<'_>) -> Vec<u32> {
    setup
        .saved()
        .iter()
        .map(|node| node.node.id.get())
        .collect()
}

#[test]
fn resolve_witch_takes_her_start_node_and_the_saved_nodes_in_order() {
    let build = build(
        &format!(r#"{WITCH} nodes="1200,9999999,722,1200""#),
        "",
        &[],
    );
    let setup = resolved(&build).unwrap();
    assert_eq!(&*setup.class().name, "Witch");
    assert_eq!(setup.ascendancy().index, 0);
    assert_eq!(setup.class_start().node.id, NodeId::new(54447));
    assert!(setup.ascendancy_start().is_none());
    assert_eq!(ids(&setup), [1200, 722, 1200]);
    assert_eq!(setup.unknown(), [9_999_999]);
}

#[test]
fn resolve_ascendancy_takes_its_start_node() {
    let build = build(
        r#"classInternalId="1" ascendancyInternalId="Witch3b" nodes="""#,
        "",
        &[],
    );
    let setup = resolved(&build).unwrap();
    assert_eq!(&*setup.ascendancy().name, "Abyssal Lich");
    assert_eq!(
        setup.ascendancy_start().unwrap().node.id,
        NodeId::new(23710)
    );
}

#[test]
fn resolve_against_data_of_another_tree_version_is_rejected() {
    let dir = common::data_dir();
    let manifest = fs::read(dir.join("manifest.json")).unwrap();
    let mut files: BTreeMap<String, Vec<u8>> = Manifest::parse(&manifest)
        .unwrap()
        .files
        .into_iter()
        .map(|entry| (entry.path.clone(), fs::read(dir.join(&entry.path)).unwrap()))
        .collect();
    let old = Manifest::parse(&manifest)
        .unwrap()
        .files
        .into_iter()
        .find(|entry| entry.name == FileName::Tree)
        .unwrap();
    let tree = String::from_utf8(files.remove(&old.path).unwrap())
        .unwrap()
        .replacen(r#""treeVersion":"0_5""#, r#""treeVersion":"0_4""#, 1)
        .into_bytes();
    let new = FileEntry::new(FileName::Tree, &tree, old.records);
    let manifest = String::from_utf8(manifest)
        .unwrap()
        .replacen(r#""tree_version": "0_5""#, r#""tree_version": "0_4""#, 1)
        .replacen(&old.path, &new.path, 1)
        .replacen(&old.sha256, &new.sha256, 1);
    files.insert(new.path, tree);
    let data = GameData::load(manifest.as_bytes(), |path| {
        files.get(path).map(Vec::as_slice)
    })
    .unwrap();
    assert_eq!(data.manifest().tree_version, "0_4");
    let build = build(&format!(r#"{WITCH} nodes="""#), "", &[]);
    let err = resolve(&build, &data, &mut RequestBudget::default()).unwrap_err();
    assert!(
        matches!(
            err,
            CalcError::InvalidBuild(InvalidBuild::TreeUnavailable { version: "0_5" })
        ),
        "{err:?}"
    );
}

#[test]
fn resolve_unknown_class_is_rejected() {
    let build = build(
        r#"classInternalId="3" ascendancyInternalId="" nodes="""#,
        "",
        &[],
    );
    assert_eq!(rejection(&build), InvalidBuild::UnknownClass { class: 3 });
}

#[test]
fn resolve_ascendancy_of_another_class_is_rejected() {
    let build = build(
        r#"classInternalId="1" ascendancyInternalId="Monk1" nodes="""#,
        "",
        &[],
    );
    assert_eq!(rejection(&build), InvalidBuild::UnknownAscendancy);
}

#[test]
fn resolve_inactive_spec_with_a_class_the_tree_lacks_is_rejected() {
    let inactive = [
        r#"treeVersion="0_5" classInternalId="1" ascendancyInternalId="""#,
        r#"treeVersion="0_5" classInternalId="3" classId="3" ascendancyInternalId="""#,
    ];
    let build = build(&format!(r#"{WITCH} nodes="""#), "", &inactive);
    assert_eq!(
        rejection(&build),
        InvalidBuild::InactiveSpecClass { index: 1 }
    );
}

#[test]
fn resolve_inactive_spec_whose_ascendancy_ends_absent_is_skipped() {
    let skipped =
        r#"treeVersion="0_5" classInternalId="3" classId="3" ascendancyInternalId="Nobody""#;
    let build = build(&format!(r#"{WITCH} nodes="""#), "", &[skipped]);
    assert!(resolved(&build).is_ok());
}

#[test]
fn resolve_inactive_spec_with_an_unreadable_legacy_class_is_rejected() {
    let unreadable = r#"treeVersion="0_5" classId="x" ascendClassId="0""#;
    let build = build(&format!(r#"{WITCH} nodes="""#), "", &[unreadable]);
    assert_eq!(
        rejection(&build),
        InvalidBuild::InactiveSpecClass { index: 0 }
    );
}

#[test]
fn resolve_inactive_spec_on_another_tree_is_rejected() {
    let old = r#"treeVersion="0_4" classInternalId="1" ascendancyInternalId="""#;
    let build = build(&format!(r#"{WITCH} nodes="""#), "", &[old]);
    assert_eq!(
        rejection(&build),
        InvalidBuild::InactiveSpecTree { index: 0 }
    );
}

#[test]
fn resolve_switchable_node_takes_the_option_of_the_class() {
    let build = build(&format!(r#"{WITCH} nodes="1755,1143""#), "", &[]);
    let setup = resolved(&build).unwrap();
    let [witch, druid] = setup.saved() else {
        panic!("{:?}", ids(&setup));
    };
    let option = witch.node.switched_to("Witch", None).unwrap();
    assert_eq!(witch.stats, &*option.stats);
    assert_eq!(witch.source, option.id.unwrap());
    assert_eq!(
        (druid.stats, druid.source),
        (&*druid.node.stats, druid.node.id)
    );
}

#[test]
fn resolve_attribute_override_takes_the_chosen_option_on_attribute_nodes_only() {
    let overrides = r#"<Overrides><AttributeOverride dexNodes="722,1143" intNodes="" strNodes=""/></Overrides>"#;
    let build = build(&format!(r#"{WITCH} nodes="722,1200,1143""#), overrides, &[]);
    let setup = resolved(&build).unwrap();
    let [chosen, plain, ignored] = setup.saved() else {
        panic!("{:?}", ids(&setup));
    };
    let NodeOptions::Choices(choices) = &chosen.node.options else {
        panic!("{:?}", chosen.node.options);
    };
    assert_eq!(chosen.stats, &*choices[1].stats);
    assert_eq!(chosen.source, NodeId::new(722));
    assert_eq!(plain.stats, &*plain.node.stats);
    assert_eq!(ignored.stats, &*ignored.node.stats);
}

#[test]
fn resolve_weapon_sets_apply_to_the_saved_nodes_they_name() {
    let sets = r#"<WeaponSet1 nodes="722,54447"/><WeaponSet2 nodes="1200"/>"#;
    let build = build(&format!(r#"{WITCH} nodes="722,1200,1140""#), sets, &[]);
    let setup = resolved(&build).unwrap();
    let sets: Vec<_> = setup.saved().iter().map(|node| node.weapon_set).collect();
    assert_eq!(
        sets,
        [Some(WeaponSet::First), Some(WeaponSet::Second), None]
    );
    assert_eq!(setup.class_start().weapon_set, None);
}

#[test]
fn resolve_charges_each_saved_node_before_reading_it() {
    let build = build(&format!(r#"{WITCH} nodes="722,1200,1140""#), "", &[]);
    let limits = BudgetLimits::default().with(Counter::Iterations, 2);
    let err = resolve(&build, &DATA, &mut RequestBudget::new(limits)).unwrap_err();
    assert!(
        matches!(&err, CalcError::BudgetExceeded(exceeded) if exceeded.counter == Counter::Iterations),
        "{err:?}"
    );
}
