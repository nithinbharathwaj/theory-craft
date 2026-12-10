//! `setup::resolve` against the committed game data: each rejection and its passing neighbour,
//! and the stats each allocated node takes.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use tc_build::{Build, Limits, WeaponSet};
use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_data::{GameData, Manifest, NodeId, NodeOptions};
use tc_engine::setup::{Setup, resolve};
use tc_engine::{CalcError, InvalidBuild};

static DATA: LazyLock<GameData> = LazyLock::new(|| {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let dir = fs::read_dir(&root)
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
    let manifest = fs::read(dir.join("manifest.json")).unwrap();
    let files: BTreeMap<String, Vec<u8>> = Manifest::parse(&manifest)
        .unwrap()
        .files
        .into_iter()
        .map(|entry| (entry.path.clone(), fs::read(dir.join(&entry.path)).unwrap()))
        .collect();
    GameData::load(&manifest, |path| files.get(path).map(Vec::as_slice)).unwrap()
});

const WITCH: &str = r#"classInternalId="1" ascendancyInternalId="""#;

/// A build whose active spec has the attributes `spec` and the child elements `children`, after
/// the inactive specs `inactive`.
fn build(spec: &str, children: &str, inactive: &[&str]) -> Build {
    let mut specs: Vec<String> = inactive
        .iter()
        .map(|attrs| format!(r#"<Spec {attrs} nodes=""/>"#))
        .collect();
    specs.push(format!(
        r#"<Spec treeVersion="0_5" {spec}>{children}</Spec>"#
    ));
    let xml = format!(
        r#"<PathOfBuilding2><Build level="1" targetVersion="0_1"/><Tree activeSpec="{}">{}</Tree></PathOfBuilding2>"#,
        specs.len(),
        specs.concat()
    );
    Build::from_xml(xml.as_bytes(), &Limits::default()).unwrap()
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
