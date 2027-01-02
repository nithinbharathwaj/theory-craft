//! Skill setup: gem resolution and level validation, the groups that tree nodes grant, the main
//! socket group and the weapon set it implies, checked against PoB's committed goldens.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use tc_build::{Build, Limits};
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::canon;
use tc_core::model::{
    KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, Source, TableKey, VarId,
};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_crosscheck::attribution::parse_trace_captures;
use tc_crosscheck::injected::checkpoint_with;
use tc_crosscheck::pin_divergences::PinDivergences;
use tc_data::AltQuality;
use tc_engine::offence::skill_data::SkillStats;
use tc_engine::setup::{GemInstance, Setup, SetupStages, new_state, resolve};
use tc_engine::testkit::{SkillCalcCheckpoint, ctx_from_checkpoint};
use tc_engine::{ActiveSkill, CalcEnv, CalcError, DisableReason, SkillData};
use tc_engine::{ActorRef, InvocationId, OutStat, PassKind, Stage};
use tc_engine::{DiagnosticKind, Envs, PassEnv, StageId};
use tc_moddb::Precision;

use common::traced::{fixture_xml, player_entries, run_setup_xml, traced_fixtures};
use common::{DATA, WITCH, Xml};

/// The setup of `build` on the committed data.
fn setup(build: &Build) -> Setup<'static> {
    resolve(build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap()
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

/// The committed L4 golden directory of fixture `id`.
fn golden_dir(id: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/crosscheck/golden/L4/{id}"))
}

/// The build of fixture `id`, with `edit` applied to its XML.
fn fixture(id: &str, edit: impl FnOnce(String) -> String) -> Build {
    let xml = edit(fs::read_to_string(golden_dir(id).join("build.xml")).unwrap());
    Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap()
}

/// A fixture whose tree grants Brinerot Conduit from node 635 at level 50.
const GRANTS_BRINEROT: &str = "tree-variant-inferred-duelist-l50";

/// A fixture whose tree grants Virtuous Barrier, a skill only the tree grants, from node 11641
/// at level 50.
const GRANTS_BARRIER: &str = "tree-variant-option-stats-mercenary-l50";

/// Fixture `id` with `skills` as its active skill set and `mainSocketGroup` `main`.
fn with_skills(id: &str, skills: &str, main: &str) -> Build {
    fixture(id, |xml| replace_skills(&xml, skills, main))
}

/// `xml` with `skills` as its active skill set and `mainSocketGroup` `main`.
fn replace_skills(xml: &str, skills: &str, main: &str) -> String {
    {
        let start = xml.find("<Skills").unwrap();
        let end = xml.find("</Skills>").map_or_else(
            || start + xml[start..].find("/>").unwrap() + 2,
            |end| end + "</Skills>".len(),
        );
        let skills =
            format!(r#"<Skills activeSkillSet="1"><SkillSet id="1">{skills}</SkillSet></Skills>"#);
        let xml = format!("{}{skills}{}", &xml[..start], &xml[end..]);
        let main = format!(r#"mainSocketGroup="{main}""#);
        xml.replacen(r#"mainSocketGroup="1""#, &main, 1)
    }
}

/// A fixture with a Wooden Club in weapon slot 1 and a Jade Club in weapon slot 2 of weapon
/// set 1, the active set.
const DUAL_MACES: &str = "pass-dual-wield-maces-warrior-l50";

/// `DUAL_MACES` with `skills` as its skill set, main group 1, and `edit` applied.
fn maces(skills: &str, edit: impl FnOnce(String) -> String) -> Build {
    fixture(DUAL_MACES, |xml| edit(replace_skills(&xml, skills, "1")))
}

/// `xml` with its maces moved from weapon set 1's slots to `set`'s (`Swap` or `Set 3`).
fn maces_in(xml: &str, set: &str) -> String {
    xml.replacen(
        r#"itemId="1" itemPbURL="" name="Weapon 1""#,
        r#"itemId="0" itemPbURL="" name="Weapon 1""#,
        1,
    )
    .replacen(
        r#"itemId="2" itemPbURL="" name="Weapon 2""#,
        r#"itemId="0" itemPbURL="" name="Weapon 2""#,
        1,
    )
    .replacen(
        &format!(r#"itemId="0" itemPbURL="" name="Weapon 1 {set}""#),
        &format!(r#"itemId="1" itemPbURL="" name="Weapon 1 {set}""#),
        1,
    )
    .replacen(
        &format!(r#"itemId="0" itemPbURL="" name="Weapon 2 {set}""#),
        &format!(r#"itemId="2" itemPbURL="" name="Weapon 2 {set}""#),
        1,
    )
}

/// `xml` with its item set's weapon set `set`.
fn item_set_weapon_set(xml: &str, set: &str) -> String {
    let set = format!(r#"title="Default" weaponSet="{set}""#);
    xml.replacen(r#"title="Default" weaponSet="1""#, &set, 1)
}

/// Each group's source, slot and weapon sets.
fn group_origins(setup: &Setup<'_>) -> Vec<(Option<String>, Option<String>, [bool; 3])> {
    let groups = setup.skills().groups().iter();
    groups
        .map(|group| {
            let source = group.source.as_deref().map(str::to_owned);
            (
                source,
                group.slot.as_deref().map(str::to_owned),
                group.weapon_sets,
            )
        })
        .collect()
}

/// A default attack group in weapon slot `slot` of the only set `sets` allows.
fn default_attack(slot: &str, sets: [bool; 3]) -> (Option<String>, Option<String>, [bool; 3]) {
    (
        Some("Default Attack".to_owned()),
        Some(slot.to_owned()),
        sets,
    )
}

const SET_1: [bool; 3] = [true, false, false];

/// `GRANTS_BRINEROT` with `skills` and `mainSocketGroup` `main`.
fn brinerot_with(skills: &str, main: &str) -> Build {
    with_skills(GRANTS_BRINEROT, skills, main)
}

/// The level the tree grants `skill_id` at to a level-50 character: the highest up to its
/// gem's natural maximum whose requirement is met.
fn granted_level(skill_id: &str) -> u32 {
    let skill = DATA.skill(skill_id).unwrap().unwrap();
    let gems = DATA.gems().iter();
    let max = gems
        .filter(|gem| &*gem.granted_effect == skill_id)
        .map(|gem| gem.natural_max_level);
    (1..=max.max().unwrap())
        .rev()
        .find(|&n| skill.levels.get(n).unwrap().level_requirement.unwrap() <= 50.0)
        .unwrap()
}

/// The skill ids of each group's gems.
fn group_skills(setup: &Setup<'_>) -> Vec<Vec<String>> {
    let groups = setup.skills().groups().iter();
    groups
        .map(|group| {
            let gems = group.gems.iter();
            gems.map(|gem| gem.skill_id.as_deref().unwrap_or("-").to_owned())
                .collect()
        })
        .collect()
}

#[test]
fn skill_setup_main_group_matches_every_golden_main_skill() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4");
    let mut checked = 0;
    let mut diverging = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let id = path.file_name().unwrap().to_str().unwrap().to_owned();
        let golden: serde_json::Value =
            serde_json::from_slice(&fs::read(path.join("golden.json")).unwrap()).unwrap();
        let main = &golden["main_skill"];
        let skill_id = main["skill_id"].as_str().unwrap();
        let build = fixture(&id, |xml| xml);
        let setup = setup(&build);
        let skills = setup.skills();
        let main_skill = skills
            .main_skill()
            .map_or("MeleeUnarmedPlayer", |e| &*e.skill.id);
        checked += 1;
        if main_skill != skill_id {
            diverging.push(format!("{id} golden={skill_id} ours={main_skill}"));
        } else if skill_id == "MeleeUnarmedPlayer" {
            assert!(skills.main_group().is_none(), "{id}");
        } else {
            assert_eq!(
                skills.main_socket_group(),
                main["group"].as_f64().unwrap(),
                "{id}"
            );
            let group = skills.main_group().unwrap();
            let main_group = skills.groups().iter().position(|g| std::ptr::eq(g, group));
            assert_eq!(skills.main_skill().map(|e| e.group), main_group, "{id}");
        }
    }
    assert!(checked >= 100, "{checked} goldens");
    let known = PinDivergences::committed().unwrap();
    if let Err(drift) = known.check("skills.main_group").unwrap().verify(diverging) {
        panic!("{drift}");
    }
}

#[test]
fn skill_setup_default_attack_groups_match_every_golden_builds_saved_ones() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4");
    let default_slots = |groups: Vec<(Option<&str>, Option<&str>)>| -> Vec<String> {
        let defaults = groups
            .into_iter()
            .filter(|(source, _)| *source == Some("Default Attack"));
        defaults
            .map(|(_, slot)| slot.unwrap_or_default().to_owned())
            .collect()
    };
    let (mut count, mut diverging) = (0, Vec::new());
    for entry in fs::read_dir(dir).unwrap() {
        let id = entry.unwrap().file_name().to_str().unwrap().to_owned();
        let build = fixture(&id, |xml| xml);
        let saved = build.skills.groups.iter();
        let saved = default_slots(
            saved
                .map(|g| (g.source.as_deref(), g.slot.as_deref()))
                .collect(),
        );
        let setup = setup(&build);
        let got = setup.skills().groups().iter();
        let got = default_slots(
            got.map(|g| (g.source.as_deref(), g.slot.as_deref()))
                .collect(),
        );
        if got != saved {
            diverging.push(format!("{id} golden={saved:?} ours={got:?}"));
        }
        count += saved.len();
    }
    assert!(count >= 5, "{count} default attack groups");
    let known = PinDivergences::committed().unwrap();
    if let Err(drift) = known
        .check("skills.default_attacks")
        .unwrap()
        .verify(diverging)
    {
        panic!("{drift}");
    }
}

#[test]
fn skill_setup_gem_resolves_by_game_id_and_keeps_a_valid_level() {
    let (gem, unsupported) =
        gem(r#"gemId="Metadata/Items/Gem/SkillGemFireball" level="7" quality="20""#);
    assert_eq!(gem.gem.map(|gem| &*gem.name), Some("Fireball"));
    assert_eq!(gem.skill_id.as_deref(), Some("FireballPlayer"));
    assert_eq!(
        gem.skill.map(|skill| skill.id.clone()),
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
    assert!(
        !unsupported.contains(&"skills.gem_level"),
        "{unsupported:?}"
    );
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
        ("", 1.0),
        (r#"set1="false""#, 2.0),
        (r#"set1="false" set2="false" set3="true""#, 3.0),
        (r#"set1="false" set2="false""#, 1.0),
        (r#"set1="false" set2="false" set3="false""#, 1.0),
    ] {
        let group = format!(r#"<Skill {sets}><Gem skillId="FireballPlayer"/></Skill>"#);
        let build = witch(&group, "1", items);
        assert_eq!(setup(&build).skills().weapon_set(), want, "{sets}");
    }
    for (set, want) in [
        (r#"useSecondWeaponSet="true""#, 2.0),
        (r#"weaponSet="2""#, 2.0),
        (r#"weaponSet="3""#, 3.0),
        (r#"weaponSet="4""#, 4.0),
    ] {
        let items = format!(r#"<Items activeItemSet="1"><ItemSet id="1" {set}/></Items>"#);
        let build = witch(
            r#"<Skill set1="false" set3="true"><Gem skillId="FireballPlayer"/></Skill>"#,
            "1",
            &items,
        );
        assert_eq!(setup(&build).skills().weapon_set(), want, "{set}");
    }
}

#[test]
fn skill_setup_weapons_grant_their_default_attack_as_the_main_group() {
    let setup = setup(&maces("", |xml| xml));
    assert_eq!(group_skills(&setup), [["MeleeMaceMacePlayer"]]);
    assert_eq!(group_origins(&setup), [default_attack("Weapon 1", SET_1)]);
    let skills = setup.skills();
    let gem = &skills.groups()[0].gems[0];
    let level = f64::from(granted_level("MeleeMaceMacePlayer"));
    assert_eq!(
        (gem.level, gem.from_item, gem.from_tree),
        (level, true, false)
    );
    let main = skills.main_skill().map(|effect| &*effect.skill.id);
    assert_eq!(main, Some("MeleeMaceMacePlayer"));
    assert_eq!(
        (skills.main_socket_group(), skills.weapon_set()),
        (1.0, 1.0)
    );
}

#[test]
fn skill_setup_main_default_attack_group_sets_the_weapon_set_over_the_item_sets() {
    let in_set_one = setup(&maces("", |xml| item_set_weapon_set(&xml, "2")));
    assert_eq!(
        group_origins(&in_set_one),
        [default_attack("Weapon 1", SET_1)]
    );
    assert_eq!(in_set_one.skills().weapon_set(), 1.0);
    let swap = setup(&maces("", |xml| maces_in(&xml, "Swap")));
    let set_2 = [false, true, false];
    assert_eq!(
        group_origins(&swap),
        [default_attack("Weapon 1 Swap", set_2)]
    );
    assert_eq!(swap.skills().weapon_set(), 2.0);
}

#[test]
fn skill_setup_third_set_attacks_only_when_the_item_set_uses_it() {
    let active = setup(&maces("", |xml| {
        item_set_weapon_set(&maces_in(&xml, "Set 3"), "3")
    }));
    let set_3 = [false, false, true];
    assert_eq!(
        group_origins(&active),
        [default_attack("Weapon 1 Set 3", set_3)]
    );
    assert_eq!(active.skills().weapon_set(), 3.0);
    let inactive = setup(&maces("", |xml| maces_in(&xml, "Set 3")));
    assert!(inactive.skills().groups().is_empty());
    assert!(inactive.skills().main_skill().is_none());
}

/// `xml` with the base `main` in weapon slot 1 and, if any, `off` in weapon slot 2.
fn wielding(xml: &str, main: &str, off: Option<&str>) -> String {
    let xml = xml.replacen("\nWooden Club\n", &format!("\n{main}\n"), 1);
    match off {
        Some(off) => xml.replacen("\nJade Club\n", &format!("\n{off}\n"), 1),
        None => xml.replacen(
            r#"itemId="2" itemPbURL="" name="Weapon 2""#,
            r#"itemId="0" itemPbURL="" name="Weapon 2""#,
            1,
        ),
    }
}

/// The skill and slot of each default attack group of [`DUAL_MACES`] with `main` and `off`
/// wielded, the off hand's item text after its base line replaced by `off_rest`, if given.
fn default_attacks(main: &str, off: Option<&str>, off_rest: Option<&str>) -> Vec<(String, String)> {
    let build = maces("", |xml| {
        let xml = wielding(&xml, main, off);
        match off_rest {
            Some(rest) => xml.replacen("Quality: 0\nLevelReq: 49\nImplicits: 0", rest, 1),
            None => xml,
        }
    });
    let setup = setup(&build);
    let groups = setup.skills().groups().iter();
    groups
        .map(|group| {
            let skill = group.gems.first().and_then(|gem| gem.skill_id.as_deref());
            (
                skill.unwrap_or("-").to_owned(),
                group.slot.as_deref().unwrap_or("-").to_owned(),
            )
        })
        .collect()
}

/// A main-hand item, an off-hand item, the off hand's text after its base line, and the skill
/// and slot of each default attack group they give.
type AttackCase = (
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    &'static [(&'static str, &'static str)],
);

const ATTACK_CASES: [AttackCase; 14] = [
    (
        "Hardwood Spear",
        None,
        None,
        &[
            ("MeleeSpearPlayer", "Weapon 1"),
            ("SpearThrowPlayer", "Weapon 1"),
        ],
    ),
    (
        "Hardwood Spear",
        Some("Leather Buckler"),
        None,
        &[
            ("MeleeSpearOffHandPlayer", "Weapon 1"),
            ("SpearThrowPlayer", "Weapon 1"),
            ("ParryPlayer", "Weapon 2"),
        ],
    ),
    ("Crude Bow", None, None, &[("MeleeBowPlayer", "Weapon 1")]),
    (
        "Parrying Dagger",
        None,
        None,
        &[("MeleeDaggerPlayer", "Weapon 1")],
    ),
    (
        "Basket Trap",
        None,
        None,
        &[("ShrapnelTrapThrowPlayer", "Weapon 1")],
    ),
    (
        "Flourished Longsword",
        None,
        None,
        &[
            ("Melee2HSwordPlayer", "Weapon 1"),
            ("ParrySwordTwoHandPlayer", "Weapon 1"),
        ],
    ),
    (
        "Wooden Club",
        Some("Hardwood Targe"),
        None,
        &[
            ("Melee1HMacePlayer", "Weapon 1"),
            ("ParryPlayer", "Weapon 2"),
        ],
    ),
    (
        "Wooden Club",
        Some("Golden Shield"),
        Some("Implicits: 1\nGrants Skill: Parry"),
        &[
            ("Melee1HMacePlayer", "Weapon 1"),
            ("ParryPlayer", "Weapon 2"),
        ],
    ),
    (
        "Wooden Club",
        Some("Golden Shield"),
        None,
        &[("Melee1HMacePlayer", "Weapon 1")],
    ),
    (
        "Wooden Club",
        Some("Leather Buckler"),
        Some("Implicits: 1\n{disabled}Grants Skill: Parry"),
        &[("Melee1HMacePlayer", "Weapon 1")],
    ),
    (
        "Wooden Club",
        Some("Parrying Dagger"),
        None,
        &[
            ("Melee1HMacePlayer", "Weapon 1"),
            ("ParryDaggerPlayer", "Weapon 2"),
        ],
    ),
    (
        "Wooden Club",
        Some("Shortsword"),
        None,
        &[("Melee1HMacePlayer", "Weapon 1")],
    ),
    (
        "Shortsword",
        Some("Shortsword"),
        None,
        &[
            ("MeleeSwordSwordPlayer", "Weapon 1"),
            ("ParrySwordPlayer", "Weapon 1"),
        ],
    ),
    (
        "Shortsword",
        Some("Shortsword"),
        Some("Implicits: 1\n{disabled}Grants Skill: Parry"),
        &[("MeleeSwordSwordPlayer", "Weapon 1")],
    ),
];

#[test]
fn skill_setup_default_attacks_follow_the_weapon_pair_then_each_hands_class() {
    for (main, off, off_rest, want) in ATTACK_CASES {
        let want: Vec<_> = want
            .iter()
            .map(|&(skill, slot)| (skill.to_owned(), slot.to_owned()))
            .collect();
        assert_eq!(
            default_attacks(main, off, off_rest),
            want,
            "{main} {off:?} {off_rest:?}"
        );
    }
}

#[test]
fn skill_setup_off_hand_default_attack_group_takes_the_off_hand_slots_weapon_set() {
    let build = maces("", |xml| {
        wielding(&xml, "Wooden Club", Some("Leather Buckler"))
    });
    let setup = setup(&build);
    assert_eq!(
        group_origins(&setup),
        [
            default_attack("Weapon 1", SET_1),
            default_attack("Weapon 2", SET_1)
        ]
    );
}

#[test]
fn skill_setup_saved_default_attack_group_takes_its_slots_weapon_set() {
    let saved = r#"<Skill set1="false" set2="true" set3="true" slot="Weapon 1" source="Default Attack"><Gem skillId="MeleeMaceMacePlayer"/></Skill>"#;
    let setup = setup(&maces(saved, |xml| xml));
    assert_eq!(group_origins(&setup), [default_attack("Weapon 1", SET_1)]);
    assert_eq!(setup.skills().weapon_set(), 1.0);
}

#[test]
fn skill_setup_drops_the_default_attack_group_of_weapons_no_longer_held() {
    let saved = r#"<Skill slot="Weapon 1" source="Default Attack"><Gem skillId="MeleeMaceMacePlayer"/></Skill>"#;
    let unarmed = |xml: String| {
        xml.replacen(
            r#"itemId="1" itemPbURL="" name="Weapon 1""#,
            r#"itemId="0" itemPbURL="" name="Weapon 1""#,
            1,
        )
        .replacen(
            r#"itemId="2" itemPbURL="" name="Weapon 2""#,
            r#"itemId="0" itemPbURL="" name="Weapon 2""#,
            1,
        )
    };
    let setup = setup(&maces(saved, unarmed));
    assert!(setup.skills().groups().is_empty());
    assert!(setup.skills().main_group().is_none());
}

#[test]
fn skill_setup_default_attack_takes_over_a_players_group_used_in_its_set() {
    let own = r#"<Skill><Gem skillId="MeleeMaceMacePlayer" level="1"/><Gem skillId="ArcPlayer"/></Skill>"#;
    let setup_all = setup(&maces(own, |xml| xml));
    assert_eq!(
        group_skills(&setup_all),
        [["MeleeMaceMacePlayer", "ArcPlayer"]]
    );
    assert_eq!(
        group_origins(&setup_all),
        [default_attack("Weapon 1", SET_1)]
    );
    let other_set =
        r#"<Skill set1="false" set3="false"><Gem skillId="MeleeMaceMacePlayer"/></Skill>"#;
    let setup_other = setup(&maces(other_set, |xml| xml));
    assert_eq!(
        group_origins(&setup_other),
        [
            (None, None, [false, true, false]),
            default_attack("Weapon 1", SET_1)
        ]
    );
}

#[test]
fn skill_setup_default_attack_takes_over_a_players_group_of_a_gem_skill() {
    let own = r#"<Skill><Gem skillId="ParryPlayer" level="1"/><Gem skillId="ArcPlayer"/></Skill>"#;
    let setup = setup(&maces(own, |xml| {
        wielding(&xml, "Wooden Club", Some("Leather Buckler"))
    }));
    assert_eq!(
        group_skills(&setup),
        [vec!["ParryPlayer", "ArcPlayer"], vec!["Melee1HMacePlayer"]]
    );
    assert_eq!(
        group_origins(&setup),
        [
            default_attack("Weapon 2", SET_1),
            default_attack("Weapon 1", SET_1)
        ]
    );
}

/// [`DUAL_MACES`] with a Leather Buckler, item 2, in the off hand and the skill groups
/// `skills`.
fn mace_and_buckler(skills: &str) -> Build {
    maces(skills, |xml| {
        wielding(&xml, "Wooden Club", Some("Leather Buckler"))
    })
}

#[test]
fn skill_setup_default_attack_takes_over_the_item_group_older_builds_saved() {
    for skill in ["ParryPlayer", "ParrySwordTwoHandPlayer"] {
        let saved = format!(
            r#"<Skill source="Item:2:Leather Buckler" slot="Weapon 2"><Gem skillId="{skill}" level="1"/><Gem skillId="ArcPlayer" level="1"/></Skill>"#
        );
        let setup = setup(&mace_and_buckler(&saved));
        assert_eq!(
            group_skills(&setup),
            [vec!["ParryPlayer", "ArcPlayer"], vec!["Melee1HMacePlayer"]],
            "{skill}"
        );
        assert_eq!(
            group_origins(&setup),
            [
                default_attack("Weapon 2", SET_1),
                default_attack("Weapon 1", SET_1)
            ]
        );
        assert!(setup.skills().unsupported().is_empty(), "{skill}");
    }
    let other = r#"<Skill source="Item:2:Leather Buckler" slot="Weapon 1"><Gem skillId="ParryPlayer" level="1"/></Skill>"#;
    let moved = setup(&mace_and_buckler(other));
    assert_eq!(
        group_skills(&moved),
        [["Melee1HMacePlayer"], ["ParryPlayer"]]
    );
    assert_eq!(moved.skills().unsupported(), ["skills.item_granted"]);
    let both = r#"<Skill source="Default Attack" slot="Weapon 2"><Gem skillId="ParryPlayer" level="1"/></Skill>
        <Skill source="Item:2:Leather Buckler" slot="Weapon 2"><Gem skillId="ParryPlayer" level="1"/></Skill>"#;
    let merged = setup(&mace_and_buckler(both));
    assert_eq!(
        group_skills(&merged),
        [["ParryPlayer"], ["Melee1HMacePlayer"]]
    );
    assert_eq!(
        merged.skills().unsupported(),
        ["skills.legacy_default_attack"]
    );
}

#[test]
fn skill_setup_default_attack_restores_the_group_removed_under_its_items_grant() {
    for skill in ["ParryPlayer", "ParrySwordTwoHandPlayer"] {
        let removed = format!(
            r#"<Skill removed="true" removedSource="Item:2:Leather Buckler" removedSlot="Weapon 2"
            removedSkillId="{skill}"><Gem skillId="ArcPlayer" level="1"/></Skill>"#
        );
        let setup = setup(&mace_and_buckler(&removed));
        assert_eq!(
            group_skills(&setup),
            [vec!["Melee1HMacePlayer"], vec!["ParryPlayer", "ArcPlayer"]],
            "{skill}"
        );
    }
}

#[test]
fn skill_setup_default_attack_an_item_shows_takes_the_supports_of_its_slot() {
    let own = r#"<Skill slot="Weapon 2"><Gem skillId="ArcPlayer" level="1"/><Gem skillId="SupportAddedChaosDamagePlayer" level="1"/></Skill>
        <Skill slot="Weapon 1"><Gem skillId="SupportAcrimonyPlayer" level="1"/></Skill>"#;
    let setup = setup(&mace_and_buckler(own));
    assert_eq!(
        group_skills(&setup),
        [
            vec!["ArcPlayer", "SupportAddedChaosDamagePlayer"],
            vec!["SupportAcrimonyPlayer"],
            vec!["Melee1HMacePlayer"],
            vec!["ParryPlayer", "SupportAddedChaosDamagePlayer"],
        ]
    );
    let slots: Vec<_> = group_origins(&setup)
        .into_iter()
        .map(|(_, slot, _)| slot)
        .collect();
    assert_eq!(
        slots,
        [
            None,
            Some("Weapon 1".into()),
            Some("Weapon 1".into()),
            Some("Weapon 2".into())
        ]
    );
}

#[test]
fn skill_setup_items_that_grant_no_skill_are_not_reported() {
    let build = witch(
        "",
        "1",
        r#"<Items activeItemSet="1"><Item id="1"/><ItemSet id="1"/></Items>"#,
    );
    assert!(setup(&build).skills().unsupported().is_empty());
    assert!(
        setup(&maces("", |xml| xml))
            .skills()
            .unsupported()
            .is_empty()
    );
}

#[test]
fn skill_setup_tree_node_grants_a_group_at_the_character_level() {
    let build = brinerot_with("", "1");
    let setup = setup(&build);
    let skills = setup.skills();
    assert_eq!(group_skills(&setup), [["BrinerotConduitPlayer"]]);
    let group = &skills.groups()[0];
    assert_eq!(group.source.as_deref(), Some("Tree:635"));
    assert_eq!(
        group.gems[0].level,
        f64::from(granted_level("BrinerotConduitPlayer"))
    );
    assert!(group.gems[0].from_tree && group.gems[0].skill.is_some());
    assert_eq!(skills.main_socket_group(), 1.0);
}

#[test]
fn skill_setup_granted_group_updates_its_saved_group_and_keeps_its_supports() {
    let saved = r#"<Skill source="Tree:635" label="kept"><Gem skillId="BrinerotConduitPlayer" level="1"/>
        <Gem skillId="FireballPlayer" level="2"/></Skill>"#;
    let setup = setup(&brinerot_with(saved, "1"));
    assert_eq!(
        group_skills(&setup),
        [["BrinerotConduitPlayer", "FireballPlayer"]]
    );
    assert!(setup.skills().groups()[0].gems[0].level > 1.0);
}

#[test]
fn skill_setup_drops_a_sourced_group_no_grant_matches() {
    let saved = r#"<Skill source="Tree:1"><Gem skillId="ArcPlayer"/></Skill>
        <Skill><Gem skillId="FireballPlayer"/></Skill>"#;
    let setup = setup(&brinerot_with(saved, "2"));
    assert_eq!(
        group_skills(&setup),
        [vec!["FireballPlayer"], vec!["BrinerotConduitPlayer"]]
    );
    assert_eq!(setup.skills().main_socket_group(), 1.0);
}

#[test]
fn skill_setup_keeps_the_saved_main_when_the_main_group_is_dropped() {
    let saved = r#"<Skill><Gem skillId="FireballPlayer"/></Skill>
        <Skill source="Tree:1"><Gem skillId="ArcPlayer"/></Skill>"#;
    let setup = setup(&brinerot_with(saved, "2"));
    assert_eq!(setup.skills().main_socket_group(), 2.0);
    assert_eq!(
        group_skills(&setup),
        [vec!["FireballPlayer"], vec!["BrinerotConduitPlayer"]]
    );
}

#[test]
fn skill_setup_granted_group_restores_its_removed_group() {
    let removed = r#"<Skill removed="true" removedSource="Tree:635" removedSkillId="BrinerotConduitPlayer"
        label="cached"><Gem skillId="FireballPlayer" level="4"/></Skill>"#;
    let setup = setup(&brinerot_with(removed, "1"));
    assert_eq!(
        group_skills(&setup),
        [["BrinerotConduitPlayer", "FireballPlayer"]]
    );
}

#[test]
fn skill_setup_charges_the_budget_for_groups_and_gems() {
    let build = witch(r#"<Skill><Gem skillId="FireballPlayer"/></Skill>"#, "1", "");
    let mut used = RequestBudget::default();
    resolve(&build, &DATA, DATA.oracle(), &mut used).unwrap();
    let limit = used.used(Counter::Iterations) - 1;
    let limits = BudgetLimits::default().with(Counter::Iterations, limit);
    let err = resolve(
        &build,
        &DATA,
        DATA.oracle(),
        &mut RequestBudget::new(limits),
    )
    .unwrap_err();
    assert!(matches!(err, CalcError::BudgetExceeded(_)), "{err:?}");
}

#[test]
fn skill_setup_granted_group_merges_into_the_players_own_group_of_a_tree_skill() {
    let level = granted_level("VirtuousBarrierPlayer");
    let saved = format!(
        r#"<Skill><Gem skillId="VirtuousBarrierPlayer" level="{level}"/><Gem skillId="ArcPlayer"/></Skill>
        <Skill source="Tree:11641"><Gem skillId="VirtuousBarrierPlayer"/><Gem skillId="ArcPlayer"/>
        <Gem skillId="FireballPlayer"/></Skill>"#
    );
    let setup = setup(&with_skills(GRANTS_BARRIER, &saved, "2"));
    assert_eq!(
        group_skills(&setup),
        [["VirtuousBarrierPlayer", "ArcPlayer", "FireballPlayer"]]
    );
    let skills = setup.skills();
    assert_eq!(skills.groups()[0].source.as_deref(), Some("Tree:11641"));
    assert_eq!(skills.main_socket_group(), 1.0);
}

#[test]
fn skill_setup_granted_group_takes_no_player_group_at_another_level() {
    let barrier = r#"<Skill><Gem skillId="VirtuousBarrierPlayer" level="1"/></Skill>"#;
    let setup = setup(&with_skills(GRANTS_BARRIER, barrier, "1"));
    assert_eq!(
        group_skills(&setup),
        [["VirtuousBarrierPlayer"], ["VirtuousBarrierPlayer"]]
    );
    assert_eq!(setup.skills().groups()[0].source, None);
}

tc_crosscheck::at_pin!(skill_setup_granted_group_takes_no_player_group_of_a_gem_skill);
fn skill_setup_granted_group_takes_no_player_group_of_a_gem_skill() {
    let level = granted_level("BrinerotConduitPlayer");
    let brinerot =
        format!(r#"<Skill><Gem skillId="BrinerotConduitPlayer" level="{level}"/></Skill>"#);
    let setup = setup(&brinerot_with(&brinerot, "1"));
    let groups = vec![vec!["BrinerotConduitPlayer".to_owned()]; 2];
    assert_eq!(
        (
            group_skills(&setup),
            setup.skills().groups()[0].source.as_deref()
        ),
        (groups, None)
    );
}

/// The skill ids of the active effects of a Witch with the groups `skills` and main group 1.
fn effects(skills: &str) -> (Vec<String>, Option<String>, Vec<&'static str>) {
    let build = witch(skills, "1", "");
    let setup = setup(&build);
    let skills = setup.skills();
    let ids = skills
        .effects()
        .iter()
        .map(|e| e.skill.id.to_string())
        .collect();
    let main = skills.main_skill().map(|e| e.skill.id.to_string());
    (ids, main, skills.unsupported().to_vec())
}

const ANCESTRAL_CRY: &str = r#"gemId="Metadata/Items/Gem/SkillGemAncestralCry" level="1""#;

#[test]
fn skill_setup_effects_follow_the_gems_granted_effect_list() {
    let (ids, main, unsupported) = effects(&format!(r#"<Skill><Gem {ANCESTRAL_CRY}/></Skill>"#));
    let gem = DATA
        .gems()
        .iter()
        .find(|gem| gem.granted_effect.as_ref() == "AncestralCryPlayer");
    let want: Vec<String> = gem
        .unwrap()
        .skills
        .iter()
        .map(|id| DATA.skill(id).unwrap().unwrap())
        .filter(|skill| !skill.support && !skill.stat_sets.is_empty())
        .map(|skill| skill.id.to_string())
        .collect();
    assert!(want.len() > 1, "{want:?}");
    assert_eq!(ids, want);
    assert_eq!(main.as_deref(), Some("AncestralCryPlayer"));
    assert!(unsupported.is_empty(), "{unsupported:?}");
}

#[test]
fn skill_setup_main_active_skill_picks_and_clamps_within_the_main_group() {
    let all = effects(&format!(r#"<Skill><Gem {ANCESTRAL_CRY}/></Skill>"#)).0;
    for (index, want) in [
        ("2", Some(&all[1])),
        ("99", all.last()),
        ("1.5", None),
        ("0", None),
    ] {
        let group = format!(r#"<Skill mainActiveSkill="{index}"><Gem {ANCESTRAL_CRY}/></Skill>"#);
        assert_eq!(effects(&group).1.as_ref(), want, "mainActiveSkill {index}");
    }
}

#[test]
fn skill_setup_effects_skip_disabled_groups_and_gems_but_keep_the_main_group() {
    let groups = r#"<Skill enabled="false"><Gem skillId="FireballPlayer" level="1"/></Skill>
        <Skill enabled="false"><Gem skillId="ArcPlayer" level="1"/></Skill>
        <Skill enabled="true"><Gem skillId="FireballPlayer" level="1" enabled="false"/>
        <Gem skillId="ArcPlayer" level="1"/></Skill>"#;
    let (ids, main, _) = effects(groups);
    assert_eq!(ids, ["FireballPlayer", "ArcPlayer"]);
    assert_eq!(main.as_deref(), Some("FireballPlayer"));
}

#[test]
fn skill_setup_effect_level_adds_corruption_and_reads_the_stat_set() {
    let group = r#"<Skill><Gem skillId="FireballPlayer" level="5" corruptLevel="2" quality="7">
        <StatSetIndex grantedEffect="FireballPlayer" index="2"/></Gem>
        <Gem skillId="ArcPlayer" level="1" corruptLevel="-3"/></Skill>"#;
    let build = witch(group, "1", "");
    let setup = setup(&build);
    let [fireball, arc] = setup.skills().effects() else {
        panic!("two effects");
    };
    assert_eq!(
        (fireball.level, fireball.quality, fireball.stat_set),
        (7.0, 7.0, 2.0)
    );
    assert_eq!((arc.level, arc.stat_set), (1.0, 1.0));
}

#[test]
fn skill_setup_counts_motes_of_active_gems_not_from_the_tree() {
    let groups = r#"<Skill><Gem skillId="FireballPlayer" level="1"/><Gem skillId="FireballPlayer" level="1"/></Skill>
        <Skill enabled="false"><Gem skillId="ArcPlayer" level="1"/></Skill>"#;
    let build = witch(groups, "1", "");
    let motes = setup(&build).skills().motes();
    assert_eq!(
        (motes.strength, motes.dexterity, motes.intelligence),
        (3.0, 3.0, 7.0)
    );
    let tree = setup(&brinerot_with("", "1")).skills().motes();
    assert_eq!(
        (tree.strength, tree.dexterity, tree.intelligence),
        (3.0, 3.0, 3.0)
    );
}

#[test]
fn skill_setup_reports_only_supports_an_effect_takes_and_other_weapon_set_groups() {
    let support = r#"<Skill><Gem skillId="FireballPlayer" level="1"/>
        <Gem gemId="Metadata/Items/Gem/SupportGemAbidingHex" level="1"/></Skill>"#;
    let (ids, _, unsupported) = effects(support);
    assert_eq!(
        (ids.as_slice(), unsupported.as_slice()),
        (["FireballPlayer".to_owned()].as_slice(), [].as_slice())
    );
    let other_set = r#"<Skill><Gem skillId="FireballPlayer" level="1"/></Skill>
        <Skill enabled="true" set1="false" set3="false"><Gem skillId="ArcPlayer" level="1"/></Skill>"#;
    assert_eq!(effects(other_set).2, ["skills.weapon_set_contexts"]);
}

/// The mechanics `setup.skills` reports for `build`, parsing mod lines with `source`.
fn stage_mechanics(build: &Build, source: &dyn ModSource) -> Vec<&'static str> {
    mechanics_of(build, source, "setup.skills")
}

/// The mechanics the stage `stage` reports for `build`, its lines read by `source`.
fn mechanics_of(build: &Build, source: &dyn ModSource, stage: &'static str) -> Vec<&'static str> {
    let setup = resolve(build, &DATA, source, &mut RequestBudget::default()).unwrap();
    let env = CalcEnv::new(build, &DATA, &setup);
    let stages = SetupStages::new(build, &DATA, &setup, &env, source);
    let mut budget = RequestBudget::default();
    let schedule = stages.schedule(&mut budget).unwrap();
    let mut envs = Envs::new(new_state(&DATA, &mut budget).unwrap());
    schedule.run(&mut envs, &mut budget).unwrap();
    let state = envs.get(PassEnv::Main);
    state
        .diagnostics()
        .iter()
        .filter(|d| d.invocation.stage == StageId::new(stage))
        .map(|d| match d.kind {
            DiagnosticKind::Unsupported { mechanic } => mechanic,
            ref other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn skill_setup_stage_reports_the_skill_mechanics() {
    let flare = MANA_FLARE.replace("/>", r#" quality="0"/>"#);
    let group =
        format!(r#"<Skill><Gem skillId="FireballPlayer" level="1" quality="0"/>{flare}</Skill>"#);
    let build = witch(&group, "1", "");
    assert_eq!(
        stage_mechanics(&build, DATA.oracle()),
        ["skills.support_effects"]
    );
}

#[test]
fn skill_setup_stage_reports_a_skill_buff_it_cannot_apply_yet() {
    let armour = r#"<Gem skillId="ArcticArmourPlayer" level="1" quality="0"/>"#;
    let mysticism = r#"<Gem skillId="SupportMysticismPlayer" level="1" quality="0"/>"#;
    let alone = witch(&format!("<Skill>{armour}</Skill>"), "1", "");
    let alone = stage_mechanics(&alone, DATA.oracle());
    assert!(!alone.contains(&"skills.buffs"), "{alone:?}");
    let supported = witch(&format!("<Skill>{armour}{mysticism}</Skill>"), "1", "");
    let supported = stage_mechanics(&supported, DATA.oracle());
    assert!(supported.contains(&"skills.buffs"), "{supported:?}");
}

#[test]
fn skill_setup_keeps_one_context_version_of_an_unsupported_gem() {
    let gem =
        r#"<Skill><Gem gemId="Metadata/Items/Gems/SupportGemCloudOfVipers" level="1"/></Skill>"#;
    let (ids, main, _) = effects(gem);
    assert_eq!(ids, ["CloudOfVipersAttackPlayer"]);
    assert_eq!(main.as_deref(), Some("CloudOfVipersAttackPlayer"));
}

/// The envs after running the setup schedule of `build`.
fn run_setup(build: &Build) -> Envs {
    run_with(build, DATA.oracle())
}

/// The envs after running the setup schedule of `build`, parsing mod lines with `source`.
fn run_with(build: &Build, source: &dyn ModSource) -> Envs {
    let setup = setup(build);
    let env = CalcEnv::new(build, &DATA, &setup);
    let stages = SetupStages::new(build, &DATA, &setup, &env, source);
    let mut budget = RequestBudget::default();
    let schedule = stages.schedule(&mut budget).unwrap();
    let mut envs = Envs::new(new_state(&DATA, &mut budget).unwrap());
    schedule.run(&mut envs, &mut budget).unwrap();
    envs
}

#[test]
fn skill_setup_stage_applies_the_trees_gem_properties_to_each_effect() {
    let build = fixture(GRANTS_BARRIER, |xml| xml);
    let envs = run_setup(&build);
    let state = envs.get(PassEnv::Main);
    let [barrier] = state.effects() else {
        panic!("one effect: {:?}", state.effects());
    };
    assert_eq!(
        (
            barrier.effect,
            barrier.level,
            barrier.quality,
            barrier.stat_set
        ),
        (0, 12.0, 4.0, 1.0)
    );
}

#[test]
fn skill_setup_stage_records_the_groups_supports_with_gem_properties() {
    let groups = r#"<Skill><Gem skillId="FireballPlayer" level="3" quality="1"/>
        <Gem gemId="Metadata/Items/Gem/SupportGemAbidingHex" level="1" quality="7"/></Skill>
        <Skill><Gem skillId="ArcPlayer" level="1"/></Skill>"#;
    let build = with_skills(GRANTS_BARRIER, groups, "1");
    let envs = run_setup(&build);
    let state = envs.get(PassEnv::Main);
    let [fireball, arc] = state.effects() else {
        panic!("two effects: {:?}", state.effects());
    };
    assert_eq!((fireball.level, fireball.quality), (3.0, 5.0));
    let [support] = &*fireball.supports else {
        panic!("one support: {:?}", fireball.supports);
    };
    assert_eq!(
        (support.support, support.level, support.quality),
        (0, 1.0, 11.0)
    );
    assert!(arc.supports.is_empty());
}

#[test]
fn skill_setup_clamps_the_saved_main_group_before_the_tree_grants_one() {
    let groups = r#"<Skill><Gem skillId="FireballPlayer" level="1"/></Skill>
        <Skill><Gem skillId="ArcPlayer" level="1"/></Skill>"#;
    for main in ["3", "1e999"] {
        let setup = setup(&brinerot_with(groups, main));
        let skills = setup.skills();
        assert_eq!(
            group_skills(&setup),
            [
                vec!["FireballPlayer"],
                vec!["ArcPlayer"],
                vec!["BrinerotConduitPlayer"]
            ],
            "main {main}"
        );
        assert_eq!(skills.main_socket_group(), 2.0, "main {main}");
        let main_skill = skills.main_skill().map(|e| &*e.skill.id);
        assert_eq!(main_skill, Some("ArcPlayer"), "main {main}");
    }
}

#[test]
fn skill_setup_merge_of_many_unresolved_gems_stays_fast() {
    let level = granted_level("VirtuousBarrierPlayer");
    let n = 40_000;
    let named = |prefix: &str| -> String {
        (0..n)
            .map(|i| format!(r#"<Gem nameSpec="{prefix}{i}"/>"#))
            .collect()
    };
    let (own, granted) = (named("a"), named("b"));
    let saved = format!(
        r#"<Skill><Gem skillId="VirtuousBarrierPlayer" level="{level}"/>{own}</Skill>
        <Skill source="Tree:11641"><Gem skillId="VirtuousBarrierPlayer"/>{granted}</Skill>"#
    );
    let build = with_skills(GRANTS_BARRIER, &saved, "1");
    let start = Instant::now();
    let setup = setup(&build);
    let elapsed = start.elapsed();
    let groups = setup.skills().groups();
    assert_eq!(groups.len(), 1);
    let gems = &groups[0].gems;
    assert_eq!(gems.len(), 2 * n + 1);
    assert_eq!(&*gems[2 * n].name_spec, format!("b{}", n - 1));
    assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
}

#[test]
fn skill_setup_decodes_each_skill_record_once() {
    let one = r#"<Gem skillId="FireballPlayer" level="1"/>"#;
    let memory = |gems: usize| {
        let build = witch(&format!("<Skill>{}</Skill>", one.repeat(gems)), "1", "");
        let mut budget = RequestBudget::default();
        let start = Instant::now();
        let setup = resolve(&build, &DATA, DATA.oracle(), &mut budget).unwrap();
        assert_eq!(setup.skills().effects().len(), gems);
        (budget.used(Counter::Memory), start.elapsed())
    };
    let (single, _) = memory(1);
    let (many, elapsed) = memory(5_000);
    assert_eq!(many, single);
    assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
}

/// An `ExtraSkillMod` of a `BASE` mod `name` of `value` with a `GlobalEffect` tag of
/// `effect_type` and `effect_name`.
fn global_effect(name: &str, value: u8, effect_type: &str, effect_name: &str) -> String {
    format!(
        r##"{{"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{{"mod":{{"#1":{{"effectName":"{effect_name}","effectType":"{effect_type}","type":"GlobalEffect"}},"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":{value}}}}}}}"##
    )
}

/// A mod source for custom mod lines: thorns damage, which PoB checks whatever the mod's tags,
/// two mods that are not thorns damage, and the third weapon set.
struct Lines;

impl ModSource for Lines {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let owned: String;
        let json = match line {
            "thorns" => {
                r##"{"#1":{"type":"Condition","var":"Never"},"flags":32,"keywordFlags":0,"name":"PhysicalMax","type":"BASE","value":1}"##
            }
            "increased thorns" => {
                r#"{"flags":32,"keywordFlags":0,"name":"PhysicalMax","type":"INC","value":1}"#
            }
            "chaos" => r#"{"flags":0,"keywordFlags":0,"name":"ChaosMin","type":"BASE","value":1}"#,
            "Grants Skill: Parry" => {
                r#"{"flags":0,"keywordFlags":0,"name":"ExtraSkill","type":"LIST","value":{"level":1,"skillId":"ParryPlayer"}}"#
            }
            "Grants Skill: Raise Shield" => {
                r#"{"flags":0,"keywordFlags":0,"name":"ExtraSkill","type":"LIST","value":{"level":1,"skillId":"ShieldBlockPlayer"}}"#
            }
            "grants spark" | "Adds 4 to 6 Fire Damage" => {
                r#"{"flags":0,"keywordFlags":0,"name":"ExtraSkill","type":"LIST","value":{"level":5,"skillId":"SparkPlayer"}}"#
            }
            "third set" => {
                r#"{"flags":0,"keywordFlags":0,"name":"AdditionalWeaponSet","type":"FLAG","value":true}"#
            }
            "disable skills" => {
                r#"{"flags":0,"keywordFlags":0,"name":"DisableSkill","type":"FLAG","value":true}"#
            }
            "enable skills" => {
                r#"{"flags":0,"keywordFlags":0,"name":"EnableSkill","type":"FLAG","value":true}"#
            }
            "bonestorm minimum stage" => {
                r#"{"flags":0,"keywordFlags":0,"name":"Multiplier:BonestormMinimumStage","type":"BASE","value":2}"#
            }
            "contagion debuff" => {
                owned = global_effect("Multiplier:ChaosDebuff", 2, "Debuff", "Contagion");
                &owned
            }
            "aura radius" => {
                r##"{"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{"mod":{"#1":{"effectName":"Aura","effectType":"Buff","type":"GlobalEffect"},"flags":0,"keywordFlags":0,"name":"SkillData","type":"LIST","value":{"key":"radius","value":5}}}}"##
            }
            "aura life" => {
                owned = global_effect("Life", 3, "Buff", "Aura");
                &owned
            }
            "other life" => {
                owned = global_effect("Life", 1, "Buff", "Other");
                &owned
            }
            "gemling quality" => {
                r#"{"flags":0,"keywordFlags":0,"name":"GemlingQuality","type":"FLAG","value":true}"#
            }
            "hollow palm" => {
                r#"{"flags":0,"keywordFlags":0,"name":"Keystone","type":"LIST","value":"Hollow Palm Technique"}"#
            }
            "two projectiles" => {
                r#"{"flags":0,"keywordFlags":0,"name":"ProjectileCount","type":"BASE","value":2}"#
            }
            "doubled projectiles" => {
                r#"{"flags":0,"keywordFlags":0,"name":"ProjectileCount","type":"MORE","value":100}"#
            }
            "quarter stage per projectile" => {
                r#"{"flags":0,"keywordFlags":0,"name":"MaxStagesPerAdditionalProjectile","type":"BASE","value":0.25}"#
            }
            _ => return Ok(None),
        };
        let modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
        Ok(Some(ParseResult {
            mods: Some(vec![modifier]),
            extra: None,
        }))
    }
}

/// A Witch with the groups `skills`, main group 1, the custom mod lines `lines` and the items
/// `items`.
fn witch_with_lines(skills: &str, lines: &str, items: &str) -> Build {
    let config = format!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1"><CustomModifierBlock enabled="true" title="T">{lines}</CustomModifierBlock></ConfigSet></Config>{items}"#
    );
    witch(skills, "1", &config)
}

#[test]
fn skill_setup_stage_reports_thorns_damage_in_the_mod_db_whatever_its_tags() {
    let fireball = r#"<Skill><Gem skillId="FireballPlayer" level="1" quality="0"/></Skill>"#;
    for (lines, want) in [
        ("thorns", &["skills.thorns"][..]),
        ("increased thorns\nchaos", &[]),
    ] {
        let build = witch_with_lines(fireball, lines, "");
        assert_eq!(stage_mechanics(&build, &Lines), want, "{lines}");
    }
}

#[test]
fn skill_setup_reports_a_saved_thorns_group_and_thorns_gems_of_dropped_groups() {
    let thorns_group =
        r#"<Skill source="Thorns"><Gem skillId="FireballPlayer" level="1"/></Skill>"#;
    let dropped = r#"<Skill source="Tree:1" enabled="true"><Gem skillId="ScavengedPlatingPlayer" level="1"/></Skill>"#;
    for groups in [thorns_group, dropped] {
        let setup = setup(&brinerot_with(groups, "1"));
        assert_eq!(group_skills(&setup), [["BrinerotConduitPlayer"]]);
        assert!(
            setup.skills().unsupported().contains(&"skills.thorns"),
            "{groups}"
        );
    }
}

#[test]
fn skill_setup_reports_a_third_set_group_only_when_the_player_has_a_third_set() {
    let groups = r#"<Skill><Gem skillId="FireballPlayer" level="1" quality="0"/></Skill>
        <Skill enabled="true" set1="false" set2="false" set3="true"><Gem skillId="ArcPlayer" level="1" quality="0"/></Skill>"#;
    let contexts: &[&str] = &["skills.weapon_set_contexts"];
    for (lines, want) in [("third set", contexts), ("", &[])] {
        let build = witch_with_lines(groups, lines, "");
        assert_eq!(stage_mechanics(&build, &Lines), want, "{lines:?}");
    }
    let active_third = r#"<Items activeItemSet="1"><ItemSet id="1" weaponSet="3"/></Items>"#;
    let main_off_third = r#"<Skill set3="false"><Gem skillId="FireballPlayer" level="1" quality="0"/></Skill>
        <Skill enabled="true" set1="false" set2="false" set3="true"><Gem skillId="ArcPlayer" level="1" quality="0"/></Skill>"#;
    let build = witch_with_lines(main_off_third, "", active_third);
    assert_eq!(setup(&build).skills().weapon_set(), 1.0);
    assert_eq!(stage_mechanics(&build, &Lines), contexts);
}

/// `xml` with a buckler granting Spark in the slot `slot`, as item 3. The buckler also grants
/// Parry as a default attack in the slot's weapon set.
fn spark_buckler_in(xml: &str, slot: &str) -> String {
    let buckler = "Rarity: RARE\nA\nLeather Buckler\nImplicits: 0\ngrants spark";
    item_in(xml, buckler, slot)
}

/// `xml` with the item `text` in the slot `slot`, as item 3.
fn item_in(xml: &str, text: &str, slot: &str) -> String {
    let item = format!("<Item id=\"3\">{text}</Item>");
    let empty = format!(r#"itemId="0" itemPbURL="" name="{slot}""#);
    let held = format!(r#"itemId="3" itemPbURL="" name="{slot}""#);
    xml.replacen("<ItemSet ", &format!("{item}<ItemSet "), 1)
        .replacen(&empty, &held, 1)
}

#[test]
fn skill_setup_reports_items_granting_skills_in_other_weapon_sets_and_item_groups() {
    let unsupported = |build: &Build| {
        let setup = resolve(build, &DATA, &Lines, &mut RequestBudget::default()).unwrap();
        setup.skills().unsupported().to_vec()
    };
    let swap = maces("", |xml| spark_buckler_in(&xml, "Weapon 2 Swap"));
    assert_eq!(
        unsupported(&swap),
        ["skills.weapon_set_contexts", "skills.item_granted"]
    );
    let third = maces("", |xml| spark_buckler_in(&xml, "Weapon 2 Set 3"));
    assert!(unsupported(&third).is_empty());
    let block = r#"<ConfigSet id="1"><CustomModifierBlock enabled="true" title="T">third set</CustomModifierBlock>"#;
    let third_set = maces("", |xml| {
        spark_buckler_in(&xml, "Weapon 2 Set 3").replacen(r#"<ConfigSet id="1">"#, block, 1)
    });
    assert_eq!(
        stage_mechanics(&third_set, &Lines),
        ["skills.weapon_set_contexts", "skills.item_granted"]
    );
    let group = r#"<Skill source="Item:3:A, Leather Buckler" slot="Weapon 2 Swap"><Gem skillId="SparkPlayer" level="1"/></Skill>"#;
    assert_eq!(
        unsupported(&maces(group, |xml| xml)),
        ["skills.item_granted"]
    );
}

#[test]
fn skill_setup_implicit_line_of_a_default_attack_grants_no_item_skill() {
    let with_buckler = |rest: &str| {
        maces("", |xml| {
            xml.replacen(
                "Rarity: NORMAL\nJade Club\nQuality: 0\nLevelReq: 49\nImplicits: 0",
                &format!("Rarity: RARE\nA\nLeather Buckler\n{rest}"),
                1,
            )
        })
    };
    let implicit = with_buckler("Implicits: 1\nGrants Skill: Parry");
    let other = with_buckler("Implicits: 1\nGrants Skill: Parry\nGrants Skill: Raise Shield");
    assert!(mechanics_of(&implicit, &Lines, "setup.items").is_empty());
    assert_eq!(
        mechanics_of(&other, &Lines, "setup.items"),
        ["skills.item_granted"]
    );
    let setup = resolve(&implicit, &DATA, &Lines, &mut RequestBudget::default()).unwrap();
    assert_eq!(
        group_skills(&setup),
        [["Melee1HMacePlayer"], ["ParryPlayer"]]
    );
}

#[test]
fn skill_setup_reports_a_socketed_rune_granting_a_skill_in_another_weapon_set() {
    let club = |rune_line: &str| {
        format!(
            "Rarity: RARE\nA\nWooden Club\nSockets: S\nRune: Lesser Desert Rune\nImplicits: 1\n{rune_line}"
        )
    };
    let unsupported = |text: &str| {
        let build = maces("", |xml| item_in(&xml, text, "Weapon 1 Swap"));
        let setup = resolve(&build, &DATA, &Lines, &mut RequestBudget::default()).unwrap();
        setup.skills().unsupported().to_vec()
    };
    let rune = club("{enchant}{rune}Adds 4 to 6 Fire Damage");
    assert_eq!(
        unsupported(&rune),
        ["skills.weapon_set_contexts", "skills.item_granted"]
    );
    let empty = "Rarity: RARE\nA\nWooden Club\nImplicits: 0";
    assert_eq!(unsupported(empty), ["skills.weapon_set_contexts"]);
}

#[test]
fn skill_setup_reports_a_third_set_default_attack_only_when_the_player_has_a_third_set() {
    let contexts: &[&str] = &["skills.weapon_set_contexts"];
    for (lines, want) in [("third set", contexts), ("", &[])] {
        let block = format!(
            r#"<ConfigSet id="1"><CustomModifierBlock enabled="true" title="T">{lines}</CustomModifierBlock>"#
        );
        let build = maces("", |xml| {
            maces_in(&xml, "Set 3").replacen(r#"<ConfigSet id="1">"#, &block, 1)
        });
        assert!(setup(&build).skills().groups().is_empty());
        assert_eq!(stage_mechanics(&build, &Lines), want, "{lines:?}");
    }
}

/// The mote counts of `build`, as (strength, dexterity, intelligence).
fn motes(build: &Build) -> (f64, f64, f64) {
    let motes = setup(build).skills().motes();
    (motes.strength, motes.dexterity, motes.intelligence)
}

#[test]
fn skill_setup_counts_motes_per_gem_as_pob_does() {
    let two_attributes = r#"<Skill><Gem skillId="ArcticCyclonePlayer" level="1"/></Skill>"#;
    let multi_effect = format!(r#"<Skill><Gem {ANCESTRAL_CRY}/></Skill>"#);
    let disabled_main =
        r#"<Skill enabled="false"><Gem skillId="FireballPlayer" level="1"/></Skill>"#;
    for (groups, want) in [
        (two_attributes, (4.0, 4.0, 3.0)),
        (&multi_effect, (5.0, 3.0, 3.0)),
        (disabled_main, (3.0, 3.0, 5.0)),
    ] {
        assert_eq!(motes(&witch(groups, "1", "")), want, "{groups}");
    }
    let tree_group = r#"<Skill source="Tree:635"><Gem skillId="BrinerotConduitPlayer" level="1"/>
        <Gem skillId="FireballPlayer" level="1"/></Skill>"#;
    assert_eq!(motes(&brinerot_with(tree_group, "1")), (3.0, 3.0, 5.0));
    let own_barrier = r#"<Skill><Gem skillId="VirtuousBarrierPlayer" level="1"/>
        <Gem skillId="FireballPlayer" level="1"/></Skill>"#;
    let build = with_skills(GRANTS_BARRIER, own_barrier, "1");
    assert_eq!(
        group_skills(&setup(&build)),
        [
            vec!["VirtuousBarrierPlayer", "FireballPlayer"],
            vec!["VirtuousBarrierPlayer"]
        ]
    );
    assert_eq!(motes(&build), (3.0, 3.0, 5.0));
}

const MANA_FLARE: &str = r#"<Gem gemId="Metadata/Items/Gems/SupportGemManaFlare" level="1"/>"#;

#[test]
fn skill_setup_context_versions_follow_the_skills_their_support_supports() {
    let fireball = r#"<Gem skillId="FireballPlayer" level="1"/>"#;
    let boneshatter = r#"<Gem skillId="BoneshatterPlayer" level="1"/>"#;
    for (gems, want) in [
        (
            fireball,
            &["FireballPlayer", "TriggeredManaFlarePlayer"][..],
        ),
        (
            boneshatter,
            &["BoneshatterPlayer", "TriggeredManaFlareAttackPlayer"],
        ),
        (
            r#"<Gem skillId="FortifyingCryPlayer" level="1"/>"#,
            &[
                "FortifyingCryPlayer",
                "FortifyingCryShockwavePlayer",
                "TriggeredManaFlarePlayer",
            ],
        ),
        (
            &format!("{fireball}{boneshatter}"),
            &[
                "FireballPlayer",
                "BoneshatterPlayer",
                "TriggeredManaFlarePlayer",
                "TriggeredManaFlareAttackPlayer",
            ],
        ),
    ] {
        let (ids, _, unsupported) = effects(&format!("<Skill>{gems}{MANA_FLARE}</Skill>"));
        assert_eq!(ids, want, "{gems}");
        assert_eq!(unsupported, ["skills.support_effects"], "{gems}");
    }
}

#[test]
fn skill_setup_stage_records_the_best_of_two_copies_of_a_support() {
    let flare = |quality: &str| MANA_FLARE.replace("/>", &format!(r#" quality="{quality}"/>"#));
    let group = format!(
        r#"<Skill><Gem skillId="FireballPlayer" level="1"/>{}{}</Skill>"#,
        flare("5"),
        flare("10")
    );
    let build = with_skills(GRANTS_BARRIER, &group, "1");
    let envs = run_setup(&build);
    let state = envs.get(PassEnv::Main);
    let fireball = &state.effects()[0];
    let [best] = &*fireball.supports else {
        panic!("one support: {:?}", fireball.supports);
    };
    assert_eq!((best.support, best.level, best.quality), (1, 1.0, 14.0));
}

#[test]
fn skill_setup_stage_reports_tied_copies_of_a_support_without_quality_after_gem_properties() {
    let flare = |quality: &str| MANA_FLARE.replace("/>", &format!("{quality}/>"));
    for (second, want) in [(r#" quality="0""#, false), ("", true)] {
        let group = format!(
            r#"<Skill><Gem skillId="FireballPlayer" level="1"/>{}{}</Skill>"#,
            flare(r#" quality="0""#),
            flare(second)
        );
        let build = witch(&group, "1", "");
        let resolved = setup(&build).skills().unsupported().to_vec();
        assert!(!resolved.contains(&"skills.gem_quality"), "{second}");
        let staged = stage_mechanics(&build, DATA.oracle());
        assert_eq!(staged.contains(&"skills.gem_quality"), want, "{second}");
    }
    let group = format!(
        r#"<Skill><Gem skillId="FireballPlayer" level="1"/>{}{}</Skill>"#,
        flare(r#" quality="0""#),
        flare("")
    );
    let build = witch_with_lines(&group, "+5% to Quality of all Skills", "");
    let staged = stage_mechanics(&build, DATA.oracle());
    assert!(!staged.contains(&"skills.gem_quality"), "{staged:?}");
}

#[test]
fn skill_setup_stage_clamps_a_support_level_raised_by_gem_properties() {
    let group = r#"<Skill><Gem skillId="FireballPlayer" level="1"/>
        <Gem gemId="Metadata/Items/Gem/SupportGemAdmixture" level="1"/></Skill>"#;
    let build = witch_with_lines(group, "+1 to Level of all Chaos Skills", "");
    let envs = run_setup(&build);
    let state = envs.get(PassEnv::Main);
    let [support] = &*state.effects()[0].supports else {
        panic!("one support: {:?}", state.effects());
    };
    assert_eq!((support.support, support.level), (0, 1.0));
}

/// The active skill of each effect of a Witch with the groups `skills`, main group 1 and the
/// custom mod lines `lines`, and the default skill.
fn active_skills(skills: &str, lines: &str) -> (Vec<ActiveSkill>, Option<ActiveSkill>) {
    let envs = run_with(&witch_with_lines(skills, lines, ""), &Lines);
    let state = envs.get(PassEnv::Main);
    let effects = state.effects().iter().map(|e| e.skill.clone()).collect();
    (effects, state.default_skill().cloned())
}

fn one_skill(gem: &str, lines: &str) -> ActiveSkill {
    let group = format!(r#"<Skill><Gem skillId="{gem}" level="1" quality="0"/></Skill>"#);
    let (skills, default) = active_skills(&group, lines);
    assert!(default.is_none());
    let [skill] = &*skills else {
        panic!("one skill: {skills:?}");
    };
    skill.clone()
}

fn flag_names(skill: &ActiveSkill) -> Vec<&str> {
    skill.flags.iter().collect()
}

#[test]
fn active_skill_of_a_spell_has_cast_flags_and_no_weapon_flags() {
    let fireball = one_skill("FireballPlayer", "");
    assert_eq!(&*fireball.id, "FireballPlayer");
    assert_eq!(fireball.disabled, None);
    let flags = flag_names(&fireball);
    assert!(
        flags.contains(&"hit") && flags.contains(&"selfCast"),
        "{flags:?}"
    );
    assert!(!flags.contains(&"weapon1Attack"), "{flags:?}");
    assert_eq!(fireball.weapon_flags, [ModFlags::empty(); 2]);
    let cast = ModFlags::HIT | ModFlags::CAST | ModFlags::SPELL;
    assert!(
        fireball.mod_flags.contains(cast),
        "{:?}",
        fireball.mod_flags
    );
    assert!(
        fireball
            .keyword_flags
            .contains(KeywordFlags::SPELL | KeywordFlags::HIT)
    );
}

#[test]
fn active_skill_of_an_unarmed_attack_attacks_with_the_main_hand_or_both_with_hollow_palm() {
    let palm = one_skill("CracklingPalmPlayer", "");
    assert_eq!(palm.weapon_flags, [ModFlags::UNARMED, ModFlags::empty()]);
    let flags = flag_names(&palm);
    assert!(flags.contains(&"weapon1Attack") && !flags.contains(&"weapon2Attack"));
    assert!(palm.mod_flags.contains(ModFlags::ATTACK | ModFlags::HIT));
    let hollow = one_skill("CracklingPalmPlayer", "hollow palm");
    assert_eq!(hollow.weapon_flags, [ModFlags::UNARMED; 2]);
    let flags = flag_names(&hollow);
    assert!(flags.contains(&"weapon2Attack") && flags.contains(&"bothWeaponAttack"));
}

#[test]
fn active_skill_of_a_quarterstaff_attack_is_usable_unarmed_only_with_hollow_palm() {
    let thunder = one_skill("FallingThunderPlayer", "");
    assert_eq!(thunder.disabled, Some(DisableReason::MainHand));
    let hollow = one_skill("FallingThunderPlayer", "hollow palm");
    assert_eq!(hollow.disabled, None);
    assert_eq!(hollow.weapon_flags, [ModFlags::UNARMED; 2]);
}

#[test]
fn active_skill_without_a_usable_weapon_is_disabled_with_only_the_disable_flag() {
    let boneshatter = one_skill("BoneshatterPlayer", "");
    assert_eq!(boneshatter.disabled, Some(DisableReason::MainHand));
    assert_eq!(flag_names(&boneshatter), ["disable"]);
}

#[test]
fn active_skill_without_a_shield_is_disabled_with_only_the_disable_flag() {
    let cry = r#"<Skill><Gem skillId="FortifyingCryPlayer" level="1" quality="0"/></Skill>"#;
    let (skills, _) = active_skills(cry, "");
    let got: Vec<_> = (skills.iter())
        .map(|skill| (&*skill.id, skill.disabled, flag_names(skill)))
        .collect();
    let disabled = |id| (id, Some(DisableReason::RequiresShield), vec!["disable"]);
    assert_eq!(
        got,
        [
            disabled("FortifyingCryPlayer"),
            disabled("FortifyingCryShockwavePlayer")
        ]
    );
}

#[test]
fn active_skill_of_a_concoction_replaces_the_unarmed_attack_with_its_own_attack_time() {
    for lines in ["", "hollow palm"] {
        let concoction = one_skill("ExplosiveConcoctionPlayer", lines);
        assert_eq!(concoction.disabled, None, "{lines}");
        let flags = flag_names(&concoction);
        assert!(
            flags.contains(&"replaceUnarmed") && flags.contains(&"weapon1Attack"),
            "{lines}: {flags:?}"
        );
        assert!(!flags.contains(&"weapon2Attack"), "{lines}: {flags:?}");
        assert_eq!(concoction.weapon_flags, [ModFlags::empty(); 2], "{lines}");
        let calc = one_skill_calc("ExplosiveConcoctionPlayer", lines, "");
        assert_eq!(calc.data.number("attackTime"), Some(714.0), "{lines}");
    }
    let palm = one_skill("CracklingPalmPlayer", "");
    assert!(!flag_names(&palm).contains(&"replaceUnarmed"));
    let calc = one_skill_calc("CracklingPalmPlayer", "", "");
    assert_eq!(calc.data.number("attackTime"), None);
}

#[test]
fn active_skill_fake_hit_ailment_of_its_stats_replaces_that_of_its_base_flags() {
    let toxins = one_skill("ReleaseToxinsPlayer", "");
    assert_eq!(toxins.disabled, None);
    let flags = flag_names(&toxins);
    assert!(
        flags.contains(&"fakeHit") && flags.contains(&"gasCloudPoison"),
        "{flags:?}"
    );
    assert_eq!(toxins.fake_hit_ailment.as_deref(), Some("Poison"));
    let incinerate = one_skill("IncineratePlayer", "");
    assert_eq!(incinerate.fake_hit_ailment.as_deref(), Some("Ignite"));
    let fireball = one_skill("FireballPlayer", "");
    assert_eq!(fireball.fake_hit_ailment, None);
}

#[test]
fn active_skill_that_throws_or_is_triggered_by_a_trap_has_the_trap_keyword() {
    let group = r#"<Skill><Gem skillId="FireTrapThrowPlayer" level="1" quality="0"/></Skill>"#;
    let (skills, _) = active_skills(group, "");
    let got: Vec<_> = (skills.iter())
        .map(|skill| (&*skill.id, skill.keyword_flags.contains(KeywordFlags::TRAP)))
        .collect();
    assert_eq!(
        got,
        [("FireTrapPlayer", true), ("FireTrapThrowPlayer", true)]
    );
    assert!(skills.iter().all(|skill| !skill.flags.contains("trap")));
    let fireball = one_skill("FireballPlayer", "");
    assert!(!fireball.keyword_flags.contains(KeywordFlags::TRAP));
}

#[test]
fn skill_calc_takes_its_levels_attack_times_unless_disabled() {
    let times = |gem, lines| {
        let calc = one_skill_calc(gem, lines, "");
        let data = &calc.data;
        let times = (
            data.number("attackTime"),
            data.number("additionalAttackTime"),
        );
        (calc.flags.contains("disable"), times)
    };
    let hand = "HandOfChayulaPlayer";
    assert_eq!(times(hand, "hollow palm"), (false, (None, Some(0.5))));
    assert_eq!(times(hand, ""), (true, (None, None)));
    let redirection = "RedirectionPlayer";
    assert_eq!(
        times(redirection, "hollow palm"),
        (false, (Some(750.0), None))
    );
    assert_eq!(times(redirection, ""), (true, (None, None)));
}

#[test]
fn active_skill_of_a_quarterstaff_with_hollow_palm_reports_its_added_damage() {
    for (gem, lines, want) in [
        ("HandOfChayulaPlayer", "hollow palm", true),
        ("CracklingPalmPlayer", "hollow palm", false),
        ("HandOfChayulaPlayer", "", false),
    ] {
        let group = format!(r#"<Skill><Gem skillId="{gem}" level="1" quality="0"/></Skill>"#);
        let build = witch_with_lines(&group, lines, "");
        let reported = stage_mechanics(&build, &Lines).contains(&"skills.hollow_palm_damage");
        assert_eq!(reported, want, "{gem} {lines}");
    }
}

#[test]
fn skill_mod_list_max_stages_grow_by_the_stages_of_each_additional_projectile() {
    let source = Some(Source::new("Additional Projectiles"));
    for (lines, want) in [
        ("", 0.0),
        ("two projectiles", 2.0),
        ("doubled projectiles", 1.0),
        ("two projectiles\nquarter stage per projectile", 2.0),
    ] {
        let group = r#"<Skill><Gem skillId="CrushingEarthPlayer" level="1" quality="0"/></Skill>"#;
        let envs = run_with(&witch_with_lines(group, lines, ""), &Lines);
        let state = envs.get(PassEnv::Main);
        let list = state
            .skill_mods(&state.effects()[0].skill.mod_list)
            .unwrap();
        let name = ModName::from_pob("Multiplier:CrushingEarthMaxStages");
        let added: Vec<_> = (list.iter())
            .filter(|m| m.name == name && m.source == source)
            .map(|m| (m.kind, m.value.clone()))
            .collect();
        assert_eq!(added, [(ModKind::Base, ModValue::Number(want))], "{lines}");
    }
}

#[test]
fn active_skill_is_disabled_by_disable_skill_unless_enable_skill() {
    let disabled = one_skill("FireballPlayer", "disable skills");
    assert_eq!(disabled.disabled, Some(DisableReason::Disabled));
    assert_eq!(flag_names(&disabled), ["disable"]);
    let enabled = one_skill("FireballPlayer", "disable skills\nenable skills");
    assert_eq!(enabled.disabled, None);
}

#[test]
fn active_skill_default_is_the_unarmed_melee_skill_when_there_is_no_main_skill() {
    let (skills, default) = active_skills("", "");
    assert!(skills.is_empty());
    let default = default.expect("a default skill");
    assert_eq!(&*default.id, "MeleeUnarmedPlayer");
    assert_eq!(default.weapon_flags[0], ModFlags::UNARMED);
    assert_eq!(default.disabled, None);
}

#[test]
fn active_skill_of_a_gem_without_quality_is_reported() {
    let group = r#"<Skill><Gem skillId="FireballPlayer" level="1"/></Skill>"#;
    let build = witch(group, "1", "");
    assert!(stage_mechanics(&build, DATA.oracle()).contains(&"skills.instance_stats"));
}

#[test]
fn skill_setup_alt_quality_comes_from_an_allocated_gemling_quality_node() {
    let without = run_setup(&fixture(GRANTS_BARRIER, |xml| xml));
    assert_eq!(
        without.get(PassEnv::Main).alt_quality(),
        AltQuality::Without
    );
    let thaumaturgy = |xml: String| xml.replace(r#"60287""#, r#"60287,45248,14429""#);
    let with = run_setup(&fixture(GRANTS_BARRIER, thaumaturgy));
    assert_eq!(with.get(PassEnv::Main).alt_quality(), AltQuality::With);
}

#[test]
fn skill_setup_alt_quality_ignores_a_gemling_quality_custom_mod() {
    let fireball = r#"<Skill><Gem skillId="FireballPlayer" level="1" quality="0"/></Skill>"#;
    let envs = run_with(&witch_with_lines(fireball, "gemling quality", ""), &Lines);
    assert_eq!(envs.get(PassEnv::Main).alt_quality(), AltQuality::Without);
}

/// The canonical encoding of each mod of `mods`, sorted: PoB merges a stat set's stats in an
/// order that varies per process, so only the multiset is fixed (design note 0014 §4).
fn mod_multiset<'m>(mods: impl IntoIterator<Item = &'m Modifier>) -> Vec<String> {
    let mut encoded: Vec<String> = mods
        .into_iter()
        .map(|m| canon::encode(&canon::CanonValue::from(m)))
        .collect();
    encoded.sort_unstable();
    encoded
}

/// Each player skill captured at `offence.entry` in the trace of fixture `id`, by granted
/// effect id, with the mods of its base skill ModList layer: the layer whose parent is the
/// player's ModDb.
fn traced_skill_mod_lists(id: &str) -> Vec<(String, Vec<Modifier>)> {
    let trace: serde_json::Value =
        serde_json::from_slice(&fs::read(golden_dir(id).join("trace.json")).unwrap()).unwrap();
    let objects = &trace["objects"];
    let object = |reference: &serde_json::Value| {
        let reference = reference.as_str().unwrap();
        &objects[reference.strip_prefix("object:").unwrap()]
    };
    let mut skills: Vec<(String, Vec<Modifier>)> = Vec::new();
    for capture in trace["captures"].as_array().unwrap() {
        let refs = &capture["state"]["refs"];
        let (Some(skill), Some(list)) = (
            refs["/skill/cfg/skillGrantedEffect"].as_str(),
            refs.get("/skill/modList"),
        ) else {
            continue;
        };
        let mut layer = object(list);
        while layer["refs"].get("/parent").is_some()
            && object(&layer["refs"]["/parent"])["class"] == "ModList"
        {
            layer = object(&layer["refs"]["/parent"]);
        }
        if layer["refs"]["/actor"] != "actor:player" {
            continue;
        }
        let id = skill.strip_prefix("skill:").unwrap().to_owned();
        if skills.iter().any(|(seen, _)| *seen == id) {
            continue;
        }
        let data = layer["data"].as_object().unwrap();
        let mut slots: Vec<(usize, &serde_json::Value)> = data
            .iter()
            .filter_map(|(key, value)| Some((key.strip_prefix('#')?.parse().ok()?, value)))
            .collect();
        slots.sort_unstable_by_key(|&(slot, _)| slot);
        let mods = slots
            .into_iter()
            .map(|(_, value)| {
                let bytes = serde_json::to_vec(value).unwrap();
                Modifier::try_from(&canon::decode(&bytes).unwrap()).unwrap()
            })
            .collect();
        skills.push((id, mods));
    }
    skills
}

/// The opted-in trace.v2 fixtures without items, whose skills the engine builds as PoB does.
fn traced_fixtures_without_items() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4");
    let mut ids: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let trace = fs::read_to_string(path.join("trace.json")).unwrap_or_default();
            let build = fs::read_to_string(path.join("build.xml")).unwrap();
            trace.contains(r#""schema":"trace.v2""#) && !build.contains("<Item ")
        })
        .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
        .collect();
    ids.sort_unstable();
    ids
}

#[test]
fn skill_mod_list_of_every_traced_player_skill_matches_its_base_layer() {
    let fixtures = traced_fixtures_without_items();
    assert!(fixtures.len() >= 20, "{fixtures:?}");
    let (mut checked, mut supported, mut diverging) = (0, 0, Vec::new());
    for id in fixtures {
        let envs = run_setup(&fixture(&id, |xml| xml));
        let state = envs.get(PassEnv::Main);
        let skills: Vec<(&ActiveSkill, bool)> = state
            .effects()
            .iter()
            .map(|effect| (&effect.skill, !effect.supports.is_empty()))
            .chain(state.default_skill().map(|skill| (skill, false)))
            .collect();
        for (skill_id, traced) in traced_skill_mod_lists(&id) {
            let skill = skills.iter().find(|(skill, _)| *skill.id == *skill_id);
            let &(skill, has_support) =
                skill.unwrap_or_else(|| panic!("{id}: no skill {skill_id}"));
            supported += usize::from(has_support);
            let ours = mod_multiset(state.skill_mods(&skill.mod_list).unwrap());
            let pob = mod_multiset(&traced);
            if ours != pob {
                let only = |a: &[String], b: &[String]| -> String {
                    let only: Vec<&str> = a
                        .iter()
                        .filter(|m| !b.contains(m))
                        .map(String::as_str)
                        .collect();
                    only.join(", ")
                };
                diverging.push(format!(
                    "{id} {skill_id}: ours [{}], PoB [{}]",
                    only(&ours, &pob),
                    only(&pob, &ours)
                ));
            }
            checked += 1;
        }
    }
    assert!(checked >= 23, "{checked} skills");
    assert!(supported >= 1, "no checked skill takes a support");
    let known = PinDivergences::committed().unwrap();
    if let Err(drift) = known.check("skills.mod_list").unwrap().verify(diverging) {
        panic!("{drift}");
    }
}

/// Sets up a Witch with the `gems` group and item `lines`; returns Corrupted Cry's `GemLevel`
/// mods as (value, source), and its level.
fn corrupted_cry_level(gems: &str, lines: &str) -> (Vec<(f64, String)>, f64) {
    let build = witch_with_lines(&format!("<Skill>{gems}</Skill>"), lines, "");
    let envs = run_setup(&build);
    let state = envs.get(PassEnv::Main);
    let effects = state.effects();
    let cry = effects
        .iter()
        .find(|effect| &*effect.skill.id == "TriggeredCorruptingCryPlayer")
        .unwrap_or_else(|| panic!("no Corrupted Cry: {effects:?}"));
    let name = ModName::from_pob("GemLevel");
    let levels = state
        .skill_mods(&cry.skill.mod_list)
        .unwrap()
        .iter()
        .filter(|m| m.name == name)
        .map(|m| match (&m.value, &m.source) {
            (ModValue::Number(value), Some(source)) => (*value, source.as_str().to_owned()),
            _ => panic!("{m:?}"),
        })
        .collect();
    (levels, cry.level)
}

#[test]
fn skill_mod_list_granted_skill_of_a_support_gem_inherits_the_supported_skills_level() {
    let cry = |level: &str, corrupt: &str| {
        format!(
            r#"<Gem skillId="InfernalCryPlayer" level="{level}" corruptLevel="{corrupt}" quality="0"/>"#
        )
    };
    let support = r#"<Gem gemId="Metadata/Items/Gems/SupportGemCorruptingCry" variantId="CorruptingCrySupport" level="1" quality="0" enableGlobal1="true" enableGlobal2="true"/>"#;
    let fireball = r#"<Gem skillId="FireballPlayer" level="20" quality="0"/>"#;
    let inherited = |level: f64| (vec![(level, "Inherited Max Level".to_owned())], level);
    for (name, gems, lines, want) in [
        (
            "the supported skill's level",
            format!("{}{support}", cry("20", "0")),
            "",
            inherited(20.0),
        ),
        (
            "a support listed before the skill it supports",
            format!("{support}{}", cry("20", "0")),
            "",
            inherited(20.0),
        ),
        (
            "the supported skill's level without its corruption",
            format!("{}{support}", cry("20", "1")),
            "",
            inherited(20.0),
        ),
        (
            "the supported skill's validated level without its corruption",
            format!("{}{support}", cry("40", "1")),
            "",
            inherited(39.0),
        ),
        (
            "the support gem's level when it supports no skill",
            format!("{fireball}{support}"),
            "",
            (vec![(1.0, "Max Level".to_owned())], 1.0),
        ),
        (
            "the level of the skill that takes this support, not of one that takes another",
            format!(
                r#"<Gem skillId="FireballPlayer" level="5" quality="0"/><Gem skillId="SupportControlledDestructionPlayer" level="1" quality="0"/>{}{}"#,
                cry("15", "0"),
                support.replace(r#"quality="0""#, r#"quality="3""#)
            ),
            "",
            inherited(15.0),
        ),
        (
            "the supported skill's level after gem property level mods",
            format!("{}{support}", cry("15", "0")),
            "+1 to Level of all Fire Skills",
            inherited(16.0),
        ),
    ] {
        assert_eq!(corrupted_cry_level(&gems, lines), want, "{name}");
    }
}

#[test]
fn skill_mod_list_of_a_granted_skill_gives_pobs_corrupted_blood_from_its_offence_entry() {
    let id = "offence-corrupted-blood-cry-warrior-l50";
    let envs = run_setup(&fixture(id, |xml| xml));
    let state = envs.get(PassEnv::Main);
    let cry = (state.effects().iter())
        .find(|effect| &*effect.skill.id == "TriggeredCorruptingCryPlayer")
        .unwrap();
    let ours = state.skill_mods(&cry.skill.mod_list).unwrap().to_vec();
    let trace = fs::read(golden_dir(id).join("trace.json")).unwrap();
    let entry = (parse_trace_captures(&trace).unwrap().into_iter())
        .map(|instance| instance.key)
        .find(|key| key.point.as_str() == "offence.entry" && key.pass.as_str() == "main")
        .unwrap();
    let mut checkpoint = checkpoint_with(&trace, &entry, &DATA).unwrap();
    checkpoint.skill.as_mut().unwrap().layers[0].mods = ours;
    let mut injected = ctx_from_checkpoint(&checkpoint, Precision::new(2).unwrap()).unwrap();
    let stage = SkillStats::new(&DATA);
    let invocation = InvocationId {
        stage: stage.id(),
        actor: ActorRef::Player,
        skill: injected.skill().cloned(),
        hand: None,
        pass: PassKind::Main,
        occurrence: entry.occurrence,
    };
    stage
        .run(&mut injected.ctx(&stage, &invocation), &invocation)
        .unwrap();
    let stats = injected.state().stats(ActorRef::Player).unwrap();
    assert_eq!(stats.get(OutStat::CorruptedBlood), Some(14580.0));
}

#[test]
fn skill_mod_list_adds_gem_global_mods_of_matched_gem_properties_after_the_gem_mods() {
    let name = |m: &Modifier| m.name.clone();
    let line = "+1 to Level of all Chaos Skills";
    for (gem, matched) in [("ContagionPlayer", true), ("FireballPlayer", false)] {
        let group = format!(r#"<Skill><Gem skillId="{gem}" level="1" quality="0"/></Skill>"#);
        let envs = run_setup(&witch_with_lines(&group, line, ""));
        let state = envs.get(PassEnv::Main);
        let [effect] = state.effects() else {
            panic!("one effect: {:?}", state.effects());
        };
        let list = state.skill_mods(&effect.skill.mod_list).unwrap();
        let names: Vec<ModName> = list.iter().map(name).collect();
        let quality = names
            .iter()
            .position(|n| *n == ModName::from_pob("GemQuality"));
        let global = names
            .iter()
            .position(|n| *n == ModName::from_pob("GemGlobalLevel"));
        if !matched {
            assert_eq!(global, None, "{gem}");
            continue;
        }
        assert_eq!(global, quality.map(|q| q + 1), "{gem}: {names:?}");
        let global = &list[global.unwrap()];
        assert_eq!(
            (global.kind, &global.value),
            (ModKind::Base, &ModValue::Number(1.0))
        );
        let snapshot = state.mods_snapshot(tc_engine::ActorRef::Player).unwrap();
        let canon::CanonValue::Object(snapshot) = snapshot else {
            panic!("{snapshot:?}");
        };
        let key = |k: &str| canon::CanonKey::Str(k.into());
        let canon::CanonValue::Array(layers) = &snapshot[&key("layers")] else {
            panic!("no layers");
        };
        let canon::CanonValue::Object(layer) = &layers[0] else {
            panic!("no layer");
        };
        let canon::CanonValue::Object(mods) = &layer[&key("mods")] else {
            panic!("no mods");
        };
        let canon::CanonValue::Array(properties) = &mods[&key("GemProperty")] else {
            panic!("no GemProperty");
        };
        let [property] = &properties[..] else {
            panic!("one GemProperty: {properties:?}");
        };
        let property = Modifier::try_from(property).unwrap();
        assert_eq!(global.source, property.source);
        assert_eq!(&*global.tags, property.tags.get(..1).unwrap_or(&[]));
    }
}

#[test]
fn skill_mod_list_global_effects_leave_for_the_skills_buffs() {
    let contagion = one_skill("ContagionPlayer", "");
    let skill = DATA.skill("ContagionPlayer").unwrap().unwrap();
    let global: Vec<&Modifier> = skill.stat_sets[0]
        .base_mods
        .iter()
        .filter(|m| canon::encode(&canon::CanonValue::from(*m)).contains("GlobalEffect"))
        .collect();
    assert!(!global.is_empty());
    let [buff] = &*contagion.buffs else {
        panic!("one buff: {:?}", contagion.buffs);
    };
    assert_eq!((&*buff.effect_type, &*buff.name), ("Debuff", "Contagion"));
    assert!(buff.from_active_skill);
    for m in global {
        assert!(buff.mods.contains(m), "{m:?}");
    }
    let envs = run_with(
        &witch_with_lines(
            r#"<Skill><Gem skillId="ContagionPlayer" level="1" quality="0"/></Skill>"#,
            "",
            "",
        ),
        &Lines,
    );
    let state = envs.get(PassEnv::Main);
    let list = state
        .skill_mods(&state.effects()[0].skill.mod_list)
        .unwrap();
    assert!(list.iter().all(|m| !buff.mods.contains(m)));
}

#[test]
fn skill_mod_list_stage_counts_are_the_saved_count_above_the_minimum_capped_by_the_maximum() {
    let base = |list: &[Modifier], name: &str| -> Vec<f64> {
        let name = ModName::from_pob(name);
        list.iter()
            .filter(|m| m.name == name)
            .map(|m| match m.value {
                ModValue::Number(value) => value,
                _ => panic!("{m:?}"),
            })
            .collect()
    };
    for (count, lines, want) in [
        ("99", "", None),
        ("0", "", Some(1.0)),
        ("2", "", Some(2.0)),
        ("0", "bonestorm minimum stage", Some(3.0)),
        ("99", "bonestorm minimum stage", None),
    ] {
        let group = format!(
            r#"<Skill><Gem skillId="BonestormPlayer" level="1" quality="0" skillStageCount="{count}"/></Skill>"#
        );
        let envs = run_with(&witch_with_lines(&group, lines, ""), &Lines);
        let state = envs.get(PassEnv::Main);
        let list = state
            .skill_mods(&state.effects()[0].skill.mod_list)
            .unwrap();
        let [max] = base(list, "Multiplier:BonestormMaxStages")[..] else {
            panic!("one MaxStages: {list:?}");
        };
        assert!(max > 3.0, "{max}");
        let stage = want.unwrap_or(max);
        assert_eq!(
            (
                base(list, "Multiplier:BonestormStage"),
                base(list, "Multiplier:BonestormStageAfterFirst")
            ),
            (vec![stage], vec![(max - 1.0).min(stage - 1.0)]),
            "{count} {lines}"
        );
    }
}

#[test]
fn skill_buffs_gather_global_effects_by_name_merging_base_mods_into_the_first() {
    let contagion = one_skill(
        "ContagionPlayer",
        "contagion debuff\naura life\naura life\nother life",
    );
    let buffs: Vec<_> = (contagion.buffs.iter())
        .map(|b| (&*b.name, &*b.effect_type, b.from_active_skill))
        .collect();
    assert_eq!(
        buffs,
        [
            ("Contagion", "Debuff", true),
            ("Aura", "Buff", false),
            ("Other", "Buff", false)
        ]
    );
    let summary = |buff: usize| -> Vec<(String, ModValue, Option<String>)> {
        (contagion.buffs[buff].mods.iter())
            .map(|m| {
                let source = m.source.as_ref().map(|s| s.as_str().to_owned());
                (m.name.to_pob(), m.value.clone(), source)
            })
            .collect()
    };
    let debuff = summary(0);
    let chaos = debuff
        .iter()
        .find(|(name, ..)| name == "Multiplier:ChaosDebuff");
    assert_eq!(
        chaos.map(|(_, value, source)| (value, source.as_deref())),
        Some((&ModValue::Number(3.0), Some("Skill:ContagionPlayer"))),
        "{debuff:?}"
    );
    let [(name, value, _)] = &summary(1)[..] else {
        panic!("{:?}", summary(1));
    };
    assert_eq!((&**name, value), ("Life", &ModValue::Number(6.0)));
    assert_eq!(summary(2).len(), 1);
}

/// The skill of `state` with granted effect `id`: an effect's, else the default skill.
fn traced_skill<'s>(state: &'s tc_engine::State, id: &str) -> Option<&'s ActiveSkill> {
    (state.effects().iter().map(|effect| &effect.skill))
        .chain(state.default_skill())
        .find(|skill| &*skill.id == id)
}

/// `ours` with PoB's value for each data key that the skill's mods write more than one value
/// to, when PoB's is one of them and the setup reports that PoB's pick depends on its `pairs()`
/// order.
fn with_order_dependent_data(
    state: &tc_engine::State,
    skill: &ActiveSkill,
    mut ours: SkillCalcCheckpoint,
    pob: &SkillCalcCheckpoint,
) -> SkillCalcCheckpoint {
    let reported = state.diagnostics().iter().any(|d| {
        matches!(
            d.kind,
            DiagnosticKind::Unsupported {
                mechanic: "skills.stat_set_write_order"
            }
        )
    });
    if !reported {
        return ours;
    }
    let field = |table: &tc_core::model::LuaTable, name: &str| {
        table.get(&TableKey::Str(name.into())).cloned()
    };
    let written: Vec<(ModValue, ModValue)> = (state.skill_mods(&skill.mod_list).unwrap().iter())
        .filter(|m| m.name == ModName::from_pob("SkillData"))
        .filter_map(|m| match &m.value {
            ModValue::Table(table) => Some((field(table, "key")?, field(table, "value")?)),
            _ => None,
        })
        .collect();
    let mut data: BTreeMap<Box<str>, ModValue> = (ours.data.iter())
        .map(|(key, value)| (key.into(), value.clone()))
        .collect();
    for (key, value) in pob.data.iter() {
        let key_value = ModValue::Str(key.into());
        let values: Vec<_> = (written.iter())
            .filter(|(k, _)| *k == key_value)
            .map(|(_, v)| v)
            .collect();
        if values.contains(&value) && values.iter().any(|v| *v != value) {
            data.insert(key.into(), value.clone());
        }
    }
    ours.data = SkillData::try_from(data).unwrap();
    ours
}

/// Each field of `ours` that differs from `pob`, but the data, with both values.
fn calc_differences(ours: &SkillCalcCheckpoint, pob: &SkillCalcCheckpoint) -> Vec<String> {
    let mut found = Vec::new();
    let mut check = |name: &str, ours: String, pob: String| {
        if ours != pob {
            found.push(format!("{name}: ours {ours}, PoB {pob}"));
        }
    };
    check(
        "flags",
        format!("{:?}", ours.flags),
        format!("{:?}", pob.flags),
    );
    check("cfg", format!("{:?}", ours.cfg), format!("{:?}", pob.cfg));
    for at in 0..2 {
        let hand = |calc: &SkillCalcCheckpoint| format!("{:?}", calc.hands[at]);
        check(&format!("hand {at}"), hand(ours), hand(pob));
    }
    check(
        "supports",
        format!("{:?}", ours.supports),
        format!("{:?}", pob.supports),
    );
    check(
        "level",
        format!("{:?}", ours.level),
        format!("{:?}", pob.level),
    );
    check(
        "attached",
        format!("{:?}", ours.attached),
        format!("{:?}", pob.attached),
    );
    check(
        "data",
        format!("{:?}", ours.data),
        format!("{:?}", pob.data),
    );
    found
}

#[test]
fn skill_calc_of_every_traced_player_skill_matches_its_offence_entry() {
    let fixtures = traced_fixtures();
    assert_eq!(fixtures.len(), 53, "{fixtures:?}");
    let (mut checked, mut failures) = (0, Vec::new());
    for id in fixtures {
        let envs = run_setup_xml(&fixture_xml(&id));
        let state = envs.get(PassEnv::Main);
        for checkpoint in player_entries(&id) {
            let traced = checkpoint.skill.unwrap();
            let skill_id = traced.id.as_str();
            let found = traced_skill(state, skill_id).map_or_else(
                || vec!["not set up".to_owned()],
                |ours| {
                    let pob = traced.calc.unwrap();
                    let calc = SkillCalcCheckpoint::from(state.skill_calc(&ours.mod_list).unwrap());
                    calc_differences(&with_order_dependent_data(state, ours, calc, &pob), &pob)
                },
            );
            if !found.is_empty() {
                failures.push(format!("{id} {skill_id}: {}", found.join("; ")));
            }
            checked += 1;
        }
    }
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    let check = known.check("skills.calc").unwrap();
    if let Err(drift) = (check.verify(&failures)).and(check.verify_counts(&[("checked", checked)]))
    {
        panic!("{drift}");
    }
}

/// The skill calc of the one skill of a Witch with the gem `gem`, custom mod lines `lines` and
/// `config` as her config set's children.
fn one_skill_calc(gem: &str, lines: &str, config: &str) -> tc_engine::SkillCalc {
    let group = format!(r#"<Skill><Gem skillId="{gem}" level="1" quality="0"/></Skill>"#);
    let config = format!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1">{config}<CustomModifierBlock enabled="true" title="T">{lines}</CustomModifierBlock></ConfigSet></Config>"#
    );
    let envs = run_with(&witch(&group, "1", &config), &Lines);
    let state = envs.get(PassEnv::Main);
    let [effect] = state.effects() else {
        panic!("one effect: {:?}", state.effects());
    };
    state.skill_calc(&effect.skill.mod_list).unwrap().clone()
}

#[test]
fn skill_calc_slot_name_is_the_base_weapon_slot_of_the_gems_group() {
    let slot_name = |attributes: &str| {
        let group =
            format!(r#"<Skill{attributes}><Gem skillId="FireballPlayer" level="1"/></Skill>"#);
        let envs = run_with(&witch(&group, "1", ""), &Lines);
        let state = envs.get(PassEnv::Main);
        let [effect] = state.effects() else {
            panic!("one effect: {:?}", state.effects());
        };
        let calc = state.skill_calc(&effect.skill.mod_list).unwrap();
        calc.cfg().skill.slot_name.as_deref().map(str::to_owned)
    };
    let cases = [
        ("", None),
        (r#" slot="Weapon 1""#, Some("Weapon 1")),
        (r#" slot="Weapon 1 Swap""#, Some("Weapon 1")),
        (r#" slot="Weapon 2 Set 3""#, Some("Weapon 2")),
        (r#" slot="Helmet""#, Some("Helmet")),
    ];
    for (attributes, want) in cases {
        assert_eq!(slot_name(attributes).as_deref(), want, "{attributes}");
    }
    let envs = run_with(&witch("", "1", ""), &Lines);
    let unarmed = envs.get(PassEnv::Main).default_skill().unwrap();
    let calc = envs
        .get(PassEnv::Main)
        .skill_calc(&unarmed.mod_list)
        .unwrap();
    assert_eq!(calc.cfg().skill.slot_name, None);
}

#[test]
fn skill_calc_of_a_disabled_attack_keeps_its_hand_cfg_and_only_the_disable_flag() {
    let calc = one_skill_calc("CracklingPalmPlayer", "disable skills", "");
    assert_eq!(calc.flags.iter().collect::<Vec<_>>(), ["disable"]);
    let main = calc
        .hand_cfg(tc_engine::Hand::MainHand)
        .expect("a main hand cfg");
    assert!(main.flags.contains(ModFlags::UNARMED));
    let own: Vec<_> = calc.own_conditions(tc_engine::Hand::MainHand).collect();
    assert_eq!(
        own,
        [(tc_core::model::VarId::from_pob("MainHandAttack"), true)]
    );
    assert!(calc.hand_cfg(tc_engine::Hand::OffHand).is_none());
    assert_eq!((calc.level, calc.stat_set), (Some(1), Some(1)));
    assert!(calc.supports.is_empty());
}

#[test]
fn skill_calc_of_an_enabled_skill_has_the_mode_flags() {
    let calc = one_skill_calc("FireballPlayer", "", "");
    for mode in ["buffs", "combat", "effective", "spell"] {
        assert!(calc.flags.contains(mode), "{mode}");
    }
    assert!(calc.hand_cfg(tc_engine::Hand::MainHand).is_none());
}

#[test]
fn skill_calc_distance_is_the_saved_enemy_distance_else_its_placeholder() {
    let distance = |config: &str| {
        one_skill_calc("FireballPlayer", "", config)
            .cfg()
            .skill
            .distance
    };
    assert_eq!(distance(""), Some(20.0));
    let placeholder = r#"<Placeholder name="enemyDistance" number="35"/>"#;
    assert_eq!(distance(placeholder), Some(35.0));
    let input = r#"<Input name="enemyDistance" number="50"/>"#;
    assert_eq!(distance(&format!("{input}{placeholder}")), Some(50.0));
}

const IMPENDING_DOOM: &str =
    r#"<Gem gemId="Metadata/Items/Gems/SupportGemImpendingDoom" level="1"/>"#;

/// Doom Blast's level, `GemLevel` mods and whether its data says it inherits its level, in a
/// group of `gems`.
fn doom_blast(gems: &str) -> (Option<u32>, Vec<(ModValue, String)>, bool) {
    let envs = run_with(&witch(&format!("<Skill>{gems}</Skill>"), "1", ""), &Lines);
    let state = envs.get(PassEnv::Main);
    let doom_blast = state
        .effects()
        .iter()
        .find(|e| &*e.skill.id == "DoomBlastPlayer");
    let Some(effect) = doom_blast else {
        panic!("no Doom Blast");
    };
    let calc = state.skill_calc(&effect.skill.mod_list).unwrap();
    let gem_level = (state.skill_mods(&effect.skill.mod_list).unwrap().iter())
        .filter(|m| m.name.to_pob() == "GemLevel")
        .map(|m| {
            (
                m.value.clone(),
                m.source.as_ref().unwrap().as_str().to_owned(),
            )
        })
        .collect();
    (calc.level, gem_level, calc.data.truthy("inheritsGemLevel"))
}

#[test]
fn a_skill_granted_by_a_support_gem_inherits_the_level_of_the_skill_it_supports() {
    let despair = r#"<Gem skillId="DespairPlayer" level="7"/>"#;
    let inherited = |level: f64| {
        let max = (ModValue::Number(level), "Inherited Max Level".to_owned());
        (whole(level), vec![max], true)
    };
    assert_eq!(
        doom_blast(&format!("{despair}{IMPENDING_DOOM}")),
        inherited(7.0)
    );
    assert_eq!(
        doom_blast(&format!("{IMPENDING_DOOM}{despair}")),
        inherited(7.0)
    );
    let corrupted = r#"<Gem skillId="DespairPlayer" level="7" corruptLevel="2"/>"#;
    assert_eq!(
        doom_blast(&format!("{corrupted}{IMPENDING_DOOM}")),
        inherited(7.0)
    );
    let past_the_levels = r#"<Gem skillId="DespairPlayer" level="45"/>"#;
    assert_eq!(
        doom_blast(&format!("{past_the_levels}{IMPENDING_DOOM}")),
        inherited(40.0)
    );
}

#[test]
fn a_skill_granted_by_a_support_gem_keeps_its_own_level_when_nothing_takes_the_support() {
    let fireball = r#"<Gem skillId="FireballPlayer" level="7"/>"#;
    let own = (
        Some(1),
        vec![(ModValue::Number(1.0), "Max Level".to_owned())],
        false,
    );
    assert_eq!(doom_blast(&format!("{fireball}{IMPENDING_DOOM}")), own);
    assert_eq!(doom_blast(IMPENDING_DOOM), own);
}

fn whole(level: f64) -> Option<u32> {
    Some(format!("{level}").parse().unwrap())
}

#[test]
fn skill_data_takes_a_global_effects_skill_data_mod_before_the_effect_leaves_the_list() {
    let calc = one_skill_calc("FireballPlayer", "aura radius", "");
    assert_eq!(calc.data.get("radius"), Some(&ModValue::Number(5.0)));
}

#[test]
fn a_spectre_or_companion_skill_reports_its_minions_and_raise_zombie_has_one() {
    let one = |gem: &str| {
        witch(
            &format!(r#"<Skill><Gem skillId="{gem}" level="1"/></Skill>"#),
            "1",
            "",
        )
    };
    for gem in ["SummonSpectrePlayer", "SummonBeastPlayer"] {
        assert!(
            stage_mechanics(&one(gem), &Lines).contains(&"skills.minion_list"),
            "{gem}"
        );
        assert!(
            !one_skill_calc(gem, "", "").flags.contains("haveMinion"),
            "{gem}"
        );
    }
    let zombie = "RaiseZombiePlayer";
    assert!(!stage_mechanics(&one(zombie), &Lines).contains(&"skills.minion_list"));
    assert!(one_skill_calc(zombie, "", "").flags.contains("haveMinion"));
}

/// The player's support gem colour multipliers and the conditions on them, after setup of a
/// level-1 Witch whose main group is the first of `groups`, each its enabled flag and gems'
/// `<Gem>` attributes.
fn support_gems(groups: &[(bool, &[&str])]) -> ([f64; 3], [bool; 6]) {
    let skills: String = groups
        .iter()
        .map(|(enabled, gems)| {
            let gems: String = gems
                .iter()
                .map(|gem| format!(r#"<Gem {gem} level="1" quality="0"/>"#))
                .collect();
            format!(r#"<Skill enabled="{enabled}">{gems}</Skill>"#)
        })
        .collect();
    let xml = format!(
        r#"<PathOfBuilding2><Build level="1" targetVersion="0_1" mainSocketGroup="1"/><Tree activeSpec="1"><Spec treeVersion="1_0" {WITCH} nodes=""/></Tree><Skills><SkillSet id="1">{skills}</SkillSet></Skills></PathOfBuilding2>"#
    );
    let envs = run_setup_xml(&xml);
    let state = envs.get(PassEnv::Main);
    let player = tc_engine::ActorRef::Player;
    let multipliers = ["RedSupportGems", "GreenSupportGems", "BlueSupportGems"]
        .map(|var| state.multiplier(player, &VarId::from_pob(var)).unwrap());
    let conditions = [
        "MajorityRedSocketedSupports",
        "MajorityGreenSocketedSupports",
        "MajorityBlueSocketedSupports",
        "MostNumerousRedSocketedSupports",
        "MostNumerousGreenSocketedSupports",
        "MostNumerousBlueSocketedSupports",
    ]
    .map(|var| state.condition(player, &VarId::from_pob(var)).unwrap());
    (multipliers, conditions)
}

const RED: &str = r#"skillId="SupportBrutalityPlayer""#;
const GREEN: &str = r#"skillId="SupportCloseCombatPlayer""#;
const BLUE: &str = r#"skillId="SupportArcaneSurgePlayer""#;

#[test]
fn support_gems_count_the_enabled_supports_of_enabled_groups_by_colour() {
    let active = r#"skillId="BoneshatterPlayer""#;
    let disabled_blue = r#"skillId="SupportArcaneSurgePlayer" enabled="false""#;
    let groups: [(bool, &[&str]); 3] = [
        (false, &[active, BLUE, BLUE, BLUE]),
        (true, &[active, RED, RED, GREEN]),
        (true, &[active, disabled_blue]),
    ];
    let (multipliers, conditions) = support_gems(&groups);
    assert_eq!(multipliers, [2.0, 1.0, 0.0]);
    assert_eq!(conditions, [true, false, false, true, false, false]);
}

#[test]
fn support_gems_tied_for_most_have_no_majority_and_none_set_no_most_numerous() {
    let (multipliers, conditions) = support_gems(&[(true, &[RED, BLUE])]);
    assert_eq!(multipliers, [1.0, 0.0, 1.0]);
    assert_eq!(conditions, [false, false, false, true, false, true]);
    let (multipliers, conditions) = support_gems(&[(true, &[r#"skillId="BoneshatterPlayer""#])]);
    assert_eq!(multipliers, [0.0; 3]);
    assert_eq!(conditions, [false; 6]);
}
