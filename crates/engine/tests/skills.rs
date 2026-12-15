//! Skill setup: gem resolution and level validation, the main socket group and the weapon set
//! it implies.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_build::Build;
use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_engine::CalcError;
use tc_engine::setup::{GemInstance, Setup, resolve};

use common::{DATA, WITCH, Xml};

/// The setup of `build` on the committed data.
fn setup(build: &Build) -> Setup<'static> {
    resolve(build, &DATA, &mut RequestBudget::default()).unwrap()
}

/// A level-1 Witch with the `<Skills>` children `skills` and `mainSocketGroup` `main`, plus
/// `rest`.
fn witch(skills: &str, main: &str, rest: &str) -> Build {
    let rest = format!(r#"<Skills><SkillSet id="1">{skills}</SkillSet></Skills>{rest}"#);
    let spec = format!(r#"{WITCH} nodes="""#);
    let mut build = Xml {
        spec: &spec,
        rest: &rest,
        ..Xml::default()
    }
    .build();
    build.main_socket_group = main.parse().unwrap();
    build
}

/// The first gem of the first group of a Witch with that one gem.
fn gem(attributes: &str) -> (GemInstance<'static>, Vec<&'static str>) {
    let build = witch(&format!("<Skill><Gem {attributes}/></Skill>"), "1", "");
    let setup = setup(&build);
    let skills = setup.skills();
    (
        skills.groups()[0].gems[0].clone(),
        skills.unsupported().to_vec(),
    )
}

#[test]
fn skill_setup_gem_resolves_by_game_id_and_keeps_a_valid_level() {
    let (gem, unsupported) =
        gem(r#"gemId="Metadata/Items/Gem/SkillGemFireball" level="7" quality="20""#);
    assert_eq!(gem.gem.map(|gem| &*gem.name), Some("Fireball"));
    assert_eq!(gem.skill_id.as_deref(), Some("FireballPlayer"));
    assert_eq!(
        gem.skill.map(|skill| skill.id),
        Some("FireballPlayer".into())
    );
    assert_eq!((gem.level, gem.quality), (7.0, 20.0));
    assert!(unsupported.is_empty(), "{unsupported:?}");
}

#[test]
fn skill_setup_gem_without_game_id_resolves_by_skill_id() {
    let (gem, _) = gem(r#"skillId="FireballPlayer" level="3""#);
    assert_eq!(gem.gem.map(|gem| &*gem.name), Some("Fireball"));
    assert_eq!(gem.level, 3.0);
}

#[test]
fn skill_setup_gem_level_out_of_range_is_clamped_to_the_levels() {
    let fireball = r#"gemId="Metadata/Items/Gem/SkillGemFireball""#;
    let levels = DATA.skill("FireballPlayer").unwrap().unwrap().levels.len();
    let top = f64::from(u32::try_from(levels).unwrap());
    for (saved, want) in [("0", 1.0), ("-3", 1.0), ("99", top)] {
        let (gem, _) = gem(&format!(r#"{fireball} level="{saved}""#));
        assert_eq!(gem.level, want, "level {saved}");
    }
}

#[test]
fn skill_setup_gem_level_between_levels_takes_the_natural_maximum() {
    let (gem, _) = gem(r#"gemId="Metadata/Items/Gem/SkillGemFireball" level="2.5""#);
    assert_eq!(gem.level, 20.0);
}

#[test]
fn skill_setup_gem_level_missing_from_sparse_levels_takes_the_first_level() {
    let (gem, unsupported) =
        gem(r#"gemId="Metadata/Items/Gems/SkillGemCastOnMeleeKill" level="1""#);
    assert_eq!(gem.level, 8.0);
    assert!(unsupported.is_empty(), "{unsupported:?}");
}

#[test]
fn skill_setup_unknown_gem_resolves_to_nothing_and_reports_its_name() {
    let (unknown, unsupported) = gem(r#"gemId="Metadata/Items/Gem/NoSuchGem" nameSpec="Old Gem""#);
    assert!(unknown.gem.is_none() && unknown.skill.is_none() && unknown.skill_id.is_none());
    assert_eq!(unsupported, ["skills.gem_name"]);
    let (_, unsupported) = gem(r#"gemId="Metadata/Items/Gem/NoSuchGem""#);
    assert!(unsupported.is_empty(), "{unsupported:?}");
}

#[test]
fn skill_setup_main_group_is_clamped_to_the_groups() {
    let groups = r#"<Skill><Gem skillId="FireballPlayer"/></Skill><Skill><Gem skillId="ArcPlayer"/></Skill>"#;
    for (main, want, group) in [("2", 2.0, Some(1)), ("9", 2.0, Some(1)), ("0", 0.0, None)] {
        let build = witch(groups, main, "");
        let setup = setup(&build);
        let skills = setup.skills();
        assert_eq!(skills.main_socket_group(), want, "main {main}");
        let index = skills.main_group().map(|found| {
            let mut all = skills.groups().iter();
            all.position(|group| std::ptr::eq(group, found)).unwrap()
        });
        assert_eq!(index, group, "main {main}");
    }
}

#[test]
fn skill_setup_weapon_set_is_the_first_the_main_group_allows() {
    let items = r#"<Items activeItemSet="1"><ItemSet id="1"/></Items>"#;
    for (sets, want) in [
        ("", 1),
        (r#"set1="false""#, 2),
        (r#"set1="false" set2="false" set3="true""#, 3),
        (r#"set1="false" set2="false""#, 1),
        (r#"set1="false" set2="false" set3="false""#, 1),
    ] {
        let group = format!(r#"<Skill {sets}><Gem skillId="FireballPlayer"/></Skill>"#);
        let build = witch(&group, "1", items);
        assert_eq!(setup(&build).skills().weapon_set(), want, "{sets}");
    }
    let second = r#"<Items activeItemSet="1"><ItemSet id="1" useSecondWeaponSet="true"/></Items>"#;
    let build = witch(
        r#"<Skill set1="false"><Gem skillId="FireballPlayer"/></Skill>"#,
        "1",
        second,
    );
    assert_eq!(setup(&build).skills().weapon_set(), 2);
}

#[test]
fn skill_setup_items_are_reported_unsupported() {
    let build = witch(
        "",
        "1",
        r#"<Items activeItemSet="1"><ItemSet id="1"/></Items>"#,
    );
    assert_eq!(
        setup(&build).skills().unsupported(),
        ["skills.item_granted"]
    );
}

#[test]
fn skill_setup_charges_the_budget_for_groups_and_gems() {
    let build = witch(r#"<Skill><Gem skillId="FireballPlayer"/></Skill>"#, "1", "");
    let mut used = RequestBudget::default();
    resolve(&build, &DATA, &mut used).unwrap();
    let limit = used.used(Counter::Iterations) - 1;
    let limits = BudgetLimits::default().with(Counter::Iterations, limit);
    let err = resolve(&build, &DATA, &mut RequestBudget::new(limits)).unwrap_err();
    assert!(matches!(err, CalcError::BudgetExceeded(_)), "{err:?}");
}
