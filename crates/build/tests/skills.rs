//! The skills section of the build model: the active skill set, its socket groups and gems.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use tc_build::{Build, BuildError, Limits, RemovedKey, Skills};
use tc_core::RequestBudget;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A level 50 build with `build` as the `Build` element's attributes and the given `Skills`
/// section.
fn read(build: &str, skills: &str) -> Result<Build, BuildError> {
    let xml = format!(
        r#"<PathOfBuilding2><Build level="50" {build}/><Tree><Spec treeVersion="0_5"
        classInternalId="1" ascendancyInternalId="" nodes="1"/></Tree>{skills}</PathOfBuilding2>"#
    );
    Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
}

fn skills(section: &str) -> Skills {
    read("", section).unwrap().skills
}

/// The labels of the active set's groups.
fn labels(section: &str) -> Vec<String> {
    let skills = skills(section);
    skills
        .groups
        .iter()
        .map(|group| group.label.clone().unwrap_or_default())
        .collect()
}

#[test]
fn from_xml_reads_a_group_and_its_gem() {
    let skills = skills(
        r#"<Skills><SkillSet id="1"><Skill enabled="true" includeInFullDPS="true" label="L"
        mainActiveSkill="2" groupCount="3" set1="true" set2="false" slot="Weapon 1" source="Tree:635">
        <Gem gemId="Metadata/Arc" variantId="Arc" skillId="Ignored" nameSpec="Arc" level="20"
        quality="10" enabled="false" enableGlobal1="false" enableGlobal2="true" count="2"
        corrupted="true" corruptLevel="1" skillPart="3" skillStageCount="7" statSetIndex="9">
        <StatSetIndex grantedEffect="ArcPlayer" index="2"/>
        <StatSetIndex grantedEffect="Gone" index="1"/><StatSetIndex grantedEffect="Gone"/>
        </Gem></Skill></SkillSet></Skills>"#,
    );
    let [group] = skills.groups.as_slice() else {
        panic!("{skills:?}");
    };
    assert_eq!(group.label.as_deref(), Some("L"));
    assert!(group.enabled && group.include_in_full_dps);
    assert_eq!(
        (group.source.as_deref(), group.slot.as_deref()),
        (Some("Tree:635"), Some("Weapon 1"))
    );
    // set3 is absent and set2 is false, so PoB2 reads set3 as false.
    assert_eq!(group.weapon_sets, [Some(true), Some(false), Some(false)]);
    assert_eq!(
        (group.main_active_skill, group.group_count),
        (2.0, Some(3.0))
    );
    let [gem] = group.gems.as_slice() else {
        panic!("{group:?}");
    };
    assert_eq!(
        (
            gem.gem_id.as_deref(),
            gem.variant_id.as_deref(),
            gem.skill_id.as_deref()
        ),
        (Some("Metadata/Arc"), Some("Arc"), None)
    );
    assert_eq!(
        (
            gem.level,
            gem.quality,
            gem.count,
            gem.corrupt_level,
            gem.skill_part,
            gem.skill_stage_count
        ),
        (Some(20.0), Some(10.0), 2.0, 1.0, Some(3.0), Some(7.0))
    );
    assert!(!gem.enabled && gem.corrupted);
    assert_eq!(gem.enable_global, [false, true]);
    assert_eq!(
        gem.stat_sets,
        BTreeMap::from([("ArcPlayer".to_owned(), 2.0)])
    );
}

#[test]
fn from_xml_defaults_absent_group_and_gem_attributes_as_pob_does() {
    let skills = skills(
        r#"<Skills><SkillSet id="1"><Skill active="true" skillPart="4"><Gem skillId="ArcPlayer"/>
        <Gem/></Skill></SkillSet></Skills>"#,
    );
    let group = &skills.groups[0];
    assert!(group.enabled && !group.include_in_full_dps && group.label.is_none());
    assert_eq!(group.weapon_sets, [None, None, None]);
    assert_eq!((group.main_active_skill, group.group_count), (1.0, None));
    let [first, second] = group.gems.as_slice() else {
        panic!("{group:?}");
    };
    assert_eq!(first.skill_id.as_deref(), Some("ArcPlayer"));
    assert_eq!(first.skill_part, Some(4.0));
    assert_eq!(second.skill_part, None);
    assert_eq!(first.skill_stage_count, None);
    assert!(first.enabled && first.enable_global == [true, false] && !first.corrupted);
    assert_eq!(
        (first.level, first.quality, first.count, first.corrupt_level),
        (None, None, 1.0, 0.0)
    );
    assert_eq!(first.name_spec, "");
}

#[test]
fn from_xml_reads_the_active_skill_set() {
    let sets = r#"<SkillSet id="1"><Skill label="a"/></SkillSet>
        <SkillSet id="2"><Skill label="b"/></SkillSet>"#;
    let section = |active: &str| format!(r#"<Skills activeSkillSet="{active}">{sets}</Skills>"#);
    assert_eq!(labels(&section("2")), ["b"]);
    assert_eq!(labels(&section("2.0")), ["b"]);
    // An unknown set falls back to the first loaded.
    assert_eq!(labels(&section("7")), ["a"]);
    assert_eq!(
        labels(&format!(
            "<Skills>{}</Skills>",
            sets.replace("id=\"1\"", "id=\"3\"")
        )),
        ["a"]
    );
    // A repeated id replaces the earlier set.
    let repeated = r#"<Skills><SkillSet id="1"><Skill label="a"/></SkillSet>
        <SkillSet id="1"><Skill label="c"/></SkillSet></Skills>"#;
    assert_eq!(labels(repeated), ["c"]);
    assert!(skills("").groups.is_empty());
    assert!(skills("<Skills/>").groups.is_empty());
}

#[test]
fn from_xml_reads_skills_outside_sets_into_set_1() {
    let section = r#"<Skills><Skill label="a"/><SkillSet id="1"><Skill label="b"/></SkillSet>
        <Skill label="c"/></Skills>"#;
    // The set element replaces set 1, and a later loose skill joins it.
    assert_eq!(labels(section), ["b", "c"]);
    let after = r#"<Skills><SkillSet id="2"/><Skill label="a"/></Skills>"#;
    assert!(matches!(
        read("", after),
        Err(BuildError::Unsupported {
            feature: "skill outside a skill set, after the sets"
        })
    ));
    let unnumbered = r#"<Skills><SkillSet id="x"/></Skills>"#;
    assert!(matches!(
        read("", unnumbered),
        Err(BuildError::Unsupported {
            feature: "skill set without a number id"
        })
    ));
}

#[test]
fn from_xml_keeps_removed_groups_by_key() {
    let skills = skills(
        r#"<Skills><SkillSet id="1"><Skill label="kept"/>
        <Skill removed="true" removedSource="Tree:1" removedSkillId="ArcPlayer" label="old"/>
        <Skill removed="true" removedSource="Tree:1" removedSkillId="ArcPlayer" label="new"/>
        </SkillSet></Skills>"#,
    );
    assert_eq!(skills.groups.len(), 1);
    let key = RemovedKey {
        source: "Tree:1".to_owned(),
        slot: String::new(),
        skill_id: "ArcPlayer".to_owned(),
    };
    assert_eq!(skills.removed.len(), 1);
    assert_eq!(skills.removed[&key].label.as_deref(), Some("new"));
}

#[test]
fn from_xml_reads_the_main_socket_group() {
    let main = |attributes| read(attributes, "").unwrap().main_socket_group;
    assert_eq!(main(""), 1.0);
    assert_eq!(main(r#"mainSocketGroup="3""#), 3.0);
    assert_eq!(main(r#"mainSocketGroup="3" mainSkillIndex="2""#), 2.0);
    assert_eq!(main(r#"mainSocketGroup="x""#), 1.0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn from_xml_reads_the_committed_dual_wield_skills() {
    let path = format!(
        "{}/../../tests/crosscheck/golden/L4/proj-dual-wield-warrior-l50/build.xml",
        env!("CARGO_MANIFEST_DIR")
    );
    let xml = std::fs::read(path).unwrap();
    let build = Build::from_xml(&xml, &Limits::default(), &mut RequestBudget::default()).unwrap();
    let sources: Vec<_> = build
        .skills
        .groups
        .iter()
        .map(|group| (group.source.as_deref(), group.weapon_sets))
        .collect();
    assert_eq!(
        sources,
        [
            (None, [Some(true); 3]),
            (
                Some("Default Attack"),
                [Some(true), Some(false), Some(false)]
            ),
        ]
    );
    let gem = &build.skills.groups[1].gems[0];
    assert_eq!(
        (gem.gem_id.as_deref(), gem.level),
        (
            Some("Metadata/Items/Gem/SkillGemPlayerDefaultMaceMace"),
            Some(12.0)
        )
    );
}
