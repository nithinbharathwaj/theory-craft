//! The build model over the committed L4 fixtures and over malformed builds.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use tc_build::{
    AscendancyId, Attribute, Build, BuildError, ClassId, Limits, NodeId, TreeVersion, WeaponSet,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SPEC: &str =
    r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="1,2"/>"#;

fn read(xml: &str) -> Result<Build, BuildError> {
    Build::from_xml(xml.as_bytes(), &Limits::default())
}

/// A build with level 50, the given `Tree` children and the given other sections.
fn with_tree(specs: &str, sections: &str) -> Result<Build, BuildError> {
    read(&format!(
        r#"<PathOfBuilding2><Build level="50"/><Tree>{specs}</Tree>{sections}</PathOfBuilding2>"#
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn fixture(id: &str) -> Build {
    let path = format!(
        "{}/../../tests/crosscheck/golden/L4/{id}/build.xml",
        env!("CARGO_MANIFEST_DIR")
    );
    Build::from_xml(&std::fs::read(path).unwrap(), &Limits::default()).unwrap()
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn from_xml_every_l4_fixture_reads() {
    let dir = format!(
        "{}/../../tests/crosscheck/golden/L4",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut read = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let xml = std::fs::read(entry.unwrap().path().join("build.xml")).unwrap();
        let build = Build::from_xml(&xml, &Limits::default());
        assert!(build.is_ok(), "{build:?}");
        read += 1;
    }
    assert_eq!(read, 48);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn from_xml_tree_fixture_reads_class_nodes_and_overrides() {
    let build = fixture("tree-life-witch-l90");
    let spec = &build.passive_spec;
    assert_eq!(build.level.get(), 90);
    assert_eq!(spec.tree_version, TreeVersion::V0_5);
    assert_eq!(spec.class, ClassId(1));
    assert_eq!(spec.ascendancy, None);
    let ids = [
        4203, 9485, 42736, 44871, 54447, 56216, 57110, 59603, 60685, 62159,
    ];
    assert_eq!(spec.nodes, ids.map(NodeId));
    let overrides: BTreeMap<_, _> = [4203, 9485, 42736, 56216, 60685]
        .map(|id| (NodeId(id), Attribute::Strength))
        .into();
    assert_eq!(spec.attribute_overrides, overrides);
    assert!(spec.weapon_sets.is_empty());
}

const SPEC_ERRORS: &[(&str, &str, BuildError)] = &[
    (
        "unsupported tree version",
        r#"<Spec treeVersion="0_4" classInternalId="1" ascendancyInternalId="" nodes=""/>"#,
        BuildError::UnsupportedTreeVersion,
    ),
    (
        "missing tree version",
        r#"<Spec classInternalId="1" ascendancyInternalId="" nodes=""/>"#,
        BuildError::MissingField {
            element: "Spec",
            field: "treeVersion",
        },
    ),
    (
        "legacy class id only",
        r#"<Spec treeVersion="0_5" classId="1" ascendancyInternalId="" nodes=""/>"#,
        BuildError::MissingField {
            element: "Spec",
            field: "classInternalId",
        },
    ),
    (
        "empty node in list",
        r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="1,,2"/>"#,
        BuildError::InvalidField {
            element: "Spec",
            field: "nodes",
        },
    ),
    (
        "node id over u32",
        r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="4294967296"/>"#,
        BuildError::InvalidField {
            element: "Spec",
            field: "nodes",
        },
    ),
    (
        "mastery effects",
        r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="" masteryEffects="{1,2}"/>"#,
        BuildError::Unsupported {
            feature: "mastery effects",
        },
    ),
    (
        "jewel socket",
        r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes=""><Sockets><Socket nodeId="1" itemId="3"/></Sockets></Spec>"#,
        BuildError::Unsupported {
            feature: "jewel sockets",
        },
    ),
    (
        "third weapon set",
        r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes=""><WeaponSet3 nodes="1"/></Spec>"#,
        BuildError::Unsupported {
            feature: "weapon set",
        },
    ),
    (
        "override list missing",
        r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes=""><Overrides><AttributeOverride strNodes="" dexNodes=""/></Overrides></Spec>"#,
        BuildError::MissingField {
            element: "AttributeOverride",
            field: "intNodes",
        },
    ),
    (
        "no spec",
        "",
        BuildError::MissingElement { element: "Spec" },
    ),
];

#[test]
fn from_xml_spec_errors() {
    for (name, specs, want) in SPEC_ERRORS {
        let got = with_tree(specs, "").unwrap_err();
        assert_eq!(format!("{got:?}"), format!("{want:?}"), "{name}");
    }
}

#[test]
fn from_xml_build_errors() {
    let cases: &[(&str, &str, BuildError)] = &[
        ("wrong root", "<PathOfBuilding/>", BuildError::NotABuild),
        (
            "no build element",
            &format!("<PathOfBuilding2><Tree>{SPEC}</Tree></PathOfBuilding2>"),
            BuildError::MissingElement { element: "Build" },
        ),
        (
            "no tree",
            r#"<PathOfBuilding2><Build level="1"/></PathOfBuilding2>"#,
            BuildError::MissingElement { element: "Tree" },
        ),
        (
            "level 0",
            &format!(r#"<PathOfBuilding2><Build level="0"/><Tree>{SPEC}</Tree></PathOfBuilding2>"#),
            BuildError::InvalidField {
                element: "Build",
                field: "level",
            },
        ),
        (
            "level 101",
            &format!(
                r#"<PathOfBuilding2><Build level="101"/><Tree>{SPEC}</Tree></PathOfBuilding2>"#
            ),
            BuildError::InvalidField {
                element: "Build",
                field: "level",
            },
        ),
        (
            "signed level",
            &format!(
                r#"<PathOfBuilding2><Build level="+5"/><Tree>{SPEC}</Tree></PathOfBuilding2>"#
            ),
            BuildError::InvalidField {
                element: "Build",
                field: "level",
            },
        ),
        (
            "missing level",
            &format!("<PathOfBuilding2><Build/><Tree>{SPEC}</Tree></PathOfBuilding2>"),
            BuildError::MissingField {
                element: "Build",
                field: "level",
            },
        ),
        (
            "active spec past the end",
            &format!(
                r#"<PathOfBuilding2><Build level="1"/><Tree activeSpec="2">{SPEC}</Tree></PathOfBuilding2>"#
            ),
            BuildError::InvalidField {
                element: "Tree",
                field: "activeSpec",
            },
        ),
        (
            "active spec zero",
            &format!(
                r#"<PathOfBuilding2><Build level="1"/><Tree activeSpec="0">{SPEC}</Tree></PathOfBuilding2>"#
            ),
            BuildError::InvalidField {
                element: "Tree",
                field: "activeSpec",
            },
        ),
    ];
    for (name, xml, want) in cases {
        let got = read(xml).unwrap_err();
        assert_eq!(format!("{got:?}"), format!("{want:?}"), "{name}");
    }
}

#[test]
fn from_xml_level_bounds_are_inclusive() {
    for level in [1, 100] {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="{level}"/><Tree>{SPEC}</Tree></PathOfBuilding2>"#
        );
        assert_eq!(read(&xml).unwrap().level.get(), level);
    }
}

#[test]
fn from_xml_reads_active_spec_ascendancy_and_weapon_sets() {
    let specs = r#"<Spec treeVersion="0_4" classInternalId="1" ascendancyInternalId="" nodes=""/>"#;
    let err = with_tree(&format!(r#"{specs}{SPEC}"#), "").unwrap_err();
    assert!(matches!(err, BuildError::UnsupportedTreeVersion), "{err:?}");

    let second = r#"<Spec treeVersion="0_5" classInternalId="3" ascendancyInternalId="Witch1" nodes="7,8,9">
        <WeaponSet1 nodes="7"/><WeaponSet2 nodes="8,9"/>
        <Overrides><AttributeOverride strNodes="7" dexNodes="" intNodes="7"/></Overrides></Spec>"#;
    let tree = format!(r#"<Tree activeSpec="2">{SPEC}{second}</Tree>"#);
    let build = read(&format!(
        r#"<PathOfBuilding2><Build level="5"/>{tree}</PathOfBuilding2>"#
    ))
    .unwrap();
    let spec = build.passive_spec;
    assert_eq!(spec.class, ClassId(3));
    assert_eq!(spec.ascendancy, Some(AscendancyId("Witch1".to_owned())));
    assert_eq!(spec.nodes, [7, 8, 9].map(NodeId));
    let sets: BTreeMap<_, _> = [
        (NodeId(7), WeaponSet::First),
        (NodeId(8), WeaponSet::Second),
        (NodeId(9), WeaponSet::Second),
    ]
    .into();
    assert_eq!(spec.weapon_sets, sets);
    assert_eq!(
        spec.attribute_overrides,
        BTreeMap::from([(NodeId(7), Attribute::Intelligence)])
    );
}

#[test]
fn from_xml_later_sections_replace_earlier_ones() {
    let other = r#"<Spec treeVersion="0_5" classInternalId="2" ascendancyInternalId="" nodes=""/>"#;
    let build = read(&format!(
        r#"<PathOfBuilding2><Build level="7"/><Build level="8"/><Tree>{SPEC}</Tree><Tree>{other}</Tree>
        <Items id="a"/><Items id="b"/></PathOfBuilding2>"#
    ))
    .unwrap();
    assert_eq!(build.level.get(), 7);
    assert_eq!(build.passive_spec.class, ClassId(2));
    let items = build.items.unwrap();
    assert_eq!(items.attributes, [("id".to_owned(), "b".to_owned())]);
    assert!(build.skills.is_none());
}
