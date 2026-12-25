//! The player's weapons after setup, checked against PoB's captured `weaponData1` and
//! `weaponData2`, and the hand flags of the skills that read them.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use tc_build::{Build, Limits};
use tc_core::canon;
use tc_core::model::{ModValue, Modifier, TableKey, VarId};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_crosscheck::attribution::parse_trace_captures;
use tc_crosscheck::injected::checkpoint_with;
use tc_engine::setup::{SetupStages, new_state, resolve};
use tc_engine::testkit::{Checkpoint, SkillCalcCheckpoint};
use tc_engine::{
    ActiveSkill, ActorRef, DiagnosticKind, DisableReason, Envs, Hand, PassEnv, State, WeaponSource,
};

use common::{DATA, WITCH, Xml};

fn golden() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4")
}

/// The trace.v2 fixtures, sorted.
fn traced_fixtures() -> Vec<String> {
    let mut ids: Vec<String> = fs::read_dir(golden())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let trace = fs::read_to_string(path.join("trace.json")).unwrap_or_default();
            trace.contains(r#""schema":"trace.v2""#)
        })
        .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
        .collect();
    ids.sort_unstable();
    ids
}

fn parse(xml: &str) -> Build {
    Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap()
}

/// The envs after running the setup schedule of `build`.
fn run_setup(build: &Build) -> Envs {
    let setup = resolve(build, &DATA, &mut RequestBudget::default()).unwrap();
    let stages = SetupStages::new(build, &DATA, &setup, DATA.oracle());
    let mut budget = RequestBudget::default();
    let schedule = stages.schedule(&mut budget).unwrap();
    let mut envs = Envs::new(new_state(&DATA, &mut budget).unwrap());
    schedule.run(&mut envs, &mut budget).unwrap();
    envs
}

/// The checkpoint of each main-pass `offence.entry` of the player in fixture `id`'s trace.
fn player_entries(id: &str) -> Vec<Checkpoint> {
    let bytes = fs::read(golden().join(id).join("trace.json")).unwrap();
    parse_trace_captures(&bytes)
        .unwrap()
        .into_iter()
        .filter(|instance| {
            let key = &instance.key;
            key.point.as_str() == "offence.entry"
                && key.actor.as_str() == "player"
                && key.pass.as_str() == "main"
        })
        .map(|instance| checkpoint_with(&bytes, &instance.key, &DATA).unwrap())
        .collect()
}

fn weapons(state: &State) -> [Option<WeaponSource>; 2] {
    Hand::ALL.map(|hand| state.weapon(ActorRef::Player, hand).unwrap().cloned())
}

#[test]
fn weapons_after_setup_match_every_traced_offence_entry() {
    let fixtures = traced_fixtures();
    assert_eq!(fixtures.len(), 48, "{fixtures:?}");
    let mut failures = Vec::new();
    for id in &fixtures {
        let xml = fs::read_to_string(golden().join(id).join("build.xml")).unwrap();
        let envs = run_setup(&parse(&xml));
        let ours = weapons(envs.get(PassEnv::Main));
        for checkpoint in player_entries(id) {
            let player = checkpoint
                .actors
                .iter()
                .find(|a| a.actor == ActorRef::Player);
            if player.unwrap().weapons != ours {
                failures.push(format!(
                    "{id}: ours {ours:?}, PoB {:?}",
                    player.unwrap().weapons
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The skill of `state` with granted effect `id`: an effect's, else the default skill.
fn skill<'s>(state: &'s State, id: &str) -> Option<&'s ActiveSkill> {
    (state.effects().iter().map(|effect| &effect.skill))
        .chain(state.default_skill())
        .find(|skill| &*skill.id == id)
}

/// Each difference between `skill`'s flags and the captured cfgs `calc`: the skill cfg's
/// flags, each hand cfg's flags, and which hands have a cfg.
fn flag_differences(skill: &ActiveSkill, calc: &SkillCalcCheckpoint) -> Vec<String> {
    let mut found = Vec::new();
    let cfg = skill.mod_flags | skill.weapon_flags[0];
    if cfg != calc.cfg.flags {
        found.push(format!("cfg {cfg:?}, PoB {:?}", calc.cfg.flags));
    }
    for (at, attack) in [(0, "weapon1Attack"), (1, "weapon2Attack")] {
        let ours = skill
            .flags
            .contains(attack)
            .then(|| skill.mod_flags | skill.weapon_flags[at]);
        let pob = calc.hands[at].as_ref().map(|hand| hand.flags);
        if ours != pob {
            found.push(format!("hand {at}: {ours:?}, PoB {pob:?}"));
        }
    }
    found
}

#[test]
fn hand_and_mod_flags_match_every_traced_skill_with_items() {
    let (mut checked, mut failures) = (0, Vec::new());
    for id in traced_fixtures() {
        let xml = fs::read_to_string(golden().join(&id).join("build.xml")).unwrap();
        if !xml.contains("<Item ") {
            continue;
        }
        let envs = run_setup(&parse(&xml));
        let state = envs.get(PassEnv::Main);
        for checkpoint in player_entries(&id) {
            let traced = checkpoint.skill.unwrap();
            let Some(ours) = skill(state, traced.id.as_str()) else {
                continue;
            };
            let found = flag_differences(ours, &traced.calc.unwrap());
            if !found.is_empty() {
                failures.push(format!("{id} {}: {found:?}", traced.id.as_str()));
            }
            checked += 1;
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(checked >= 28, "{checked} skills");
}

/// A mod source for the custom mod and item lines of the tests below.
struct Lines;

impl ModSource for Lines {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let json = match line {
            "hollow palm" => {
                r#"{"flags":0,"keywordFlags":0,"name":"Keystone","type":"LIST","value":"Hollow Palm Technique"}"#
            }
            "mace unarmed" => {
                r#"{"flags":0,"keywordFlags":0,"name":"CanAttackAsOneHandMaceUnarmed","type":"FLAG","value":true}"#
            }
            "grenades main hand" => {
                r#"{"flags":0,"keywordFlags":0,"name":"GrenadesUseMainHandMartialWeapon","type":"FLAG","value":true}"#
            }
            "facebreaker" => {
                r#"{"flags":0,"keywordFlags":0,"name":"UseFacebreakerItemDamage","type":"FLAG","value":true}"#
            }
            "dual wielding" => {
                r#"{"flags":0,"keywordFlags":0,"name":"WeaponData","type":"LIST","value":{"key":"countsAsDualWielding","value":true}}"#
            }
            "off hand damage" => {
                r##"{"#1":{"num":2,"type":"InSlot"},"flags":0,"keywordFlags":0,"name":"PhysicalDamage","type":"INC","value":50}"##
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

/// A level-1 Witch with the custom mod lines `lines`, the one skill `skill`, and `hands`, the
/// item texts in her main and off hand slots.
fn witch(lines: &str, skill: &str, hands: [Option<&str>; 2]) -> Envs {
    let (mut items, mut slots) = (String::new(), String::new());
    for (id, (slot, text)) in (1..).zip(["Weapon 1", "Weapon 2"].into_iter().zip(hands)) {
        if let Some(text) = text {
            items.push_str(&format!(r#"<Item id="{id}">{text}</Item>"#));
            slots.push_str(&format!(r#"<Slot name="{slot}" itemId="{id}"/>"#));
        }
    }
    let rest = format!(
        r#"<Skills><SkillSet id="1"><Skill><Gem skillId="{skill}" level="1" quality="0"/></Skill></SkillSet></Skills><Items activeItemSet="1">{items}<ItemSet id="1">{slots}</ItemSet></Items><Config activeConfigSet="1"><ConfigSet id="1"><CustomModifierBlock enabled="true" title="T">{lines}</CustomModifierBlock></ConfigSet></Config>"#
    );
    let mut build = Xml {
        spec: &format!(r#"{WITCH} nodes="""#),
        rest: &rest,
        ..Xml::default()
    }
    .build();
    build.main_socket_group = 1.0;
    let setup = resolve(&build, &DATA, &mut RequestBudget::default()).unwrap();
    let stages = SetupStages::new(&build, &DATA, &setup, &Lines);
    let mut budget = RequestBudget::default();
    let schedule = stages.schedule(&mut budget).unwrap();
    let mut envs = Envs::new(new_state(&DATA, &mut budget).unwrap());
    schedule.run(&mut envs, &mut budget).unwrap();
    envs
}

const CLUB: &str = "Rarity: NORMAL\nWooden Club\nWooden Club\nImplicits: 0";
const SHIELD: &str = "Rarity: NORMAL\nGolden Shield\nGolden Shield\nImplicits: 0";

fn club_with(line: &str) -> String {
    format!("Rarity: MAGIC\nClub\nWooden Club\nImplicits: 0\n{line}")
}

fn as_though(weapon: &WeaponSource) -> Vec<String> {
    match weapon.extra.get("asThoughUsing") {
        Some(ModValue::Table(table)) => table
            .iter()
            .map(|(key, value)| {
                assert_eq!(value, &ModValue::Bool(true));
                match key {
                    TableKey::Str(kind) => kind.to_string(),
                    TableKey::Int(_) => panic!("{key:?}"),
                }
            })
            .collect(),
        None => Vec::new(),
        other => panic!("{other:?}"),
    }
}

fn witch_unarmed() -> WeaponSource {
    let class = DATA.classes().iter().find(|class| &*class.name == "Witch");
    WeaponSource::unarmed(DATA.unarmed_weapon(class.unwrap().id).unwrap())
}

fn mechanics(state: &State) -> Vec<&'static str> {
    (state.diagnostics().iter())
        .filter_map(|d| match d.kind {
            DiagnosticKind::Unsupported { mechanic } => Some(mechanic),
            _ => None,
        })
        .collect()
}

fn hollow_palm(state: &State) -> bool {
    let var = VarId::from_pob("HollowPalm");
    state.condition(ActorRef::Player, &var).unwrap()
}

const FIREBALL: &str = "FireballPlayer";

#[test]
fn without_items_the_main_hand_is_unarmed_and_the_off_hand_empty() {
    let envs = witch("", FIREBALL, [None, None]);
    let state = envs.get(PassEnv::Main);
    assert_eq!(
        weapons(state),
        [Some(witch_unarmed()), Some(WeaponSource::default())]
    );
    assert!(!hollow_palm(state));
}

#[test]
fn hollow_palm_puts_the_unarmed_weapon_in_both_hands_as_though_a_staff() {
    let envs = witch("hollow palm", FIREBALL, [None, None]);
    let state = envs.get(PassEnv::Main);
    let [main, off] = weapons(state).map(Option::unwrap);
    assert_eq!(main, off);
    assert_eq!(as_though(&main), ["Staff"]);
    assert_eq!(main.weapon_type, witch_unarmed().weapon_type);
    assert!(hollow_palm(state));
}

#[test]
fn hollow_palm_and_facebreaker_need_an_empty_main_hand() {
    let envs = witch("hollow palm\nmace unarmed", FIREBALL, [Some(CLUB), None]);
    let state = envs.get(PassEnv::Main);
    let [main, off] = weapons(state).map(Option::unwrap);
    assert_eq!(main.weapon_type.as_deref(), Some("One Hand Mace"));
    assert!(as_though(&main).is_empty());
    assert_eq!(off, WeaponSource::default());
    assert!(!hollow_palm(state));
}

#[test]
fn facebreaker_attacks_unarmed_as_though_a_one_handed_mace() {
    let envs = witch("hollow palm\nmace unarmed", FIREBALL, [None, None]);
    let [main, off] = weapons(envs.get(PassEnv::Main)).map(Option::unwrap);
    assert_eq!(as_though(&main), ["One Hand Mace", "Staff"]);
    assert_eq!(as_though(&off), ["Staff"]);
    let envs = witch("mace unarmed", FIREBALL, [None, None]);
    let [main, off] = weapons(envs.get(PassEnv::Main)).map(Option::unwrap);
    assert_eq!(as_though(&main), ["One Hand Mace"]);
    assert_eq!(off, WeaponSource::default());
}

#[test]
fn facebreaker_item_damage_is_reported() {
    let envs = witch("facebreaker", FIREBALL, [None, None]);
    let state = envs.get(PassEnv::Main);
    assert!(mechanics(state).contains(&"skills.facebreaker_damage"));
    let envs = witch("facebreaker", FIREBALL, [Some(CLUB), None]);
    let state = envs.get(PassEnv::Main);
    assert!(!mechanics(state).contains(&"skills.facebreaker_damage"));
}

#[test]
fn a_weapon_that_counts_as_dual_wielding_is_in_both_hands() {
    let club = club_with("dual wielding");
    let envs = witch("", FIREBALL, [Some(&club), Some(SHIELD)]);
    let [main, off] = weapons(envs.get(PassEnv::Main)).map(Option::unwrap);
    assert_eq!(
        main.extra.get("countsAsDualWielding"),
        Some(&ModValue::Bool(true))
    );
    assert_eq!(main, off);
}

#[test]
fn a_shield_in_the_off_hand_is_no_weapon_but_lets_shield_skills_be_used() {
    let envs = witch("", "ShieldChargePlayer", [Some(CLUB), Some(SHIELD)]);
    let state = envs.get(PassEnv::Main);
    let [main, off] = weapons(state).map(Option::unwrap);
    assert_eq!(main.weapon_type.as_deref(), Some("One Hand Mace"));
    assert_eq!(main.attack_rate, Some(1.45));
    assert_eq!(off, WeaponSource::default());
    let [charge] = state.effects() else {
        panic!("{:?}", state.effects());
    };
    assert_eq!(charge.skill.disabled, None);
    let envs = witch("", "ShieldChargePlayer", [Some(CLUB), None]);
    let [charge] = envs.get(PassEnv::Main).effects() else {
        panic!("one effect");
    };
    assert_eq!(charge.skill.disabled, Some(DisableReason::RequiresShield));
}

#[test]
fn an_off_hand_weapon_with_a_line_that_keeps_to_one_slot_is_reported() {
    let club = club_with("off hand damage");
    let envs = witch("", FIREBALL, [Some(CLUB), Some(&club)]);
    let state = envs.get(PassEnv::Main);
    assert!(mechanics(state).contains(&"items.slot_weapon_data"));
    let envs = witch("", FIREBALL, [Some(&club), None]);
    assert!(!mechanics(envs.get(PassEnv::Main)).contains(&"items.slot_weapon_data"));
}

#[test]
fn a_grenade_thrown_with_the_main_hand_needs_a_weapon_there() {
    let grenade = "ExplosiveGrenadePlayer";
    let envs = witch("grenades main hand", grenade, [Some(CLUB), None]);
    let [thrown] = envs.get(PassEnv::Main).effects() else {
        panic!("one effect");
    };
    assert_eq!(thrown.skill.disabled, None);
    assert!(thrown.skill.flags.contains("weapon1Attack"));
    let envs = witch("grenades main hand", grenade, [None, None]);
    let [thrown] = envs.get(PassEnv::Main).effects() else {
        panic!("one effect");
    };
    assert_eq!(thrown.skill.disabled, Some(DisableReason::MainHand));
}
