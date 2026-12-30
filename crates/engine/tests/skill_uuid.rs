//! `SkillUuid` on hand-built socket groups.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_build::Build;
use tc_core::RequestBudget;
use tc_engine::setup::{
    SetupKey, SetupOverride, Setups, SkillSetup, SkillUuid, resolve, resolve_with,
};

use common::{DATA, WITCH, Xml};

/// A level-1 Witch on weapon set 1 with the `<Skill>` elements `groups`, main group 1.
fn witch(groups: &str) -> Build {
    let rest = format!(
        r#"<Skills><SkillSet id="1">{groups}</SkillSet></Skills><Items activeItemSet="1"><ItemSet id="1"/></Items>"#
    );
    let spec = format!(r#"{WITCH} nodes="""#);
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

/// The main setup of `build` and its setup with group `group` as the main group.
fn setups(build: &Build, group: u16) -> Setups<'static> {
    let mut budget = RequestBudget::default();
    let main = resolve(build, &DATA, DATA.oracle(), &mut budget).unwrap();
    let setups = Setups::new(main, &mut budget).unwrap();
    let key = SetupKey::Group(group);
    setups
        .fill(key, build, &DATA, DATA.oracle(), &mut budget)
        .unwrap();
    setups
}

/// The key of the active effect of skill `id` in `skills`.
fn uuid_of(skills: &SkillSetup<'_>, id: &str) -> String {
    let effect = skills
        .effects()
        .iter()
        .find(|effect| &*effect.skill.id == id)
        .unwrap();
    let mut budget = RequestBudget::default();
    SkillUuid::of_effect(skills, effect, &mut budget)
        .unwrap()
        .to_string()
}

#[test]
fn skill_uuid_names_skill_and_slot_without_spaces_and_the_gem_and_group_from_1() {
    let setups = setups(&two_groups(), 1);
    let main = setups.get(SetupKey::Main).unwrap().skills();
    assert_eq!(
        uuid_of(main, "FireballPlayer"),
        "Fireball_BODYARMOUR_1_1_WS1"
    );
    let group = setups.get(SetupKey::Group(1)).unwrap().skills();
    assert_eq!(
        uuid_of(group, "FortifyingCryPlayer"),
        "FortifyingCry_NO_SLOT_2_2_WS2"
    );
}

#[test]
fn skill_uuid_takes_the_groups_weapon_set_not_the_envs() {
    let build = two_groups();
    let mut budget = RequestBudget::default();
    let base = resolve(&build, &DATA, DATA.oracle(), &mut budget).unwrap();
    let mut setup_override = SetupOverride::default();
    setup_override.weapon_set = Some(3.0);
    let setup = resolve_with(
        &base,
        &build,
        &DATA,
        DATA.oracle(),
        &setup_override,
        &mut budget,
    )
    .unwrap();
    assert_eq!(setup.skills().weapon_set(), 3.0);
    assert_eq!(
        uuid_of(setup.skills(), "FireballPlayer"),
        "Fireball_BODYARMOUR_1_1_WS1"
    );
}

#[test]
fn skill_uuid_of_default_skill_has_no_slot_and_the_env_weapon_set() {
    let setups = setups(&witch(r#"<Skill set1="false"/>"#), 0);
    let skills = setups.get(SetupKey::Group(0)).unwrap().skills();
    assert!(skills.main_skill().is_none());
    let punch = DATA.skill("MeleeUnarmedPlayer").unwrap().unwrap();
    let uuid = SkillUuid::of_default(skills, &punch, &mut RequestBudget::default()).unwrap();
    assert_eq!(uuid.as_str(), "Punch_NO_SLOT_1_1_WS2");
}
