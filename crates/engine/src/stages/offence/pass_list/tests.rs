use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::model::{ModKind, Modifier, VarId};
use tc_core::stats::HandStat;
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::offence::AttackHands;
use crate::stages::setup::new_mod::NewMod;
use crate::test_data::DATA;
use crate::{OffenceCall, PassKind, SkillCalc, SkillFlags, SkillId, SkillRef, State};

const WARRIOR: u32 = 1;

fn stage() -> ConfigurePasses<'static> {
    ConfigurePasses::new(&DATA, WARRIOR)
}

fn mace(name: &str) -> WeaponSource {
    let mut weapon = WeaponSource {
        weapon_type: Some(ONE_HAND_MACE.into()),
        attack_rate: Some(1.45),
        crit_chance: Some(ModValue::Number(5.0)),
        ..WeaponSource::default()
    };
    weapon.damage[DamageType::Physical] = HitRange {
        min: Some(6.0),
        max: Some(10.0),
    };
    weapon
        .extra
        .insert("name".into(), ModValue::Str(name.into()));
    weapon
}

/// One player skill and the stage's inputs, before the stage runs.
struct Setup {
    skill: &'static str,
    flags: &'static [&'static str],
    data: Vec<(&'static str, ModValue)>,
    weapons: [Option<WeaponSource>; 2],
    skill_mods: Vec<Modifier>,
    player_mods: Vec<Modifier>,
    skill_cfg: QueryCfg,
    main_hand_cfg: QueryCfg,
    precise_technique_in_tree: bool,
}

impl Setup {
    fn attack(flags: &'static [&'static str]) -> Self {
        Self {
            skill: "BoneshatterPlayer",
            flags,
            data: Vec::new(),
            weapons: [Some(mace("Main")), Some(mace("Off"))],
            skill_mods: Vec::new(),
            player_mods: Vec::new(),
            skill_cfg: QueryCfg::table(),
            main_hand_cfg: QueryCfg::table(),
            precise_technique_in_tree: stage().precise_technique_in_tree,
        }
    }

    fn run(self) -> (State, SkillRef, Result<(), CalcError>) {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, &mut budget).unwrap();
        let id = SkillId::new(self.skill).unwrap();
        let skill = state.add_skill(ActorRef::Player, id, &mut budget).unwrap();
        let mut data = SkillData::default();
        for (key, value) in self.data {
            data.set(key, value).unwrap();
        }
        let flags = SkillFlags::from_iter(self.flags.iter().copied());
        let hands = [Some(self.main_hand_cfg), Some(QueryCfg::table())];
        let calc = SkillCalc::new(flags, data, self.skill_cfg, hands);
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        for (hand, weapon) in Hand::ALL.into_iter().zip(self.weapons) {
            state
                .set_weapon(ActorRef::Player, hand, weapon, &mut budget)
                .unwrap();
        }
        let list = state.skill(&skill).unwrap().mod_list();
        for modifier in self.skill_mods {
            state
                .world_mut()
                .add_mod(list, modifier, &mut budget)
                .unwrap();
        }
        let db = state.mod_db(ActorRef::Player).unwrap();
        for modifier in self.player_mods {
            state
                .world_mut()
                .add_mod(db, modifier, &mut budget)
                .unwrap();
        }
        let stage = ConfigurePasses {
            precise_technique_in_tree: self.precise_technique_in_tree,
            ..stage()
        };
        let invocation = InvocationId {
            stage: ID,
            actor: ActorRef::Player,
            skill: Some(skill.clone()),
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut state, &mut budget, &stage, &invocation);
        let result = stage.run(&mut ctx, &invocation);
        (state, skill, result)
    }
}

const BOTH: &[&str] = &["attack", "weapon1Attack", "weapon2Attack"];
const MAIN: &[&str] = &["attack", "weapon1Attack"];
const OFF: &[&str] = &["attack", "weapon2Attack"];

fn call(state: &State) -> &OffenceCall {
    state.offence_call(ActorRef::Player).unwrap().unwrap()
}

fn source(state: &State, hand: Hand) -> &WeaponSource {
    crate::ids::by_hand(call(state).sources(), hand)
        .as_ref()
        .unwrap()
}

fn tables(state: &State) -> Vec<Hand> {
    let stats = state.stats(ActorRef::Player).unwrap();
    stats.hands().map(|(hand, _)| hand).collect()
}

fn ran(setup: Setup) -> (State, SkillRef) {
    let (state, skill, result) = setup.run();
    result.unwrap();
    (state, skill)
}

#[test]
fn a_spell_has_the_skill_pass_and_no_hand_table() {
    let mut setup = Setup::attack(&["spell"]);
    setup.player_mods = vec![keystone(PRECISE_TECHNIQUE)];
    let (state, skill) = ran(setup);
    assert_eq!(call(&state).skill(), Some(&skill));
    assert_eq!(call(&state).passes(), PassList::NonAttack);
    assert_eq!(call(&state).sources(), &[None, None]);
    assert!(tables(&state).is_empty());
    let stats = state.stats(ActorRef::Player).unwrap();
    assert_eq!(stats.flag(OutStat::PreciseTechnique), None);
}

#[test]
fn a_dual_wield_attack_copies_each_weapon_and_creates_both_tables() {
    let (state, _) = ran(Setup::attack(BOTH));
    assert_eq!(call(&state).passes(), PassList::Attack(AttackHands::Both));
    assert_eq!(source(&state, Hand::MainHand), &mace("Main"));
    assert_eq!(source(&state, Hand::OffHand), &mace("Off"));
    assert_eq!(tables(&state), Hand::ALL);
}

#[test]
fn a_one_hand_attack_has_one_source_and_both_tables() {
    for (flags, hands, hand) in [
        (MAIN, AttackHands::MainHand, Hand::MainHand),
        (OFF, AttackHands::OffHand, Hand::OffHand),
    ] {
        let (state, _) = ran(Setup::attack(flags));
        assert_eq!(call(&state).passes(), PassList::Attack(hands));
        let held: Vec<Hand> = Hand::ALL
            .into_iter()
            .filter(|&h| crate::ids::by_hand(call(&state).sources(), h).is_some())
            .collect();
        assert_eq!(held, [hand]);
        assert_eq!(tables(&state), Hand::ALL);
    }
}

#[test]
fn an_attack_no_hand_can_use_still_creates_both_tables() {
    let (state, _) = ran(Setup::attack(&["attack"]));
    assert_eq!(
        call(&state).passes(),
        PassList::Attack(AttackHands::Neither)
    );
    assert_eq!(call(&state).sources(), &[None, None]);
    assert_eq!(tables(&state), Hand::ALL);
}

#[test]
fn the_pass_list_attaches_each_attacking_hand_to_its_table() {
    let mut setup = Setup::attack(MAIN);
    let per_speed = r##"{"flags":0,"keywordFlags":0,"name":"Damage","type":"BASE","value":1,"#1":{"type":"PerStat","stat":"Speed"}}"##;
    let per_speed = tc_core::canon::decode(per_speed.as_bytes()).unwrap();
    setup.skill_mods = vec![Modifier::try_from(&per_speed).unwrap()];
    let (mut state, skill, result) = setup.run();
    result.unwrap();
    let mut budget = RequestBudget::default();
    let stage = stage();
    for hand in Hand::ALL {
        let invocation = InvocationId {
            stage: ID,
            actor: ActorRef::Player,
            skill: Some(skill.clone()),
            hand: Some(hand),
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut state, &mut budget, &stage, &invocation);
        ctx.set_hand_stat(ActorRef::Player, hand, HandStat::Speed, 2.0)
            .unwrap();
        let mods = Mods::skill(&ctx, &skill).unwrap();
        let damage = [ModName::from_pob("Damage")];
        let cfg = CfgSel::Hand(&skill, hand);
        let sum = mods.sum(&mut ctx, ModKind::Base, cfg, &damage).unwrap();
        let want = if hand == Hand::MainHand { 2.0 } else { 0.0 };
        assert_eq!(sum, want, "{hand:?}");
    }
}

fn keystone(name: &str) -> Modifier {
    NewMod::new("Keystone", ModKind::List, ModValue::Str(name.into())).build()
}

#[test]
fn precise_technique_is_set_when_the_player_lists_the_keystone_the_tree_has() {
    let precise = |mods: Vec<Modifier>, in_tree| {
        let mut setup = Setup::attack(MAIN);
        setup.player_mods = mods;
        setup.precise_technique_in_tree = in_tree;
        let (state, _) = ran(setup);
        let stats = state.stats(ActorRef::Player).unwrap();
        stats.flag(OutStat::PreciseTechnique)
    };
    let listed = || vec![keystone("Resolute Technique"), keystone(PRECISE_TECHNIQUE)];
    assert_eq!(precise(listed(), true), Some(true));
    assert_eq!(precise(vec![keystone("precise technique")], true), None);
    assert_eq!(precise(listed(), false), None, "not a keystone of the tree");
    assert!(
        !stage().precise_technique_in_tree,
        "the tree at the pin has no Precise Technique"
    );
}

fn crit_override(value: f64) -> Modifier {
    NewMod::new("WeaponBaseCritChance", ModKind::Override, value).build()
}

#[test]
fn the_crit_override_replaces_a_typed_weapons_crit_but_not_the_unarmed_ones() {
    let mut setup = Setup::attack(BOTH);
    setup.skill_mods = vec![crit_override(7.0)];
    let mut unarmed = mace("Fist");
    unarmed.weapon_type = Some(UNARMED_TYPE.into());
    setup.weapons[1] = Some(unarmed);
    let (state, _) = ran(setup);
    let crit = |hand| source(&state, hand).crit_chance.clone();
    assert_eq!(crit(Hand::MainHand), Some(ModValue::Number(7.0)));
    assert_eq!(crit(Hand::OffHand), Some(ModValue::Number(5.0)));
}

#[test]
fn skill_crit_chance_beats_the_override_and_keeps_its_lua_type() {
    let mut setup = Setup::attack(BOTH);
    setup.skill_mods = vec![crit_override(7.0)];
    setup.data = vec![(CRIT_CHANCE, ModValue::Str("100".into()))];
    let (state, _) = ran(setup);
    for hand in Hand::ALL {
        let crit = source(&state, hand).crit_chance.clone();
        assert_eq!(crit, Some(ModValue::Str("100".into())), "{hand:?}");
    }
    let mut setup = Setup::attack(MAIN);
    setup.data = vec![(CRIT_CHANCE, ModValue::Bool(false))];
    let (state, _) = ran(setup);
    let crit = source(&state, Hand::MainHand).crit_chance.clone();
    assert_eq!(crit, Some(ModValue::Number(5.0)), "false is not set");
}

#[test]
fn an_unarmed_skill_uses_its_class_unarmed_weapon_in_each_hand() {
    const FLAGS: &[&str] = &["attack", "weapon1Attack", "weapon2Attack", "unarmed"];
    let mut setup = Setup::attack(FLAGS);
    setup.skill_mods = vec![crit_override(7.0)];
    let (state, _) = ran(setup);
    let unarmed = WeaponSource::unarmed(DATA.unarmed_weapon(WARRIOR).unwrap());
    assert_eq!(source(&state, Hand::MainHand), &unarmed);
    assert_eq!(source(&state, Hand::OffHand), &unarmed);
}

#[test]
fn an_unknown_class_has_no_unarmed_weapon() {
    let stage = ConfigurePasses::new(&DATA, u32::MAX);
    assert!(matches!(
        stage.unarmed(),
        Err(CalcError::MissingData {
            table: "unarmedWeaponData",
            ..
        })
    ));
}

fn facebreaker_fists() -> WeaponSource {
    let mut fists = WeaponSource::unarmed(DATA.unarmed_weapon(WARRIOR).unwrap());
    fists.extra.insert(FACEBREAKER.into(), ModValue::Bool(true));
    for (key, value) in [
        ("FacebreakerPhysicalMin", 8.0),
        ("FacebreakerPhysicalMax", 12.0),
    ] {
        fists.extra.insert(key.into(), ModValue::Number(value));
    }
    fists.damage[DamageType::Fire] = HitRange {
        min: Some(1.0),
        max: Some(2.0),
    };
    fists
}

#[test]
fn facebreaker_gives_a_mace_skills_main_hand_its_damage_and_zero_elsewhere() {
    let mut setup = Setup::attack(BOTH);
    setup.weapons = [Some(facebreaker_fists()), Some(facebreaker_fists())];
    let (state, _) = ran(setup);
    let main = &source(&state, Hand::MainHand).damage;
    let range = |min, max| HitRange {
        min: Some(min),
        max: Some(max),
    };
    assert_eq!(main[DamageType::Physical], range(8.0, 12.0));
    for kind in [
        DamageType::Lightning,
        DamageType::Cold,
        DamageType::Fire,
        DamageType::Chaos,
    ] {
        assert_eq!(main[kind], range(0.0, 0.0), "{kind:?}");
    }
    let off = &source(&state, Hand::OffHand).damage;
    assert_eq!(off, &facebreaker_fists().damage, "only the main hand");
}

#[test]
fn facebreaker_leaves_a_skill_that_cannot_use_a_mace_alone() {
    let skill = "LightningArrowPlayer";
    let record = DATA.skill(skill).unwrap().unwrap();
    assert!(
        !record
            .weapon_types
            .iter()
            .any(|kind| &**kind == ONE_HAND_MACE)
    );
    let mut setup = Setup::attack(MAIN);
    setup.skill = skill;
    setup.weapons[0] = Some(facebreaker_fists());
    let (state, _) = ran(setup);
    let main = &source(&state, Hand::MainHand).damage;
    assert_eq!(main, &facebreaker_fists().damage);
}

#[test]
fn the_off_hand_takes_each_complete_damage_pair_and_the_attack_time() {
    let mut setup = Setup::attack(BOTH);
    setup.data = vec![
        ("setOffHandPhysicalMin", ModValue::Number(3.0)),
        ("setOffHandPhysicalMax", ModValue::Str("9".into())),
        ("setOffHandFireMin", ModValue::Number(4.0)),
        ("setOffHandColdMax", ModValue::Number(5.0)),
        (ATTACK_TIME, ModValue::Number(800.0)),
    ];
    let (state, _) = ran(setup);
    let off = source(&state, Hand::OffHand);
    let physical = HitRange {
        min: Some(3.0),
        max: Some(9.0),
    };
    assert_eq!(off.damage[DamageType::Physical], physical);
    assert_eq!(off.damage[DamageType::Fire], HitRange::default());
    assert_eq!(off.damage[DamageType::Cold], HitRange::default());
    assert_eq!(off.attack_rate, Some(1.25));
    assert_eq!(
        source(&state, Hand::MainHand),
        &mace("Main"),
        "main hand untouched"
    );
}

#[test]
fn an_attack_time_that_is_not_a_number_is_pobs_lua_error() {
    let mut setup = Setup::attack(BOTH);
    setup.data = vec![(ATTACK_TIME, ModValue::Str("slow".into()))];
    let (_, _, result) = setup.run();
    assert!(matches!(
        result,
        Err(CalcError::NotANumber {
            stat: ATTACK_TIME,
            ..
        })
    ));
}

#[test]
fn an_attacking_hand_without_weapon_data_has_no_source() {
    let mut setup = Setup::attack(BOTH);
    setup.weapons[1] = None;
    let (_, _, result) = setup.run();
    assert!(matches!(
        result,
        Err(CalcError::NoPassSource {
            hand: Hand::OffHand
        })
    ));
}

#[test]
fn the_crit_override_is_queried_with_the_skill_cfg_not_the_hand_cfg() {
    let tagged = r##"{"flags":0,"keywordFlags":0,"name":"WeaponBaseCritChance","type":"OVERRIDE","value":9,"#1":{"type":"Condition","var":"Cond"}}"##;
    let tagged = Modifier::try_from(&tc_core::canon::decode(tagged.as_bytes()).unwrap()).unwrap();
    let mut setup = Setup::attack(MAIN);
    setup.skill_mods = vec![tagged.clone()];
    setup
        .main_hand_cfg
        .set_skill_condition(VarId::from_pob("Cond"), true);
    let (state, _) = ran(setup);
    let crit = source(&state, Hand::MainHand).crit_chance.clone();
    assert_eq!(
        crit,
        Some(ModValue::Number(5.0)),
        "the hand cfg's condition"
    );
    let mut setup = Setup::attack(MAIN);
    setup.skill_mods = vec![tagged];
    setup
        .skill_cfg
        .set_skill_condition(VarId::from_pob("Cond"), true);
    let (state, _) = ran(setup);
    let crit = source(&state, Hand::MainHand).crit_chance.clone();
    assert_eq!(
        crit,
        Some(ModValue::Number(9.0)),
        "the skill cfg's condition"
    );
}

fn mechanics(state: &State) -> Vec<&'static str> {
    (state.diagnostics().iter())
        .filter_map(|diagnostic| match diagnostic.kind {
            crate::DiagnosticKind::Unsupported { mechanic } => Some(mechanic),
            _ => None,
        })
        .collect()
}

const REPLACES_UNARMED: &[&str] = &["attack", "replaceUnarmed", "weapon1Attack"];

#[test]
fn an_attack_that_replaces_its_unarmed_weapon_has_only_its_own_attack_rate() {
    let mut setup = Setup::attack(REPLACES_UNARMED);
    setup.weapons[0] = Some(WeaponSource::unarmed(DATA.unarmed_weapon(WARRIOR).unwrap()));
    setup.data = vec![(ATTACK_TIME, ModValue::Number(800.0))];
    let (state, _) = ran(setup);
    let own = WeaponSource {
        attack_rate: Some(1.25),
        ..WeaponSource::default()
    };
    assert_eq!(source(&state, Hand::MainHand), &own);
    assert!(mechanics(&state).is_empty());
}

#[test]
fn an_attack_that_keeps_its_unarmed_weapon_copies_it_despite_an_attack_time() {
    let unarmed = WeaponSource::unarmed(DATA.unarmed_weapon(WARRIOR).unwrap());
    let mut setup = Setup::attack(MAIN);
    setup.weapons[0] = Some(unarmed.clone());
    setup.data = vec![(ATTACK_TIME, ModValue::Number(800.0))];
    let (state, _) = ran(setup);
    assert_eq!(source(&state, Hand::MainHand), &unarmed);
}

#[test]
fn an_attack_that_replaces_its_unarmed_weapon_without_an_attack_time_is_pobs_lua_error() {
    let (_, _, result) = Setup::attack(REPLACES_UNARMED).run();
    assert!(matches!(
        result,
        Err(CalcError::NotANumber {
            stat: ATTACK_TIME,
            ..
        })
    ));
}
