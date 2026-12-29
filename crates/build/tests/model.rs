//! The build model over the committed L4 fixtures and over malformed builds.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use tc_build::{
    AscendancyId, Attribute, Build, BuildError, ClassId, ConfigValue, EffectId, LegacyId, Limits,
    NodeId, SocketedJewel, TreeVersion, VariantOverride, WeaponSet,
};
use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, BudgetLimits, Counter};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SPEC: &str =
    r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="1,2"/>"#;

fn read(xml: &str) -> Result<Build, BuildError> {
    Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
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
    let xml = std::fs::read(path).unwrap();
    Build::from_xml(&xml, &Limits::default(), &mut RequestBudget::default()).unwrap()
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
        let build = Build::from_xml(&xml, &Limits::default(), &mut RequestBudget::default());
        assert!(build.is_ok(), "{build:?}");
        read += 1;
    }
    let fixtures = format!(
        "{}/../../tests/crosscheck/fixtures/L4",
        env!("CARGO_MANIFEST_DIR")
    );
    assert_eq!(read, std::fs::read_dir(fixtures).unwrap().count());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn from_xml_tree_fixture_reads_class_nodes_and_overrides() {
    let build = fixture("tree-life-witch-l90");
    let spec = &build.passive_spec;
    assert_eq!(build.level.get(), 90);
    assert_eq!(spec.tree_version, TreeVersion::V1_0);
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
    assert!(spec.variant_overrides.is_empty());
}

/// A `Spec` on tree 0_5 with the given extra attributes and children.
fn spec(attributes: &str, children: &str) -> String {
    format!(
        r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="" {attributes}>{children}</Spec>"#
    )
}

#[test]
fn from_xml_spec_errors() {
    let cases = [
        (
            "active spec on a known but unsupported version",
            r#"<Spec treeVersion="0_4" classInternalId="1" ascendancyInternalId="" nodes=""/>"#
                .to_owned(),
            BuildError::UnsupportedTreeVersion,
        ),
        (
            "active spec with no version, which PoB2 reads as 0_1",
            r#"<Spec classInternalId="1" ascendancyInternalId="" nodes=""/>"#.to_owned(),
            BuildError::UnsupportedTreeVersion,
        ),
        (
            "inactive spec on an unknown version",
            format!(r#"{SPEC}<Spec treeVersion="9_9"/>"#),
            BuildError::UnsupportedTreeVersion,
        ),
        (
            "legacy class id only",
            r#"<Spec treeVersion="0_5" classId="1" ascendancyInternalId="" nodes=""/>"#.to_owned(),
            BuildError::MissingField { element: "Spec", field: "classInternalId" },
        ),
        (
            "node id over u32",
            r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="4294967296"/>"#
                .to_owned(),
            BuildError::InvalidField { element: "Spec", field: "nodes" },
        ),
        (
            "socket with no node id",
            spec("", r#"<Sockets><Socket itemId="3"/></Sockets>"#),
            BuildError::MissingField { element: "Socket", field: "nodeId" },
        ),
        (
            "socket with no item id",
            spec("", r#"<Sockets><Socket nodeId="x"/></Sockets>"#),
            BuildError::MissingField { element: "Socket", field: "itemId" },
        ),
        (
            "socket with a fractional item id",
            spec("", r#"<Sockets><Socket nodeId="1" itemId="1.5"/></Sockets>"#),
            BuildError::Unsupported { feature: "jewel socket id" },
        ),
        (
            "socket with a negative node id",
            spec("", r#"<Sockets><Socket nodeId="-1" itemId="2"/></Sockets>"#),
            BuildError::Unsupported { feature: "jewel socket id" },
        ),
        (
            "fourth weapon set",
            spec("", r#"<WeaponSet4 nodes="1"/>"#),
            BuildError::Unsupported { feature: "weapon set" },
        ),
        (
            "weapon set with no nodes",
            spec("", "<WeaponSetX/>"),
            BuildError::MissingField { element: "WeaponSet", field: "nodes" },
        ),
        (
            "override list missing",
            spec("", r#"<Overrides><AttributeOverride strNodes="" dexNodes=""/></Overrides>"#),
            BuildError::MissingField { element: "AttributeOverride", field: "intNodes" },
        ),
        (
            "text among overrides",
            spec("", "<Overrides>x</Overrides>"),
            BuildError::InvalidField {
                element: "Overrides",
                field: "text",
            },
        ),
        ("no spec", String::new(), BuildError::MissingElement { element: "Spec" }),
    ];
    for (name, specs, want) in cases {
        let got = with_tree(&specs, "").unwrap_err();
        assert_eq!(format!("{got:?}"), format!("{want:?}"), "{name}");
    }
}

#[test]
fn from_xml_reads_active_and_inactive_specs_on_trees_0_5_and_1_0() {
    for (version, want) in [("0_5", TreeVersion::V0_5), ("1_0", TreeVersion::V1_0)] {
        let spec = format!(
            r#"<Spec treeVersion="{version}" classInternalId="1" ascendancyInternalId="" nodes=""/>"#
        );
        let build = with_tree(&format!("{spec}{spec}"), "").unwrap();
        assert_eq!(build.passive_spec.tree_version, want, "{version}");
        assert_eq!(want.as_str(), version);
        let inactive: Vec<_> = build
            .inactive_spec_classes
            .iter()
            .map(|c| c.tree_version.as_str())
            .collect();
        assert_eq!(inactive, [version]);
    }
}

#[test]
fn from_xml_build_errors() {
    let tree = format!("<Tree>{SPEC}</Tree>");
    let cases = [
        (
            "wrong root",
            "<PathOfBuilding/>".to_owned(),
            BuildError::NotABuild,
        ),
        (
            "no build element",
            format!("<PathOfBuilding2>{tree}</PathOfBuilding2>"),
            BuildError::MissingElement { element: "Build" },
        ),
        (
            "no tree",
            r#"<PathOfBuilding2><Build level="1"/></PathOfBuilding2>"#.to_owned(),
            BuildError::MissingElement { element: "Tree" },
        ),
        (
            "automatic level",
            format!(
                r#"<PathOfBuilding2><Build level="5" characterLevelAutoMode="true"/>{tree}</PathOfBuilding2>"#
            ),
            BuildError::Unsupported {
                feature: "automatic character level",
            },
        ),
        (
            "root-level legacy spec",
            format!(r#"<PathOfBuilding2><Build level="5"/>{tree}{SPEC}</PathOfBuilding2>"#),
            BuildError::Unsupported {
                feature: "root-level passive spec",
            },
        ),
        (
            "repeated items",
            format!(
                r#"<PathOfBuilding2><Build level="5"/>{tree}<Items/><Items/></PathOfBuilding2>"#
            ),
            BuildError::Unsupported {
                feature: "repeated Items section",
            },
        ),
        (
            "repeated tree, the earlier on an unknown version",
            format!(
                r#"<PathOfBuilding2><Build level="5"/><Tree><Spec treeVersion="9_9"/></Tree>{tree}</PathOfBuilding2>"#
            ),
            BuildError::Unsupported {
                feature: "repeated Tree section",
            },
        ),
    ];
    for (name, xml, want) in cases {
        let got = read(&xml).unwrap_err();
        assert_eq!(format!("{got:?}"), format!("{want:?}"), "{name}");
    }
}

#[test]
fn from_xml_repeated_sections_and_legacy_tree_urls_are_unsupported() {
    let tree = format!("<Tree>{SPEC}</Tree>");
    let cases = [
        (
            "repeated config",
            format!(
                r#"<PathOfBuilding2><Build level="5"/>{tree}<Config><ConfigSet/></Config><Config/></PathOfBuilding2>"#
            ),
            BuildError::Unsupported {
                feature: "repeated Config section",
            },
        ),
        (
            "repeated skills",
            format!(
                r#"<PathOfBuilding2><Build level="5"/>{tree}<Skills/><Skills/></PathOfBuilding2>"#
            ),
            BuildError::Unsupported {
                feature: "repeated Skills section",
            },
        ),
        (
            "active spec with an empty legacy URL",
            format!(
                r#"<PathOfBuilding2><Build level="5"/><Tree>{}</Tree></PathOfBuilding2>"#,
                SPEC.replace("/>", "><URL/></Spec>")
            ),
            BuildError::Unsupported {
                feature: "legacy tree URL",
            },
        ),
        (
            "inactive spec with only a legacy URL",
            format!(
                r#"<PathOfBuilding2><Build level="5"/><Tree activeSpec="2"><Spec><URL>https://x/AAAA</URL></Spec>{SPEC}</Tree></PathOfBuilding2>"#
            ),
            BuildError::Unsupported {
                feature: "legacy tree URL",
            },
        ),
    ];
    for (name, xml, want) in cases {
        let got = read(&xml).unwrap_err();
        assert_eq!(format!("{got:?}"), format!("{want:?}"), "{name}");
    }
}

/// The level read from `attributes` on the `Build` element.
fn level(attributes: &str) -> Result<u8, BuildError> {
    let xml =
        format!(r#"<PathOfBuilding2><Build {attributes}/><Tree>{SPEC}</Tree></PathOfBuilding2>"#);
    read(&xml).map(|build| build.level.get())
}

#[test]
fn from_xml_level_is_clamped_and_defaulted_as_pob_does() {
    let cases = [
        ("missing", "", 1),
        ("blank", r#"level="""#, 1),
        ("lowest", r#"level="1""#, 1),
        ("highest", r#"level="100""#, 100),
        ("zero clamps up", r#"level="0""#, 1),
        ("negative clamps up", r#"level="-7""#, 1),
        ("above 100 clamps down", r#"level="101""#, 100),
        ("fraction above 100 clamps down", r#"level="250.5""#, 100),
        ("signed", r#"level="+5""#, 5),
        ("padded", "level=\" 7\t\"", 7),
        ("float form", r#"level="5e1""#, 50),
        ("not a number", r#"level="abc""#, 1),
        ("trailing junk", r#"level="12abc""#, 1),
        ("hex", r#"level="0x10""#, 16),
        ("hex float", r#"level="0x1p4""#, 16),
        ("infinity clamps down", r#"level="inf""#, 100),
        ("negative infinity clamps up", r#"level="-infinity""#, 1),
        (
            "manual mode",
            r#"level="9" characterLevelAutoMode="false""#,
            9,
        ),
    ];
    for (name, attributes, want) in cases {
        assert_eq!(level(attributes).unwrap(), want, "{name}");
    }
}

#[test]
fn from_xml_level_not_modelled_is_an_error() {
    // PoB2 keeps a fractional or NaN level; neither is modelled.
    for text in ["50.5", "nan", "0x1.8p0"] {
        let got = level(&format!(r#"level="{text}""#)).unwrap_err();
        assert!(
            matches!(
                got,
                BuildError::InvalidField {
                    element: "Build",
                    field: "level"
                }
            ),
            "{text}: {got:?}"
        );
    }
}

#[test]
fn from_xml_active_spec_is_clamped_to_the_last_spec() {
    let other = r#"<Spec treeVersion="0_5" classInternalId="2" ascendancyInternalId="" nodes=""/>"#;
    let class = |active: &str| {
        let tree = format!(r#"<Tree {active}>{SPEC}{other}</Tree>"#);
        read(&format!(
            r#"<PathOfBuilding2><Build level="5"/>{tree}</PathOfBuilding2>"#
        ))
        .map(|build| build.passive_spec.class)
    };
    assert_eq!(class("").unwrap(), ClassId(1));
    assert_eq!(class(r#"activeSpec="""#).unwrap(), ClassId(1));
    assert_eq!(class(r#"activeSpec="2""#).unwrap(), ClassId(2));
    assert_eq!(class(r#"activeSpec="9""#).unwrap(), ClassId(2));
    assert_eq!(class(r#"activeSpec="2.5""#).unwrap(), ClassId(2));
    assert_eq!(class(r#"activeSpec="abc""#).unwrap(), ClassId(1));
    assert_eq!(class(r#"activeSpec="0x2""#).unwrap(), ClassId(2));
    assert_eq!(class(r#"activeSpec="inf""#).unwrap(), ClassId(2));
    for active in ["0", "-1", "1.5", "-inf", "nan"] {
        let got = class(&format!(r#"activeSpec="{active}""#)).unwrap_err();
        assert!(
            matches!(
                got,
                BuildError::InvalidField {
                    element: "Tree",
                    field: "activeSpec"
                }
            ),
            "{active}: {got:?}"
        );
    }
}

/// The result of a tree whose active third spec is `SPEC`, after the two given inactive specs.
fn with_inactive(first: &str, second: &str) -> Result<Build, BuildError> {
    read(&format!(
        r#"<PathOfBuilding2><Build level="5"/><Tree activeSpec="3">{first}{second}{SPEC}</Tree></PathOfBuilding2>"#
    ))
}

#[test]
fn from_xml_inactive_spec_on_a_known_version_is_skipped() {
    let build = with_inactive(
        r#"<Spec treeVersion="0_1" nodes="x"><WeaponSet9/><Sockets><Socket/></Sockets></Spec>"#,
        r#"<Spec><Overrides>text<AttributeOverride/></Overrides></Spec>"#,
    )
    .unwrap();
    assert_eq!(build.passive_spec.nodes, [1, 2].map(NodeId));
}

#[test]
fn from_xml_lists_the_class_ids_pob_selects_for_inactive_specs() {
    let inactive = [
        r#"<Spec treeVersion="0_1" nodes="" classId="1" ascendClassId="0"/>"#,
        r#"<Spec nodes="" classInternalId="0x7" classId="1" ascendancyInternalId="Witch1"/>"#,
        r#"<Spec nodes="" classId="abc" ascendancyInternalId=""/>"#,
        r#"<Spec nodes="" classId="-1" ascendancyInternalId=""/>"#,
        r#"<Spec nodes="" classInternalId="1"/>"#,
        r#"<Spec classInternalId="1" ascendancyInternalId=""/>"#,
        r#"<Spec treeVersion="0_2" nodes="" classId="-0" ascendancyInternalId=""/>"#,
    ]
    .concat();
    let build = read(&format!(
        r#"<PathOfBuilding2><Build level="5"/><Tree activeSpec="8">{inactive}{SPEC}</Tree></PathOfBuilding2>"#
    ))
    .unwrap();
    let got: Vec<_> = build
        .inactive_spec_classes
        .iter()
        .map(|c| {
            (
                c.tree_version.as_str(),
                c.class_internal_id,
                c.class_fallback,
                c.ascendancy_internal_id.as_deref(),
                c.ascendancy_fallback,
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (
                "0_1",
                None,
                LegacyId::Number(6.0),
                None,
                LegacyId::Number(0.0)
            ),
            (
                "0_1",
                Some(7.0),
                LegacyId::Number(1.0),
                Some("Witch1"),
                LegacyId::Absent
            ),
            (
                "0_1",
                None,
                LegacyId::Unreadable,
                None,
                LegacyId::Number(0.0)
            ),
            (
                "0_2",
                None,
                LegacyId::Number(2.0),
                None,
                LegacyId::Number(0.0)
            ),
        ]
    );
}

#[test]
fn from_xml_inactive_spec_overrides_that_abort_pob_are_errors() {
    let cases = [
        (
            "override list missing",
            r#"<Spec nodes="" classId="1" ascendClassId="0"><Overrides><AttributeOverride strNodes="" dexNodes=""/></Overrides></Spec>"#,
            BuildError::MissingField {
                element: "AttributeOverride",
                field: "intNodes",
            },
        ),
        (
            "text among overrides",
            r#"<Spec nodes="1" classInternalId="1" ascendancyInternalId=""><Overrides>x</Overrides></Spec>"#,
            BuildError::InvalidField {
                element: "Overrides",
                field: "text",
            },
        ),
    ];
    for (name, inactive, want) in cases {
        let got = with_inactive(inactive, "<Spec/>").unwrap_err();
        assert_eq!(format!("{got:?}"), format!("{want:?}"), "{name}");
    }
}

#[test]
fn from_xml_reads_active_spec_ascendancy_and_weapon_sets() {
    let second = r#"<Spec treeVersion="0_5" classInternalId="3" ascendancyInternalId="Witch1" nodes="7,8,9">
        <WeaponSet1 nodes="7"/><WeaponSet2 nodes="8"/><WeaponSet3 nodes="9"/>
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
        (NodeId(9), WeaponSet::Third),
    ]
    .into();
    assert_eq!(spec.weapon_sets, sets);
    assert_eq!(
        spec.attribute_overrides,
        BTreeMap::from([(NodeId(7), Attribute::Intelligence)])
    );
}

#[test]
fn from_xml_variant_override_beside_attribute_override_reads_both() {
    let children = r#"<Overrides><VariantOverride nodeId="42416" effectId="41875"/>
        <AttributeOverride strNodes="5" dexNodes="" intNodes=""/></Overrides>"#;
    let spec = with_tree(&spec("", children), "").unwrap().passive_spec;
    assert_eq!(spec.variant_overrides, [variant(42416, 41875)]);
    assert_eq!(
        spec.attribute_overrides,
        BTreeMap::from([(NodeId(5), Attribute::Strength)])
    );
}

fn variant(node: u32, effect: u32) -> VariantOverride {
    VariantOverride {
        node: NodeId(node),
        effect: EffectId(effect),
    }
}

/// The variant overrides read from a spec with the given `Overrides` children.
fn variant_overrides(children: &str) -> Vec<VariantOverride> {
    with_tree(&spec("", children), "")
        .unwrap()
        .passive_spec
        .variant_overrides
}

#[test]
fn from_xml_variant_overrides_keep_document_order_and_repeats_across_elements() {
    let children = r#"<Overrides><VariantOverride nodeId="635" effectId="20051"/>
        <VariantOverride nodeId="42416" effectId="41875"/></Overrides>
        <Overrides><VariantOverride nodeId="635" effectId="19007"/>
        <VariantOverride nodeId="635" effectId="20051"/></Overrides>"#;
    let want = [
        variant(635, 20051),
        variant(42416, 41875),
        variant(635, 19007),
        variant(635, 20051),
    ];
    assert_eq!(variant_overrides(children), want);
}

#[test]
fn from_xml_variant_override_ids_are_read_with_lua_tonumber() {
    let kept = [
        r#"nodeId="42416.0" effectId="41875""#,
        r#"nodeId=" 42416 " effectId="41875""#,
        r#"nodeId="42416" effectId="4.1875e4""#,
    ];
    for attributes in kept {
        let children = format!("<Overrides><VariantOverride {attributes}/></Overrides>");
        assert_eq!(
            variant_overrides(&children),
            [variant(42416, 41875)],
            "{attributes}"
        );
    }
    let dropped = [
        r#"nodeId="abc" effectId="41875""#,
        r#"nodeId="-1" effectId="41875""#,
        r#"nodeId="4294967296" effectId="41875""#,
        r#"nodeId="42416.5" effectId="41875""#,
        r#"effectId="41875""#,
        r#"nodeId="42416" effectId="abc""#,
        r#"nodeId="42416" effectId="-1""#,
        r#"nodeId="42416" effectId="4294967296""#,
        r#"nodeId="42416""#,
    ];
    for attributes in dropped {
        let children = format!(
            r#"<Overrides><VariantOverride {attributes}/><VariantOverride nodeId="4294967295" effectId="0"/></Overrides>"#
        );
        assert_eq!(
            variant_overrides(&children),
            [variant(u32::MAX, 0)],
            "{attributes}"
        );
    }
}

#[test]
fn from_xml_variant_overrides_are_reserved_against_the_budget() {
    let n = 1000;
    let build = |node: &str| {
        let overrides = format!(r#"<VariantOverride nodeId="{node}" effectId="2"/>"#).repeat(n);
        let specs = spec("", &format!("<Overrides>{overrides}</Overrides>"));
        format!(r#"<PathOfBuilding2><Build level="50"/><Tree>{specs}</Tree></PathOfBuilding2>"#)
    };
    let (valid, invalid) = (build("1"), build("x"));
    let used = |xml: &str| {
        let budget = &mut RequestBudget::default();
        Build::from_xml(xml.as_bytes(), &Limits::default(), budget).unwrap();
        budget.used(Counter::Memory)
    };
    let (kept, dropped) = (used(&valid), used(&invalid));
    let entries = u64::try_from(n * size_of::<VariantOverride>()).unwrap();
    assert!(kept >= dropped + entries, "{kept} {dropped}");
    let budget = &mut RequestBudget::new(BudgetLimits::default().with(Counter::Memory, kept - 1));
    let err = Build::from_xml(valid.as_bytes(), &Limits::default(), budget).unwrap_err();
    let want = BudgetExceeded {
        stage: "import.model",
        counter: Counter::Memory,
    };
    assert!(
        matches!(err, BuildError::BudgetExceeded(got) if got == want),
        "{err:?}"
    );
}

#[test]
fn from_xml_spec_with_mastery_effects_reads_as_without() {
    let with = with_tree(&spec(r#"masteryEffects="{1,2},{3,4}""#, ""), "").unwrap();
    let without = with_tree(&spec("", ""), "").unwrap();
    assert_eq!(with.passive_spec, without.passive_spec);
}

#[test]
fn from_xml_node_lists_take_every_digit_run_as_pob_does() {
    let children = r#"<WeaponSet1x nodes="3 4 5"/><WeaponSetX nodes="4"/><WeaponSet0 nodes="5"/>
        <Overrides><AttributeOverride strNodes="5;6" dexNodes="" intNodes=""/></Overrides>"#;
    let specs = format!(
        r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="a1,,02 3;x4,">{children}</Spec>"#
    );
    let spec = with_tree(&specs, "").unwrap().passive_spec;
    assert_eq!(spec.nodes, [1, 2, 3, 4].map(NodeId));
    assert_eq!(
        spec.weapon_sets,
        BTreeMap::from([(NodeId(3), WeaponSet::First)])
    );
    let overrides = [5, 6].map(|id| (NodeId(id), Attribute::Strength));
    assert_eq!(spec.attribute_overrides, BTreeMap::from(overrides));
}

#[test]
fn from_xml_first_build_wins_and_sections_are_read() {
    let build = read(&format!(
        r#"<PathOfBuilding2><Build level="7"/><Build level="8"/><Tree>{SPEC}</Tree>
        <Config><ConfigSet id="1"><Input name="a" number="2"/></ConfigSet></Config>
        <Items id="a"/><Skills><Skill enabled="true"/></Skills></PathOfBuilding2>"#
    ))
    .unwrap();
    assert_eq!(build.level.get(), 7);
    assert_eq!(
        build.config.inputs.get("a"),
        Some(&ConfigValue::Number(2.0))
    );
    let items = build.items.unwrap();
    assert_eq!(items.attributes, [("id".to_owned(), "a".to_owned())]);
    assert_eq!(build.skills.groups.len(), 1);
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
        "config set with no id",
        r#"<Config><ConfigSet/></Config>"#,
        BuildError::MissingField {
            element: "ConfigSet",
            field: "id",
        },
    ),
    (
        "config set id Lua reads as nil",
        r#"<Config><ConfigSet id="one"/></Config>"#,
        BuildError::InvalidField {
            element: "ConfigSet",
            field: "id",
        },
    ),
    (
        "NaN config set id",
        r#"<Config><ConfigSet id="nan"/></Config>"#,
        BuildError::InvalidField {
            element: "ConfigSet",
            field: "id",
        },
    ),
    (
        "entry outside a config set",
        r#"<Config><Input name="a" number="1"/></Config>"#,
        BuildError::Unsupported {
            feature: "config outside a config set",
        },
    ),
    (
        "entry after a config set",
        r#"<Config><ConfigSet id="1"/><Input name="a" number="1"/></Config>"#,
        BuildError::Unsupported {
            feature: "config outside a config set",
        },
    ),
    (
        "unknown element in config",
        r#"<Config><ConfigSet id="1"/><Other/></Config>"#,
        BuildError::Unsupported {
            feature: "config outside a config set",
        },
    ),
    (
        "text in config",
        r#"<Config>x<ConfigSet id="1"/></Config>"#,
        BuildError::Unsupported {
            feature: "config outside a config set",
        },
    ),
    (
        "element inside a block",
        r#"<Config><ConfigSet id="1"><CustomModifierBlock><b>x</b></CustomModifierBlock></ConfigSet></Config>"#,
        BuildError::InvalidField {
            element: "CustomModifierBlock",
            field: "text",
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
fn from_xml_config_entries_are_read_leniently_as_pob_does() {
    let config = with_config(
        r#"<Config><ConfigSet id="1">
        <Input number="1"/><Input name="noValue"/><Placeholder name="noValue"/>
        <Input name="flag" boolean="yes"/><Input name="on" boolean="true"/>
        <Input name="gone" number="3"/><Input name="gone" number=" "/>
        <Placeholder name="p" number="4"/><Placeholder name="p" number=""/>
        <Input name="padded" number=" 2.5 "/>
        <Input name="hex" number="0x10"/><Placeholder name="hexp" number="-0x1p1"/>
        <Input name="huge" number="inf"/><Input name="text" number="3"/><Input name="text" number="3x"/>
        <Input name="shared" number="1"/><Placeholder name="shared" string="later"/>
        <CustomModifierBlock title="A" enabled="no">x</CustomModifierBlock>
        <CustomModifierBlock title="B">y</CustomModifierBlock>
        </ConfigSet></Config>"#,
    )
    .unwrap()
    .config;
    let inputs = BTreeMap::from([
        ("flag".to_owned(), ConfigValue::Boolean(false)),
        ("on".to_owned(), ConfigValue::Boolean(true)),
        ("padded".to_owned(), ConfigValue::Number(2.5)),
        ("hex".to_owned(), ConfigValue::Number(16.0)),
        ("huge".to_owned(), ConfigValue::Number(f64::INFINITY)),
        ("shared".to_owned(), ConfigValue::Text("later".to_owned())),
    ]);
    assert_eq!(config.inputs, inputs);
    assert_eq!(
        config.placeholders,
        BTreeMap::from([("hexp".to_owned(), -2.0)])
    );
    let blocks: Vec<_> = config
        .custom_mods
        .iter()
        .map(|b| (b.title.as_str(), b.enabled))
        .collect();
    assert_eq!(blocks, [("A", false), ("B", true)]);
}

#[test]
fn from_xml_active_config_set_falls_back_to_the_first_set() {
    let active = |config: &str| {
        let inputs = with_config(config).unwrap().config.inputs;
        inputs.get("a").cloned()
    };
    let sets = r#"<ConfigSet id="0x3"><Input name="a" number="3"/></ConfigSet>
        <ConfigSet id="1"><Input name="a" number="1"/></ConfigSet>
        <ConfigSet id="1"><Input name="a" number="10"/></ConfigSet>"#;
    let cases = [
        ("named set", r#"activeConfigSet="1.0""#, 10.0),
        ("missing names set 1", "", 10.0),
        ("absent set falls back", r#"activeConfigSet="2""#, 3.0),
        ("hex name", r#"activeConfigSet="0x1""#, 10.0),
        ("unreadable name is set 1", r#"activeConfigSet="abc""#, 10.0),
        ("set with a hex id", r#"activeConfigSet="3""#, 3.0),
    ];
    for (name, attributes, want) in cases {
        let got = active(&format!("<Config {attributes}>{sets}</Config>"));
        assert_eq!(got, Some(ConfigValue::Number(want)), "{name}");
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
fn from_xml_custom_mod_failures_apply_only_when_pob_builds_the_block() {
    let sets = |first: &str, second: &str| {
        format!(
            r#"<Config activeConfigSet="2"><ConfigSet id="1">{first}</ConfigSet><ConfigSet id="2">{second}</ConfigSet></Config>"#
        )
    };
    let table = "<CustomModifierBlock><b>x</b></CustomModifierBlock>";
    let number = r#"<Input name="customMods" number="5"/>"#;
    let cases = [
        ("table block in an inactive set", sets(table, "")),
        (
            "disabled table block",
            sets(
                "",
                r#"<CustomModifierBlock enabled="false"><b>x</b></CustomModifierBlock>"#,
            ),
        ),
        (
            "empty table block",
            sets("", "<CustomModifierBlock><b/></CustomModifierBlock>"),
        ),
        ("numeric legacy mods in an inactive set", sets(number, "")),
        (
            "numeric legacy mods beside a non-blank block",
            sets(
                "",
                &format!("{number}<CustomModifierBlock>a</CustomModifierBlock>"),
            ),
        ),
        (
            "legacy mods beside a lone table block",
            sets(
                "",
                &format!(
                    "{number}<CustomModifierBlock enabled=\"false\"><b/></CustomModifierBlock>"
                ),
            ),
        ),
    ];
    for (name, config) in cases {
        let build = with_config(&config);
        assert!(build.is_ok(), "{name}: {build:?}");
        let inputs = build.unwrap().config.inputs;
        assert!(!inputs.contains_key("customMods"), "{name}");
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

#[test]
fn from_xml_party_buffs_are_imported_only_by_a_known_name_with_text() {
    let party = |inner: &str| {
        with_tree(&spec("", ""), &format!("<Party>{inner}</Party>"))
            .unwrap()
            .party_buffs
    };
    assert!(party(r#"<ImportedBuffs name="Aura">Aura</ImportedBuffs>"#));
    assert!(party(
        r#"<ImportedBuffs name="Curse"/><ImportedBuffs name="EnemyMods">x</ImportedBuffs>"#
    ));
    assert!(!party(r#"<ImportedBuffs name="EnemyMods"/>"#));
    assert!(!party(r#"<ImportedBuffs name="Unknown">x</ImportedBuffs>"#));
    assert!(!party("<ImportedBuffs>x</ImportedBuffs>"));
    assert!(!with_tree(&spec("", ""), "").unwrap().party_buffs);
}

#[test]
fn from_xml_keeps_each_socket_with_a_positive_item_id_in_document_order() {
    let sockets = concat!(
        r#"<Sockets><Socket nodeId="7" itemId="2"/><Socket nodeId="x" itemId="3"/>"#,
        r#"<Socket nodeId="8" itemId="0"/><Socket nodeId="9" itemId="-1"/></Sockets>"#,
        r#"<Sockets><Socket nodeId="0x7" itemId="4"/><Other/></Sockets>"#,
    );
    let build = read(&format!(
        r#"<PathOfBuilding2><Build level="5"/><Tree activeSpec="1">{}</Tree></PathOfBuilding2>"#,
        spec("", sockets)
    ))
    .unwrap();
    let jewels = [(7, 2), (7, 4)].map(|(node, item)| SocketedJewel {
        node: NodeId(node),
        item,
    });
    assert_eq!(build.passive_spec.jewels, jewels);
}
