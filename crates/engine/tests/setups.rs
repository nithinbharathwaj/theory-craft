//! `setup::resolve_with` and `Setups` on hand-built socket groups and a tree fixture.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::fs;
use std::path::Path;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_engine::CalcError;
use tc_engine::setup::{Setup, SetupKey, SetupOverride, Setups, SkillSetup, resolve, resolve_with};

use common::{DATA, WITCH, Xml};

/// A level-1 Witch on weapon set 1 with the `<Skill>` elements `groups`, main group 1.
fn witch(groups: &str) -> Build {
    witch_with_nodes("", groups)
}

/// [`witch`] with the saved tree nodes `nodes`.
fn witch_with_nodes(nodes: &str, groups: &str) -> Build {
    let rest = format!(
        r#"<Skills><SkillSet id="1">{groups}</SkillSet></Skills><Items activeItemSet="1"><ItemSet id="1"/></Items>"#
    );
    let spec = format!(r#"{WITCH} nodes="{nodes}""#);
    Xml {
        spec: &spec,
        rest: &rest,
        ..Xml::default()
    }
    .build()
}

/// Fireball in Body Armour; Controlled Destruction and Fortifying Cry in a group barred from
/// weapon set 1.
fn two_groups() -> Build {
    witch(concat!(
        r#"<Skill slot="Body Armour"><Gem skillId="FireballPlayer"/></Skill>"#,
        r#"<Skill set1="false"><Gem skillId="SupportControlledDestructionPlayer"/>"#,
        r#"<Gem skillId="FortifyingCryPlayer"/></Skill>"#,
    ))
}

/// A fixture whose tree grants Virtuous Barrier from an allocated node.
fn granted_barrier() -> Build {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/crosscheck/golden/L4/tree-variant-option-stats-mercenary-l50");
    let xml = fs::read(dir.join("build.xml")).unwrap();
    Build::from_xml(&xml, &Limits::default(), &mut RequestBudget::default()).unwrap()
}

fn main_setup(build: &Build) -> Setup<'static> {
    resolve(build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap()
}

fn overridden(main_group: Option<f64>, weapon_set: Option<f64>) -> SetupOverride {
    let mut setup_override = SetupOverride::default();
    setup_override.main_group = main_group;
    setup_override.weapon_set = weapon_set;
    setup_override
}

fn with(build: &Build, setup_override: &SetupOverride) -> Setup<'static> {
    let base = main_setup(build);
    let mut budget = RequestBudget::default();
    resolve_with(
        &base,
        build,
        &DATA,
        DATA.oracle(),
        setup_override,
        &mut budget,
    )
    .unwrap()
}

/// The main group, the weapon set and the main skill's id.
fn main_of(skills: &SkillSetup<'_>) -> (f64, f64, Option<String>) {
    let skill = skills
        .main_skill()
        .map(|effect| effect.skill.id.to_string());
    (skills.main_socket_group(), skills.weapon_set(), skill)
}

fn node_ids(setup: &Setup<'_>) -> Vec<u32> {
    setup
        .allocated()
        .iter()
        .map(|allocated| allocated.node.id.get())
        .collect()
}

fn fill(setups: &Setups<'static>, build: &Build, key: SetupKey) -> Result<(), CalcError> {
    let mut budget = RequestBudget::default();
    setups
        .fill(key, build, &DATA, DATA.oracle(), &mut budget)
        .map(|_| ())
}

#[test]
fn group_override_is_the_group_from_1_in_its_weapon_set() {
    let setup = main_setup(&two_groups());
    let skills = setup.skills();
    let first = Some(overridden(Some(1.0), Some(1.0)));
    let second = Some(overridden(Some(2.0), Some(2.0)));
    assert_eq!(skills.group_override(0), first);
    assert_eq!(skills.group_override(1), second);
    assert_eq!(skills.group_override(2), None);
}

#[test]
fn resolve_with_main_group_override_takes_its_group_weapon_set() {
    let setup = with(&two_groups(), &overridden(Some(2.0), None));
    let want = (2.0, 2.0, Some("FortifyingCryPlayer".into()));
    assert_eq!(main_of(setup.skills()), want);
}

#[test]
fn resolve_with_main_group_override_is_clamped_to_the_groups() {
    let setup = with(&two_groups(), &overridden(Some(9.0), None));
    let want = (2.0, 2.0, Some("FortifyingCryPlayer".into()));
    assert_eq!(main_of(setup.skills()), want);
}

#[test]
fn resolve_with_weapon_set_override_keeps_the_builds_main_group() {
    let setup = with(&two_groups(), &overridden(None, Some(3.0)));
    let want = (1.0, 3.0, Some("FireballPlayer".into()));
    assert_eq!(main_of(setup.skills()), want);
}

#[test]
fn resolve_with_keeps_the_tree_and_regrants_its_skill_groups() {
    let build = granted_barrier();
    let base = main_setup(&build);
    let granted = base
        .skills()
        .groups()
        .iter()
        .position(|group| group.source.is_some())
        .unwrap();
    let group_override = base.skills().group_override(granted).unwrap();
    let mut budget = RequestBudget::default();
    let setup = resolve_with(
        &base,
        &build,
        &DATA,
        DATA.oracle(),
        &group_override,
        &mut budget,
    )
    .unwrap();
    assert!(!node_ids(&base).is_empty());
    assert_eq!(node_ids(&setup), node_ids(&base));
    assert_eq!(setup.pruned(), base.pruned());
    assert_eq!(setup.class().id, base.class().id);
    assert_eq!(setup.skills().groups().len(), base.skills().groups().len());
    let main = setup.skills().main_skill().map(|effect| &*effect.skill.id);
    assert_eq!(main, Some("VirtuousBarrierPlayer"));
}

#[test]
fn resolve_with_grants_from_the_allocated_nodes_not_the_saved_ones() {
    let build = witch_with_nodes("11641", r#"<Skill><Gem skillId="FireballPlayer"/></Skill>"#);
    let base = main_setup(&build);
    let saved: Vec<u32> = base.saved().iter().map(|node| node.node.id.get()).collect();
    assert_eq!(saved, [11641]);
    assert_eq!(base.pruned(), [11641]);
    assert!(!node_ids(&base).contains(&11641));
    let setup = with(&build, &SetupOverride::default());
    let sources = |setup: &Setup<'_>| -> Vec<Option<String>> {
        let groups = setup.skills().groups().iter();
        groups
            .map(|group| group.source.as_deref().map(Into::into))
            .collect()
    };
    assert_eq!(sources(&setup), sources(&base));
    assert!(!sources(&setup).contains(&Some("Tree:11641".into())));
}

#[test]
fn setups_group_key_resolves_its_group_as_main_and_keeps_main() {
    let build = two_groups();
    let setups = Setups::new(main_setup(&build), &mut RequestBudget::default()).unwrap();
    fill(&setups, &build, SetupKey::Group(1)).unwrap();
    let group = setups.get(SetupKey::Group(1)).unwrap();
    let want = (2.0, 2.0, Some("FortifyingCryPlayer".into()));
    assert_eq!(main_of(group.skills()), want);
    let main = setups.get(SetupKey::Main).unwrap();
    let want = (1.0, 1.0, Some("FireballPlayer".into()));
    assert_eq!(main_of(main.skills()), want);
}

#[test]
fn setups_fill_resolves_a_key_once() {
    let build = two_groups();
    let setups = Setups::new(main_setup(&build), &mut RequestBudget::default()).unwrap();
    let key = SetupKey::Group(0);
    let mut budget = RequestBudget::default();
    let first: *const Setup<'_> = setups
        .fill(key, &build, &DATA, DATA.oracle(), &mut budget)
        .unwrap();
    let mut again = RequestBudget::default();
    let second = setups
        .fill(key, &build, &DATA, DATA.oracle(), &mut again)
        .unwrap();
    assert!(std::ptr::eq(first, second));
    let fresh = RequestBudget::default();
    for counter in [Counter::Iterations, Counter::Memory] {
        assert_eq!(again.remaining(counter), fresh.remaining(counter));
    }
}

#[test]
fn setups_group_key_is_missing_until_filled_and_beyond_the_groups() {
    let build = two_groups();
    let setups = Setups::new(main_setup(&build), &mut RequestBudget::default()).unwrap();
    let key = SetupKey::Group(1);
    assert!(matches!(setups.get(key), Err(CalcError::NoSetup { key: got }) if got == key));
    let beyond = SetupKey::Group(2);
    assert!(matches!(
        fill(&setups, &build, beyond),
        Err(CalcError::NoSetup { key: got }) if got == beyond
    ));
    assert!(matches!(setups.get(beyond), Err(CalcError::NoSetup { .. })));
}

#[test]
fn setups_can_be_shared_by_stages() {
    fn shared<T: Send + Sync>() {}
    shared::<Setups<'static>>();
}
