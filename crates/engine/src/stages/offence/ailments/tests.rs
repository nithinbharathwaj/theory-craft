use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::model::{ActorLink, ModKind, ModValue, Modifier, VarId};
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::stages::setup::new_mod::{NewMod, condition};
use crate::test_data::DATA;
use crate::{
    ActorRef, Hand, HandStat, PassKind, SkillCalc, SkillData, SkillFlags, SkillId, SkillRef, State,
};

const PLAYER: ActorRef = ActorRef::Player;
const ENEMY: ActorRef = ActorRef::Enemy;

fn modifier(name: &str, kind: ModKind, value: f64) -> Modifier {
    NewMod::new(name, kind, value).build()
}

struct Rig {
    state: State,
    budget: RequestBudget,
    skill: SkillRef,
}

impl Rig {
    fn new(flags: &[&str]) -> Self {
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
        let hand = |own: &str| {
            let mut cfg = QueryCfg::table();
            cfg.set_skill_condition(VarId::from_pob(own), true);
            flags.contains(&"attack").then_some(cfg)
        };
        let calc = SkillCalc::new(
            SkillFlags::from_iter(flags.iter().copied()),
            SkillData::try_from(BTreeMap::<Box<str>, ModValue>::new()).unwrap(),
            QueryCfg::table(),
            [hand("MainHandAttack"), hand("OffHandAttack")],
        );
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        Self {
            state,
            budget,
            skill,
        }
    }

    /// A hitting spell critting 10% of the time at two hits a second, whose fire hits deal
    /// 100-200 and crits 150-300.
    fn spell() -> Self {
        let mut rig = Self::new(&["hit"]);
        rig.out(OutStat::Speed, 2.0);
        rig.pass(
            None,
            &[
                (HandStat::CritChance, 10.0),
                (HandStat::HitChance, 100.0),
                (HandStat::DpsMultiplier, 1.0),
                (HandStat::FireStoredHitMin, 100.0),
                (HandStat::FireStoredHitMax, 200.0),
                (HandStat::FireStoredCritMin, 150.0),
                (HandStat::FireStoredCritMax, 300.0),
            ],
        );
        rig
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

    fn out(&mut self, stat: OutStat, value: f64) -> &mut Self {
        let budget = &mut self.budget;
        self.state.set_stat(PLAYER, stat, value, budget).unwrap();
        self
    }

    fn pass(&mut self, hand: Option<Hand>, stats: &[(HandStat, f64)]) -> &mut Self {
        for &(stat, value) in stats {
            match hand {
                Some(hand) => {
                    let held = self.state.stats_mut(PLAYER).unwrap();
                    held.set_hand(hand, stat, value, &mut self.budget).unwrap();
                }
                None => {
                    self.out(OutStat::from_pob(stat.pob_name()).unwrap(), value);
                }
            }
        }
        self
    }

    fn run_stage(&mut self, stage: &dyn Stage, hand: Option<Hand>) -> Result<(), CalcError> {
        let invocation = InvocationId {
            stage: stage.id(),
            actor: PLAYER,
            skill: Some(self.skill.clone()),
            hand,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, stage, &invocation);
        stage.run(&mut ctx, &invocation)
    }

    fn chances(&mut self, mode: AilmentMode) -> &mut Self {
        let stage = AilmentChances::new(&DATA, mode).unwrap();
        self.run_stage(&stage, None).unwrap();
        self
    }

    fn stat(&self, stat: OutStat) -> Option<f64> {
        self.state.stats(PLAYER).unwrap().get(stat)
    }

    fn has_flag(&self, name: &str) -> bool {
        self.state
            .skill_calc(&self.skill)
            .unwrap()
            .flags
            .contains(name)
    }
}

#[test]
fn the_threshold_is_the_enemy_levels_scaled_by_its_modifier_and_clears_the_ailment_flags() {
    let mut rig = Rig::new(&["ignite", "shock", "hit"]);
    rig.enemy_mod(modifier("EnemyAilmentThreshold", ModKind::Inc, 50.0));
    rig.run_stage(&AilmentThreshold::new(&DATA, 82.0), None)
        .unwrap();
    let base = Tables::new(&DATA).entry(THRESHOLDS, 82).unwrap();
    assert_eq!(rig.stat(OutStat::EnemyAilmentThreshold), Some(base * 1.5));
    assert!(!rig.has_flag("ignite") && !rig.has_flag("shock"));
    assert!(rig.has_flag("hit"));
}

#[test]
fn an_enemy_level_off_the_table_is_missing_data() {
    for level in [0.0, 82.5, 101.0] {
        let result = Rig::new(&[]).run_stage(&AilmentThreshold::new(&DATA, level), None);
        assert!(
            matches!(
                result,
                Err(CalcError::MissingData {
                    table: THRESHOLDS,
                    ..
                })
            ),
            "{level}: {result:?}"
        );
    }
}

#[test]
fn a_flat_chance_counts_crit_only_mods_on_crit_and_leaves_the_pass_critting() {
    let mut rig = Rig::spell();
    let on_crit = NewMod::new("BleedChance", ModKind::Base, 30.0).tag(condition("CriticalStrike"));
    rig.skill_mod(modifier("BleedChance", ModKind::Base, 20.0))
        .skill_mod(on_crit.build())
        .skill_mod(modifier("AilmentChance", ModKind::Inc, 50.0))
        .skill_mod(modifier("PoisonChance", ModKind::Base, 80.0))
        .out(OutStat::EnemyAilmentThreshold, 1000.0)
        .chances(AilmentMode::Average);
    assert_eq!(rig.stat(OutStat::BleedChanceOnHit), Some(30.0));
    assert_eq!(rig.stat(OutStat::BleedChanceOnCrit), Some(75.0));
    assert_eq!(rig.stat(OutStat::PoisonChanceOnHit), Some(100.0));
    assert!(rig.has_flag("inflictBleed") && rig.has_flag("inflictPoison"));
    let cfg = rig.state.skill_calc(&rig.skill).unwrap().cfg();
    let critting: Vec<_> = cfg.skill_conditions().collect();
    assert_eq!(critting, [(&VarId::from_pob(CRITICAL_STRIKE), true)]);
}

#[test]
fn a_skill_that_does_not_hit_has_no_ailment_chance() {
    let mut rig = Rig::spell();
    rig.skill_mod(modifier("BleedChance", ModKind::Base, 20.0))
        .out(OutStat::EnemyAilmentThreshold, 1000.0);
    rig.state
        .skill_calc_mut(&rig.skill)
        .unwrap()
        .flags
        .unset("hit");
    rig.chances(AilmentMode::Average);
    for stat in [
        OutStat::BleedChanceOnHit,
        OutStat::BleedChanceOnCrit,
        OutStat::IgniteChanceOnHit,
        OutStat::IgniteChanceOnCrit,
    ] {
        assert_eq!(rig.stat(stat), Some(0.0), "{stat:?}");
    }
    assert!(!rig.has_flag("inflictBleed") && !rig.has_flag("inflictIgnite"));
}

#[test]
fn ignite_chance_is_the_halfway_fire_damage_against_the_threshold_with_flammability() {
    let mut rig = Rig::spell();
    rig.skill_mod(modifier("EnemyIgniteChance", ModKind::Base, 1.0))
        .enemy_mod(modifier("SelfIgniteChance", ModKind::Inc, 20.0))
        .out(OutStat::EnemyAilmentThreshold, 10_000.0)
        .chances(AilmentMode::Average);
    let chance = |damage: f64| (damage / 10_000.0 * 20.0 + 1.0) * (1.0 + 20.0 / 100.0) * 1.0;
    let (hit, crit) = (chance(150.0), chance(225.0));
    let others = (hit * (1.0 - 10.0 / 100.0) + crit * 10.0 / 100.0) * (2.0 * 8.0 - 1.0);
    assert_eq!(rig.stat(OutStat::IgniteChanceOnHit), Some(hit + others));
    assert_eq!(rig.stat(OutStat::IgniteChanceOnCrit), Some(crit + others));
    assert_eq!(rig.stat(OutStat::IgniteFireMin), Some(100.0));
    assert_eq!(rig.stat(OutStat::IgniteFireMax), Some(200.0));
    assert!(rig.has_flag("inflictIgnite"));
}

#[test]
fn ignite_chance_caps_at_100_and_crit_mode_zeroes_every_chance_on_hit() {
    let mut rig = Rig::spell();
    rig.skill_mod(modifier("BleedChance", ModKind::Base, 20.0))
        .out(OutStat::EnemyAilmentThreshold, 1.0)
        .chances(AilmentMode::Crit);
    assert_eq!(rig.stat(OutStat::IgniteChanceOnCrit), Some(100.0));
    assert_eq!(rig.stat(OutStat::IgniteChanceOnHit), Some(0.0));
    assert_eq!(rig.stat(OutStat::BleedChanceOnHit), Some(0.0));
    assert_eq!(rig.stat(OutStat::BleedChanceOnCrit), Some(20.0));
}
