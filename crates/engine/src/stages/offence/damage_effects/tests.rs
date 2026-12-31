use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::calc::pob_math::lua;
use tc_core::model::{ActorLink, Modifier, OutputName, VarId};
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::stages::setup::new_mod::{NewMod, condition};
use crate::test_data::DATA;
use crate::{ActorRef, Hand, PassKind, SkillCalc, SkillData, SkillFlags, SkillId, SkillRef, State};

const PLAYER: ActorRef = ActorRef::Player;
const ENEMY: ActorRef = ActorRef::Enemy;

struct Rig {
    state: State,
    budget: RequestBudget,
    skill: SkillRef,
}

fn modifier(name: &str, kind: ModKind, value: f64) -> Modifier {
    NewMod::new(name, kind, value).build()
}

fn off_hand(name: &str, kind: ModKind, value: f64) -> Modifier {
    let built = NewMod::new(name, kind, value);
    built.tag(condition("OffHandAttack")).build()
}

fn flag(name: &str) -> Modifier {
    NewMod::new(name, ModKind::Flag, true).build()
}

fn slam() -> SkillTypeId {
    let slam = Tables::new(&DATA).constant("SkillType", "Slam").unwrap();
    SkillTypeId::from_pob(slam).unwrap()
}

impl Rig {
    fn new(flags: &[&str], data: &[(&str, ModValue)]) -> Self {
        Self::of_types(flags, data, &[])
    }

    fn of_types(flags: &[&str], data: &[(&str, ModValue)], types: &[SkillTypeId]) -> Self {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        for actor in [PLAYER, ENEMY] {
            state.add_actor(actor, &mut budget).unwrap();
        }
        state
            .link(PLAYER, ActorLink::Enemy, ENEMY, &mut budget)
            .unwrap();
        let skill = SkillId::new("Skill").unwrap();
        let skill = state.add_skill(PLAYER, skill, &mut budget).unwrap();
        let entries: BTreeMap<Box<str>, ModValue> = data
            .iter()
            .map(|(key, value)| (Box::from(*key), value.clone()))
            .collect();
        let hand = |own: &str| {
            let mut cfg = QueryCfg::table();
            cfg.set_skill_condition(VarId::from_pob(own), true);
            flags.contains(&"attack").then_some(cfg)
        };
        let mut cfg = QueryCfg::table();
        cfg.skill.types = types.iter().copied().collect();
        let calc = SkillCalc::new(
            SkillFlags::from_iter(flags.iter().copied()),
            SkillData::try_from(entries).unwrap(),
            cfg,
            [hand("MainHandAttack"), hand("OffHandAttack")],
        );
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        let mut rig = Self {
            state,
            budget,
            skill,
        };
        for (stat, value) in [
            (OutStat::CritChance, 10.0),
            (OutStat::HitChance, 50.0),
            (OutStat::ScaledDamageEffect, 1.0),
            (OutStat::Speed, 2.0),
        ] {
            rig.stat_to(stat, value);
        }
        rig
    }

    fn spell() -> Self {
        Self::new(&[], &[])
    }

    fn skill_mod(&mut self, modifier: Modifier) -> &mut Self {
        let store = self.state.skill(&self.skill).unwrap().mod_list();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
        self
    }

    fn enemy_mod(&mut self, modifier: Modifier) -> &mut Self {
        let store = self.state.mod_db(ENEMY).unwrap();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
        self
    }

    fn stat_to(&mut self, stat: OutStat, value: f64) -> &mut Self {
        let budget = &mut self.budget;
        self.state.set_stat(PLAYER, stat, value, budget).unwrap();
        self
    }

    fn untyped(&mut self, name: &str, value: f64) -> &mut Self {
        let id = self.state.actor_id(PLAYER).unwrap();
        let name = OutputName::from_pob(name);
        let world = self.state.world_mut();
        world.set_stat(id, name, value, &mut self.budget).unwrap();
        self
    }

    fn hand_stats(&mut self, hand: Hand, stats: &[(HandStat, f64)]) -> &mut Self {
        for (stat, value) in stats {
            let budget = &mut self.budget;
            let held = self.state.stats_mut(PLAYER).unwrap();
            held.set_hand(hand, *stat, *value, budget).unwrap();
        }
        self
    }

    fn run_in(&mut self, mode: BuffMode, hand: Option<Hand>) -> Result<(), CalcError> {
        let stage = DamageEffects::new(&DATA, mode).unwrap();
        let invocation = InvocationId {
            stage: ID,
            actor: PLAYER,
            skill: Some(self.skill.clone()),
            hand,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, &stage, &invocation);
        stage.run(&mut ctx, &invocation)
    }

    fn run(&mut self) -> &Self {
        self.run_in(BuffMode::Effective, None).unwrap();
        self
    }

    fn stat(&self, stat: OutStat) -> Option<f64> {
        self.state.stats(PLAYER).unwrap().get(stat)
    }
}

#[test]
fn a_plain_spell_has_no_double_damage_no_cull_and_its_dps_mod() {
    let mut rig = Rig::spell();
    rig.skill_mod(modifier("DPS", ModKind::Inc, 50.0));
    let rig = rig.run();
    for (stat, want) in [
        (OutStat::TripleDamageChanceOnCrit, Some(0.0)),
        (OutStat::TripleDamageChance, Some(0.0)),
        (OutStat::TripleDamageEffect, Some(0.0)),
        (OutStat::DoubleDamageChanceOnCrit, Some(0.0)),
        (OutStat::DoubleDamageChance, Some(0.0)),
        (OutStat::DoubleDamageEffect, Some(0.0)),
        (OutStat::ScaledDamageEffect, Some(1.0)),
        (OutStat::AftershockChance, None),
        (OutStat::AftershockEffect, Some(1.0)),
        (OutStat::DpsMultiplier, Some(1.5)),
        (OutStat::CullPercent, Some(0.0)),
        (OutStat::CullMultiplier, Some(1.0)),
        (OutStat::TriggerOverlaps, None),
    ] {
        assert_eq!(rig.stat(stat), want, "{stat:?}");
    }
}

#[test]
fn a_slams_aftershock_chance_multiplies_its_dps_multiplier() {
    let mut rig = Rig::of_types(&[], &[], &[slam()]);
    rig.skill_mod(modifier("AftershockChance", ModKind::Base, 150.0))
        .skill_mod(modifier("DPS", ModKind::Inc, 50.0));
    let rig = rig.run();
    assert_eq!(rig.stat(OutStat::AftershockChance), Some(150.0));
    assert_eq!(rig.stat(OutStat::AftershockEffect), Some(2.5));
    assert_eq!(rig.stat(OutStat::DpsMultiplier), Some(1.5 * 2.5));
}

#[test]
fn aftershock_chance_is_ignored_off_slams_and_on_slams_that_cannot_cause_one() {
    let cannot = [("cannotCauseAftershock", ModValue::Bool(true))];
    for (data, types) in [(&[][..], &[][..]), (&cannot[..], &[slam()][..])] {
        let mut rig = Rig::of_types(&[], data, types);
        rig.skill_mod(modifier("AftershockChance", ModKind::Base, 50.0));
        let rig = rig.run();
        assert_eq!(rig.stat(OutStat::AftershockChance), None, "{data:?}");
        assert_eq!(rig.stat(OutStat::AftershockEffect), Some(1.0), "{data:?}");
        assert_eq!(rig.stat(OutStat::DpsMultiplier), Some(1.0), "{data:?}");
    }
}

#[test]
fn double_damage_on_crit_and_the_enemys_chance_count_only_in_effective_mode() {
    let mut rig = Rig::spell();
    rig.skill_mod(modifier("DoubleDamageChance", ModKind::Base, 10.0))
        .skill_mod(modifier("DoubleDamageChanceOnCrit", ModKind::Base, 50.0))
        .skill_mod(modifier("TripleDamageChance", ModKind::Base, 20.0))
        .enemy_mod(modifier("SelfDoubleDamageChance", ModKind::Base, 15.0))
        .stat_to(OutStat::ScaledDamageEffect, 2.0);
    rig.run_in(BuffMode::Effective, None).unwrap();
    let double = 30.0 - 20.0 * 30.0 / 100.0;
    assert_eq!(rig.stat(OutStat::DoubleDamageChance), Some(double));
    assert_eq!(rig.stat(OutStat::TripleDamageEffect), Some(0.4));
    let scaled = 2.0 * (1.0 + double / 100.0 + 0.4);
    assert_eq!(rig.stat(OutStat::ScaledDamageEffect), Some(scaled));
    rig.stat_to(OutStat::ScaledDamageEffect, 1.0);
    rig.run_in(BuffMode::Combat, None).unwrap();
    let double = 15.0 - 20.0 * 15.0 / 100.0;
    assert_eq!(rig.stat(OutStat::DoubleDamageChance), Some(double));
}

#[test]
fn intimidating_cry_uptime_adds_to_double_damage_unless_the_max_hit_forces_it() {
    let mut rig = Rig::spell();
    rig.untyped("IntimidatingUpTimeRatio", 40.0).run();
    assert_eq!(rig.stat(OutStat::DoubleDamageChance), Some(40.0));
    rig.stat_to(OutStat::ScaledDamageEffect, 1.0)
        .skill_mod(flag("Condition:WarcryMaxHit"))
        .run();
    assert_eq!(rig.stat(OutStat::DoubleDamageChance), Some(100.0));
}

#[test]
fn skill_data_dps_multiplier_scales_the_dps_mod_and_trigger_overlaps_multiply_it() {
    let data = [
        ("dpsMultiplier", ModValue::Number(2.0)),
        ("triggerOverlapsDuration", ModValue::Bool(true)),
        ("triggerRate", ModValue::Number(1.5)),
    ];
    let mut rig = Rig::new(&[], &data);
    rig.skill_mod(modifier("DPS", ModKind::More, 50.0));
    rig.run();
    assert_eq!(rig.stat(OutStat::DpsMultiplier), Some(3.0));
    assert_eq!(rig.stat(OutStat::TriggerOverlaps), None);
    rig.stat_to(OutStat::Duration, 4.0)
        .stat_to(OutStat::ScaledDamageEffect, 1.0)
        .run();
    assert_eq!(rig.stat(OutStat::TriggerOverlaps), Some(6.0));
    assert_eq!(rig.stat(OutStat::DpsMultiplier), Some(18.0));
}

#[test]
fn a_dps_multiplier_that_is_not_a_number_is_pobs_lua_error() {
    let data = [("dpsMultiplier", ModValue::Bool(true))];
    let result = Rig::new(&[], &data).run_in(BuffMode::Effective, None);
    assert!(matches!(
        result,
        Err(CalcError::NotANumber {
            stat: "dpsMultiplier",
            ..
        })
    ));
}

#[test]
fn culling_strike_takes_the_threshold_of_the_enemys_rarity() {
    let cases: [(&[&str], f64); 3] = [
        (&[], 35.0),
        (&["Condition:RareOrUnique"], 10.0),
        (&["Condition:Unique", "Condition:RareOrUnique"], 5.0),
    ];
    for (conditions, want) in cases {
        let mut rig = Rig::spell();
        rig.skill_mod(flag("CanCull"));
        for condition in conditions {
            rig.enemy_mod(flag(condition));
        }
        assert_eq!(
            rig.run().stat(OutStat::CullPercent),
            Some(want),
            "{conditions:?}"
        );
    }
}

#[test]
fn a_cull_override_is_increased_and_sets_the_multiplier() {
    let mut rig = Rig::spell();
    rig.skill_mod(flag("CanCull"))
        .skill_mod(modifier("CullPercent", ModKind::Override, 8.0))
        .skill_mod(modifier("CullPercent", ModKind::Inc, 25.0));
    let rig = rig.run();
    assert_eq!(rig.stat(OutStat::CullPercent), Some(10.0));
    assert_eq!(rig.stat(OutStat::CullMultiplier), Some(100.0 / 90.0));
}

#[test]
fn critical_cull_scales_by_the_hit_rate_and_prefers_hit_speed() {
    let mut rig = Rig::spell();
    rig.skill_mod(flag("CritCanCull"))
        .skill_mod(modifier("DPS", ModKind::More, 100.0))
        .stat_to(OutStat::HitSpeed, 3.0);
    let hit_rate = 50.0 / 100.0 * 3.0 * 2.0;
    let want = 35.0 * (1.0 - lua::pow(1.0 - 10.0 / 100.0, hit_rate));
    let got = rig.run().stat(OutStat::CullPercent).unwrap();
    assert_eq!(got.to_bits(), want.to_bits());
}

#[test]
fn a_fake_hit_never_culls() {
    let mut rig = Rig::new(&["fakeHit"], &[]);
    rig.skill_mod(flag("CanCull"));
    assert_eq!(rig.run().stat(OutStat::CullPercent), Some(0.0));
}

#[test]
fn a_text_critical_cull_override_is_pobs_lua_error() {
    let mut rig = Rig::spell();
    let text = NewMod::new(
        "CriticalCullPercent",
        ModKind::Override,
        ModValue::Str("5".into()),
    );
    rig.skill_mod(text.build());
    assert!(matches!(
        rig.run_in(BuffMode::Effective, None),
        Err(CalcError::NotANumber {
            stat: "CriticalCullPercent",
            ..
        })
    ));
}

#[test]
fn a_pass_without_a_crit_chance_is_pobs_lua_error() {
    let mut rig = Rig::new(&["attack"], &[]);
    assert!(matches!(
        rig.run_in(BuffMode::Effective, Some(Hand::MainHand)),
        Err(CalcError::NotANumber {
            stat: "CritChance",
            ..
        })
    ));
}

#[test]
fn a_hand_pass_writes_its_table_and_the_actors_cull_and_sums_the_dps_mod_with_the_skill_cfg() {
    let mut rig = Rig::new(&["attack"], &[]);
    rig.hand_stats(
        Hand::OffHand,
        &[
            (HandStat::CritChance, 0.0),
            (HandStat::HitChance, 100.0),
            (HandStat::ScaledDamageEffect, 1.0),
        ],
    )
    .skill_mod(off_hand("DoubleDamageChance", ModKind::Base, 25.0))
    .skill_mod(off_hand("DPS", ModKind::Inc, 100.0));
    rig.run_in(BuffMode::Effective, Some(Hand::OffHand))
        .unwrap();
    let stats = rig.state.stats(PLAYER).unwrap();
    assert_eq!(
        stats.hand(Hand::OffHand, HandStat::DoubleDamageChance),
        Some(25.0)
    );
    assert_eq!(
        stats.hand(Hand::OffHand, HandStat::ScaledDamageEffect),
        Some(1.25)
    );
    assert_eq!(
        stats.hand(Hand::OffHand, HandStat::DpsMultiplier),
        Some(1.0)
    );
    assert_eq!(stats.hand(Hand::MainHand, HandStat::DpsMultiplier), None);
    assert_eq!(rig.stat(OutStat::DoubleDamageChance), None);
    assert_eq!(rig.stat(OutStat::CullMultiplier), Some(1.0));
}
