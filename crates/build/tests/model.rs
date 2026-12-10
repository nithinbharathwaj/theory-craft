//! The build model over the committed L4 fixtures and over malformed builds.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use tc_build::{
    AscendancyId, Attribute, Build, BuildError, ClassId, ConfigValue, Limits, NodeId, TreeVersion,
    WeaponSet,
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

fn with_config(config: &str) -> Result<Build, BuildError> {
    with_tree(SPEC, config)
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn from_xml_custom_mod_fixture_moves_legacy_text_into_default_block() {
    let build = fixture("custom-defences-monk-l50");
    let [block] = build.config.custom_mods.as_slice() else {
        panic!("{:?}", build.config.custom_mods);
    };
    assert_eq!((block.title.as_str(), block.enabled), ("Default", true));
    let lines: Vec<_> = block.lines().collect();
    assert_eq!(
        lines,
        [
            "+60 to Armour",
            "20% increased Armour",
            "10% more Armour",
            "+80 to Evasion Rating",
            "+40 to maximum Energy Shield",
            "10% increased maximum Energy Shield",
        ]
    );
    assert!(!build.config.inputs.contains_key("customMods"));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn from_xml_config_fixture_reads_inputs_and_placeholders() {
    let config = fixture("resist-penalty-witch-l50").config;
    assert_eq!(
        config.inputs.get("resistancePenalty"),
        Some(&ConfigValue::Number(0.0))
    );
    assert_eq!(config.placeholders.get("enemyLevel"), Some(&82.0));
}

const CONFIG_ERRORS: &[(&str, &str, BuildError)] = &[
    (
        "non-finite number",
        r#"<Config><ConfigSet id="1"><Input name="a" number="inf"/></ConfigSet></Config>"#,
        BuildError::InvalidField {
            element: "Input",
            field: "number",
        },
    ),
    (
        "input with no value",
        r#"<Config><ConfigSet id="1"><Input name="a"/></ConfigSet></Config>"#,
        BuildError::MissingField {
            element: "Input",
            field: "value",
        },
    ),
    (
        "unreadable boolean",
        r#"<Config><ConfigSet id="1"><Input name="a" boolean="yes"/></ConfigSet></Config>"#,
        BuildError::InvalidField {
            element: "Input",
            field: "boolean",
        },
    ),
    (
        "placeholder with no value",
        r#"<Config><ConfigSet id="1"><Placeholder name="a"/></ConfigSet></Config>"#,
        BuildError::MissingField {
            element: "Placeholder",
            field: "number",
        },
    ),
    (
        "duplicate config set",
        r#"<Config><ConfigSet id="1"/><ConfigSet id="1"/></Config>"#,
        BuildError::InvalidField {
            element: "ConfigSet",
            field: "id",
        },
    ),
    (
        "active config set absent",
        r#"<Config activeConfigSet="2"><ConfigSet id="1"/></Config>"#,
        BuildError::InvalidField {
            element: "Config",
            field: "activeConfigSet",
        },
    ),
    (
        "legacy config",
        r#"<Config><Input name="a" number="1"/></Config>"#,
        BuildError::Unsupported {
            feature: "config outside a config set",
        },
    ),
    (
        "element inside a block",
        r#"<Config><ConfigSet id="1"><CustomModifierBlock><b/></CustomModifierBlock></ConfigSet></Config>"#,
        BuildError::InvalidField {
            element: "CustomModifierBlock",
            field: "text",
        },
    ),
    (
        "unreadable block state",
        r#"<Config><ConfigSet id="1"><CustomModifierBlock enabled="no"/></ConfigSet></Config>"#,
        BuildError::InvalidField {
            element: "CustomModifierBlock",
            field: "enabled",
        },
    ),
    (
        "numeric legacy custom mods",
        r#"<Config><ConfigSet id="1"><Input name="customMods" number="5"/></ConfigSet></Config>"#,
        BuildError::InvalidField {
            element: "Input",
            field: "customMods",
        },
    ),
];

#[test]
fn from_xml_config_errors() {
    for (name, config, want) in CONFIG_ERRORS {
        let got = with_config(config).unwrap_err();
        assert_eq!(format!("{got:?}"), format!("{want:?}"), "{name}");
    }
}

#[test]
fn from_xml_reads_active_config_set_values() {
    let build = with_config(
        r#"<Config activeConfigSet="2"><ConfigSet id="1"><Input name="a" number="9"/></ConfigSet>
        <ConfigSet id="2"><Input name="a" number="1.5e1"/><Input name="b" boolean="false"/>
        <Placeholder name="c" string="x"/><Placeholder name="d" number="-2"/>
        <Input name="enemyIsBoss" string="uber atziri"/><Input name="presetBossSkills" string="Uber Fire"/>
        </ConfigSet></Config>"#,
    )
    .unwrap();
    let text = |s: &str| ConfigValue::Text(s.to_owned());
    let inputs = BTreeMap::from([
        ("a".to_owned(), ConfigValue::Number(15.0)),
        ("b".to_owned(), ConfigValue::Boolean(false)),
        ("c".to_owned(), text("x")),
        ("enemyIsBoss".to_owned(), text("Boss")),
        ("presetBossSkills".to_owned(), text("Fire")),
    ]);
    assert_eq!(build.config.inputs, inputs);
    assert_eq!(
        build.config.placeholders,
        BTreeMap::from([("d".to_owned(), -2.0)])
    );
}

#[test]
fn from_xml_enemy_is_boss_is_title_cased_and_renamed() {
    let cases = [
        ("SHAPER", "Pinnacle"),
        ("sirus", "Pinnacle"),
        ("pinnacle", "Pinnacle"),
        ("3rd boss-x", "3Rd Boss-X"),
    ];
    for (saved, want) in cases {
        let build = with_config(&format!(
            r#"<Config><ConfigSet id="1"><Input name="enemyIsBoss" string="{saved}"/></ConfigSet></Config>"#
        ))
        .unwrap();
        let got = build.config.inputs.get("enemyIsBoss");
        assert_eq!(got, Some(&ConfigValue::Text(want.to_owned())), "{saved}");
    }
}

#[test]
fn from_xml_custom_mod_blocks_and_legacy_text() {
    let blocks = |config: &str| {
        with_config(config)
            .unwrap()
            .config
            .custom_mods
            .into_iter()
            .map(|b| (b.title, b.enabled, b.text))
            .collect::<Vec<_>>()
    };
    let block = |title: &str, enabled, text: &str| (title.to_owned(), enabled, text.to_owned());
    assert_eq!(blocks(""), [block("Default", true, "")]);
    assert_eq!(
        blocks(r#"<Config><ConfigSet id="1"/></Config>"#),
        [block("Default", true, "")]
    );
    assert_eq!(
        blocks(
            r#"<Config><ConfigSet id="1"><Input name="customMods" string="a"/>
            <CustomModifierBlock title="T" enabled="false"> </CustomModifierBlock></ConfigSet></Config>"#
        ),
        [block("Default", true, "a")]
    );
    assert_eq!(
        blocks(
            r#"<Config><ConfigSet id="1"><Input name="customMods" string="a"/>
            <CustomModifierBlock title="T" enabled="false">b</CustomModifierBlock></ConfigSet></Config>"#
        ),
        [block("T", false, "b")]
    );
    assert_eq!(
        blocks(
            r#"<Config><ConfigSet id="1"><Input name="customMods" string="a"/>
            <CustomModifierBlock/><CustomModifierBlock title="U"/></ConfigSet></Config>"#
        ),
        [block("Default", true, ""), block("U", true, "")]
    );
}

#[test]
fn custom_mod_block_lines_strip_escapes_in_two_passes() {
    let mut block = tc_build::CustomModBlock::default();
    block.text = "^^12\n^x12345g\n\x0b ^x00ff00^1+5 to Life \t\n   ".to_owned();
    let lines: Vec<_> = block.lines().collect();
    assert_eq!(lines, ["^2", "^x12345g", "+5 to Life"]);
}
