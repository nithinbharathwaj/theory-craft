//! The shared offence state on a hand-built state: skill mods and queries in order, pass
//! output and its mirrors, cfg conditions, the pass list's carry and the `Skill` pass source
//! (docs/design/notes/0010-offence-framework.md §7).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::canon;
use tc_core::model::{ModKind, ModName, ModValue, Modifier, VarId};
use tc_engine::offence::{AttackHands, PassList};
use tc_engine::{
    ActorRef, CalcError, CfgSel, Hand, HandStat, InvocationId, OffenceAt, OutFamily, OutStat,
    PassKind, SkillCalc, SkillData, SkillFlags, SkillId, SkillRef, Stage, StageCtx, StageId, State,
    StoredAccuracy, WeaponSource,
};
use tc_moddb::{Precision, QueryCfg};

const PLAYER: ActorRef = ActorRef::Player;

struct Probe;

impl Stage for Probe {
    fn id(&self) -> StageId {
        StageId::new("offence.probe")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Offence, OutFamily::HandOffence]
    }

    fn run(&self, _: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        Ok(())
    }
}

fn modifier(name: &str, kind: &str, value: &str, tags: &str) -> Modifier {
    let json = format!(
        r#"{{{tags}"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

fn hand_cfg(own: &str) -> QueryCfg {
    let mut cfg = QueryCfg::table();
    cfg.set_skill_condition(VarId::from_pob(own), true);
    cfg
}

/// Runs `test` in a probe invocation for the player's attack, which has a cfg per hand.
fn with_attack(test: impl FnOnce(&mut StageCtx<'_>, &SkillRef)) {
    let mut budget = RequestBudget::default();
    let mut state = State::new(Precision::new(2).unwrap());
    state.add_actor(PLAYER, &mut budget).unwrap();
    let id = SkillId::new("Strike").unwrap();
    let skill = state.add_skill(PLAYER, id, &mut budget).unwrap();
    let invocation = InvocationId {
        stage: Probe.id(),
        actor: PLAYER,
        skill: Some(skill.clone()),
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let mut ctx = StageCtx::new(&mut state, &mut budget, &Probe, &invocation);
    let hands = [hand_cfg("MainHandAttack"), hand_cfg("OffHandAttack")].map(Some);
    let flags = SkillFlags::from_iter(["attack", "weapon1Attack", "weapon2Attack"]);
    let calc = SkillCalc::new(flags, SkillData::default(), QueryCfg::table(), hands);
    ctx.set_skill_calc(&skill, calc).unwrap();
    test(&mut ctx, &skill);
}

fn at(skill: &SkillRef, hand: Option<Hand>) -> OffenceAt {
    OffenceAt {
        actor: PLAYER,
        skill: skill.clone(),
        hand,
    }
}

fn both_hands(ctx: &mut StageCtx<'_>, skill: &SkillRef) {
    let sources = [Some(WeaponSource::default()), Some(WeaponSource::default())];
    let passes = PassList::Attack(AttackHands::Both);
    ctx.set_passes(PLAYER, skill, passes, sources).unwrap();
}

fn sum(ctx: &mut StageCtx<'_>, skill: &SkillRef, cfg: CfgSel<'_>, name: &str) -> f64 {
    let names = [ModName::from_pob(name)];
    ctx.query_skill(skill, cfg, |world, store, cfg, budget| {
        world.sum(store, ModKind::Base, cfg, &names, budget)
    })
    .unwrap()
}

fn more(ctx: &mut StageCtx<'_>, skill: &SkillRef, name: &str) -> f64 {
    let names = [ModName::from_pob(name)];
    ctx.query_skill(skill, CfgSel::Skill(skill), |world, store, cfg, budget| {
        world.more(store, cfg, &names, budget)
    })
    .unwrap()
}

#[test]
fn every_hand_stat_has_an_offence_twin() {
    for stat in HandStat::ALL {
        let twin = OutStat::from_pob(stat.pob_name());
        assert_eq!(
            twin.map(OutStat::family),
            Some(OutFamily::Offence),
            "{stat:?}"
        );
    }
}

#[test]
fn a_skill_mod_lands_at_once_between_queries() {
    with_attack(|ctx, skill| {
        ctx.add_skill_mod(skill, modifier("CritMultiplier", "MORE", "50", ""))
            .unwrap();
        assert_eq!(more(ctx, skill, "CritMultiplier"), 1.5);
        ctx.add_skill_mod(skill, modifier("CritMultiplier", "MORE", "100", ""))
            .unwrap();
        assert_eq!(more(ctx, skill, "CritMultiplier"), 3.0);
        let replaced = ctx
            .replace_skill_mod(skill, modifier("CritMultiplier", "MORE", "0", ""))
            .unwrap();
        assert!(replaced);
        assert_eq!(more(ctx, skill, "CritMultiplier"), 2.0);
        let absent = modifier("Other", "MORE", "0", "");
        assert!(!ctx.replace_skill_mod(skill, absent).unwrap());
    });
}

#[test]
fn a_skill_list_condition_is_read_by_condition_tags() {
    with_attack(|ctx, skill| {
        let tag = r##""#1":{"type":"Condition","var":"Primed"},"##;
        ctx.add_skill_mod(skill, modifier("Damage", "BASE", "4", tag))
            .unwrap();
        assert_eq!(sum(ctx, skill, CfgSel::Nil, "Damage"), 0.0);
        let primed = VarId::from_pob("Primed");
        ctx.set_skill_list_condition(skill, primed, true).unwrap();
        assert_eq!(sum(ctx, skill, CfgSel::Nil, "Damage"), 4.0);
    });
}

#[test]
fn the_skill_pass_writes_the_actors_twin_stat() {
    with_attack(|ctx, skill| {
        let at = at(skill, None);
        ctx.set_pass_stat(&at, HandStat::CritChance, 7.0).unwrap();
        assert_eq!(ctx.pass_stat(&at, HandStat::CritChance).unwrap(), Some(7.0));
        let stats = ctx.state().stats(PLAYER).unwrap();
        assert_eq!(stats.get(OutStat::CritChance), Some(7.0));
        assert_eq!(stats.hand(Hand::MainHand, HandStat::CritChance), None);
    });
}

#[test]
fn a_hand_pass_write_is_mirrored_into_its_attached_cfg() {
    with_attack(|ctx, skill| {
        let tag = r##""#1":{"type":"PerStat","stat":"Speed"},"##;
        ctx.add_skill_mod(skill, modifier("Damage", "BASE", "1", tag))
            .unwrap();
        let main = at(skill, Some(Hand::MainHand));
        ctx.set_pass_stat(&main, HandStat::Speed, 2.0).unwrap();
        assert_eq!(sum(ctx, skill, main.cfg(), "Damage"), 0.0);
        both_hands(ctx, skill);
        ctx.set_pass_stat(&main, HandStat::Speed, 3.0).unwrap();
        assert_eq!(ctx.pass_stat(&main, HandStat::Speed).unwrap(), Some(3.0));
        assert_eq!(sum(ctx, skill, main.cfg(), "Damage"), 3.0);
        let off = at(skill, Some(Hand::OffHand));
        assert_eq!(sum(ctx, skill, off.cfg(), "Damage"), 0.0);
        assert_eq!(sum(ctx, skill, CfgSel::Skill(skill), "Damage"), 0.0);
        both_hands(ctx, skill);
        assert_eq!(sum(ctx, skill, main.cfg(), "Damage"), 0.0);
        let stats = ctx.state().stats(PLAYER).unwrap();
        assert_eq!(stats.get(OutStat::Speed), None);
    });
}

#[test]
fn a_hand_stat_set_directly_after_the_pass_list_is_mirrored_too() {
    with_attack(|ctx, skill| {
        let tag = r##""#1":{"type":"PerStat","stat":"Speed"},"##;
        ctx.add_skill_mod(skill, modifier("Damage", "BASE", "1", tag))
            .unwrap();
        let main = CfgSel::Hand(skill, Hand::MainHand);
        ctx.set_hand_stat(PLAYER, Hand::MainHand, HandStat::Speed, 2.0)
            .unwrap();
        assert_eq!(sum(ctx, skill, main, "Damage"), 0.0);
        both_hands(ctx, skill);
        ctx.set_hand_stat(PLAYER, Hand::MainHand, HandStat::Speed, 4.0)
            .unwrap();
        assert_eq!(sum(ctx, skill, main, "Damage"), 4.0);
        let off = CfgSel::Hand(skill, Hand::OffHand);
        assert_eq!(sum(ctx, skill, off, "Damage"), 0.0);
    });
}

#[test]
fn weapon_ranges_persist_on_the_actor() {
    with_attack(|ctx, _| {
        assert_eq!(ctx.weapon_range(PLAYER, Hand::MainHand).unwrap(), None);
        ctx.set_weapon_range(PLAYER, Hand::OffHand, 13.0).unwrap();
        assert_eq!(ctx.weapon_range(PLAYER, Hand::OffHand).unwrap(), Some(13.0));
        assert_eq!(ctx.weapon_range(PLAYER, Hand::MainHand).unwrap(), None);
        let missing = ctx.weapon_range(ActorRef::Enemy, Hand::MainHand);
        assert!(matches!(missing, Err(CalcError::UnknownActor { .. })));
    });
}

#[test]
fn a_crit_toggle_on_a_hand_cfg_reaches_only_that_hand() {
    with_attack(|ctx, skill| {
        let tag = r##""#1":{"type":"Condition","var":"CriticalStrike"},"##;
        ctx.add_skill_mod(skill, modifier("Damage", "BASE", "5", tag))
            .unwrap();
        let crit = VarId::from_pob("CriticalStrike");
        let main = CfgSel::Hand(skill, Hand::MainHand);
        let off = CfgSel::Hand(skill, Hand::OffHand);
        ctx.set_cfg_condition(skill, Some(Hand::MainHand), crit, true)
            .unwrap();
        assert_eq!(sum(ctx, skill, main, "Damage"), 5.0);
        assert_eq!(sum(ctx, skill, off, "Damage"), 0.0);
        assert_eq!(sum(ctx, skill, CfgSel::Skill(skill), "Damage"), 0.0);
        ctx.set_cfg_condition(skill, None, crit, true).unwrap();
        assert_eq!(sum(ctx, skill, off, "Damage"), 5.0);
        ctx.set_cfg_condition(skill, Some(Hand::MainHand), crit, false)
            .unwrap();
        assert_eq!(sum(ctx, skill, main, "Damage"), 0.0);
        assert_eq!(sum(ctx, skill, CfgSel::Skill(skill), "Damage"), 5.0);
    });
}

#[test]
fn set_passes_replaces_the_sources_and_clears_the_carry() {
    with_attack(|ctx, skill| {
        assert!(ctx.offence_call(PLAYER).unwrap().is_none());
        let stored = StoredAccuracy {
            accuracy: 120.0,
            vs_enemy: 0.9,
        };
        ctx.set_main_hand_accuracy(PLAYER, stored).unwrap();
        let call = ctx.offence_call(PLAYER).unwrap().unwrap();
        assert_eq!(call.main_hand_accuracy(), Some(stored));
        let mut mace = WeaponSource::default();
        mace.attack_rate = Some(1.45);
        let passes = PassList::Attack(AttackHands::MainHand);
        ctx.set_passes(PLAYER, skill, passes, [Some(mace), None])
            .unwrap();
        let call = ctx.offence_call(PLAYER).unwrap().unwrap();
        assert_eq!(call.passes(), passes);
        assert_eq!(call.main_hand_accuracy(), None);
        let main = at(skill, Some(Hand::MainHand));
        assert_eq!(ctx.pass_source(&main).unwrap().attack_rate(), Some(1.45));
        let off = at(skill, Some(Hand::OffHand));
        let missing = ctx.pass_source(&off);
        assert!(matches!(
            missing,
            Err(CalcError::NoPassSource {
                hand: Hand::OffHand
            })
        ));
    });
}

#[test]
fn set_passes_refuses_a_hand_without_a_source() {
    with_attack(|ctx, skill| {
        let passes = PassList::Attack(AttackHands::Both);
        let sources = [Some(WeaponSource::default()), None];
        let refused = ctx.set_passes(PLAYER, skill, passes, sources);
        assert!(matches!(
            refused,
            Err(CalcError::NoPassSource {
                hand: Hand::OffHand
            })
        ));
        assert!(ctx.offence_call(PLAYER).unwrap().is_none());
    });
}

#[test]
fn the_skill_pass_source_sees_a_later_skill_data_write() {
    with_attack(|ctx, skill| {
        let at = at(skill, None);
        assert_eq!(ctx.pass_source(&at).unwrap().crit_chance(), None);
        let hundred = ModValue::Str("100".into());
        ctx.set_skill_data(skill, "CritChance", hundred.clone())
            .unwrap();
        assert_eq!(ctx.pass_source(&at).unwrap().crit_chance(), Some(&hundred));
        ctx.remove_skill_data(skill, "CritChance").unwrap();
        assert_eq!(ctx.pass_source(&at).unwrap().crit_chance(), None);
        let table = ModValue::Table(tc_core::model::LuaTable::default());
        let refused = ctx.set_skill_data(skill, "CritChance", table);
        let key = match refused {
            Err(CalcError::SkillDataValue { key, .. }) => key,
            other => panic!("{other:?}"),
        };
        assert_eq!(&*key, "CritChance");
        let data_key = String::from("radiusSecondary");
        ctx.set_skill_data(skill, &data_key, ModValue::Number(12.0))
            .unwrap();
        let calc = ctx.skill_calc(skill).unwrap();
        assert_eq!(calc.data.number("radiusSecondary"), Some(12.0));
    });
}

#[test]
fn skill_flags_and_weapons_are_set_through_the_context() {
    with_attack(|ctx, skill| {
        ctx.set_skill_flag(skill, "unarmed", true).unwrap();
        assert!(ctx.skill_calc(skill).unwrap().flags.contains("unarmed"));
        ctx.set_skill_flag(skill, "unarmed", false).unwrap();
        assert!(!ctx.skill_calc(skill).unwrap().flags.contains("unarmed"));
        assert_eq!(ctx.weapon(PLAYER, Hand::OffHand).unwrap(), None);
        ctx.set_weapon(PLAYER, Hand::OffHand, WeaponSource::default())
            .unwrap();
        let weapon = ctx.weapon(PLAYER, Hand::OffHand).unwrap();
        assert_eq!(weapon, Some(&WeaponSource::default()));
    });
}

#[test]
fn an_offence_invocation_needs_a_skill_and_a_skill_calc() {
    let invocation = InvocationId {
        stage: Probe.id(),
        actor: PLAYER,
        skill: None,
        hand: Some(Hand::MainHand),
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    assert!(matches!(
        OffenceAt::of(&invocation),
        Err(CalcError::NoInvocationSkill)
    ));
    let mut budget = RequestBudget::default();
    let mut state = State::new(Precision::new(2).unwrap());
    state.add_actor(PLAYER, &mut budget).unwrap();
    let skill = state
        .add_skill(PLAYER, SkillId::new("Bare").unwrap(), &mut budget)
        .unwrap();
    assert!(matches!(
        state.skill_calc(&skill),
        Err(CalcError::NoSkillCalc)
    ));
    let invocation = InvocationId {
        skill: Some(skill),
        ..invocation
    };
    let at = OffenceAt::of(&invocation).unwrap();
    assert_eq!(at.hand, Some(Hand::MainHand));
    assert!(matches!(at.cfg(), CfgSel::Hand(_, Hand::MainHand)));
}
