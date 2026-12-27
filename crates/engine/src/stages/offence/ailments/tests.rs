use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::model::{ActorLink, ModKind, ModValue, Modifier, VarId};
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::stages::offence::BuffMode;
use crate::stages::setup::new_mod::{NewMod, condition};
use crate::test_data::DATA;
use crate::{
    ActorRef, DiagnosticKind, Hand, HandStat, PassKind, SkillCalc, SkillData, SkillFlags, SkillId,
    SkillRef, State,
};

const PLAYER: ActorRef = ActorRef::Player;
const ENEMY: ActorRef = ActorRef::Enemy;

fn modifier(name: &str, kind: ModKind, value: f64) -> Modifier {
    NewMod::new(name, kind, value).build()
}

fn flag(name: &str) -> Modifier {
    NewMod::new(name, ModKind::Flag, true).build()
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

    fn damaging(&mut self, mode: BuffMode) -> &mut Self {
        let resists = tc_core::calc::damage::DamageTypeMap::from_fn(|_| None);
        let stage = DamagingAilments::new(&DATA, mode, resists).unwrap();
        self.run_stage(&stage, None).unwrap();
        self
    }

    /// Whether the skill's mods hold the flag `name`, queried with a plain cfg.
    fn skill_flag(&mut self, name: &str) -> bool {
        let (stage, skill) = (AilmentThreshold::new(&DATA, 1.0), self.skill.clone());
        let invocation = InvocationId {
            stage: ID,
            actor: PLAYER,
            skill: Some(skill.clone()),
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, &stage, &invocation);
        let mods = Mods::skill(&ctx, &skill).unwrap();
        let cfg = QueryCfg::table();
        mods.flag(&mut ctx, CfgSel::Given(&cfg), &one(name))
            .unwrap()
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

    fn mechanics(&self) -> Vec<&'static str> {
        let kinds = self.state.diagnostics().iter().map(|d| &d.kind);
        kinds
            .filter_map(|kind| match kind {
                DiagnosticKind::Unsupported { mechanic } => Some(*mechanic),
                _ => None,
            })
            .collect()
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

/// The spell with a 5% chance to ignite on hit and on crit.
fn igniting() -> Rig {
    let mut rig = Rig::spell();
    for stat in [
        OutStat::BleedChanceOnHit,
        OutStat::BleedChanceOnCrit,
        OutStat::PoisonChanceOnHit,
        OutStat::PoisonChanceOnCrit,
    ] {
        rig.out(stat, 0.0);
    }
    rig.out(OutStat::IgniteChanceOnHit, 5.0)
        .out(OutStat::IgniteChanceOnCrit, 5.0);
    rig
}

#[test]
fn a_single_ignite_deals_a_fifth_of_its_rolled_damage_per_second() {
    let mut rig = igniting();
    rig.damaging(BuffMode::Effective);
    let stacks = 100.0 / 100.0 * (0.05 * (1.0 - 0.1) + 0.05 * 0.1) * 1.0 * 5.0 * 2.0;
    let crit = 100.0 * (1.0 - (1.0 - 10.0 / 100.0));
    let from_hit = 5.0 * (1.0 - crit / 100.0);
    let from_crit = 5.0 * crit / 100.0;
    let rolled = 150.0 * from_hit / (from_hit + from_crit) + 225.0 * from_crit / 5.0;
    let dps = rolled * 0.2 * stacks;
    for (stat, want) in [
        (OutStat::IgniteChancePerHit, 5.0),
        (OutStat::IgniteStacksMax, 1.0),
        (OutStat::IgniteDuration, 5.0),
        (OutStat::IgniteStackPotential, stacks),
        (OutStat::IgniteRollAverage, 50.0),
        (OutStat::IgniteMagnitudeEffect, 1.0),
        (OutStat::IgniteEffMult, 1.0),
        (OutStat::IgniteChance, 5.0),
        (OutStat::IgniteDPS, dps),
        (OutStat::IgniteDamage, dps * 5.0),
    ] {
        assert_eq!(rig.stat(stat), Some(want), "{stat:?}");
    }
    assert!(rig.has_flag("ignite"));
    assert_eq!(rig.stat(OutStat::TotalIgniteDPS), None);
    assert!(rig.skill_flag("Condition:SingleIgnite"));
    assert!(rig.mechanics().is_empty());
}

#[test]
fn a_stacking_ignite_writes_its_stacks_and_totals_and_is_not_single() {
    let mut rig = igniting();
    rig.skill_mod(flag("IgniteCanStack"))
        .skill_mod(modifier("IgniteStacks", ModKind::Base, 3.0))
        .out(OutStat::IgniteChanceOnHit, 50.0)
        .out(OutStat::IgniteChanceOnCrit, 50.0)
        .damaging(BuffMode::Effective);
    let stacks = 0.5 * 5.0 * 2.0;
    assert_eq!(rig.stat(OutStat::IgniteStacksMax), Some(4.0));
    assert_eq!(rig.stat(OutStat::IgniteStackPotential), Some(stacks / 4.0));
    let roll = (stacks - (4.0 - 1.0) / 2.0) / (stacks + 1.0) * 100.0;
    assert_eq!(rig.stat(OutStat::IgniteRollAverage), Some(roll));
    let dps = rig.stat(OutStat::IgniteDPS).unwrap();
    assert_eq!(rig.stat(OutStat::TotalIgniteDPS), Some(dps));
    assert_eq!(rig.stat(OutStat::IgniteDamage), Some(dps * 5.0));
    assert!(rig.has_flag("igniteCanStack"));
    assert!(!rig.skill_flag("Condition:SingleIgnite"));
}

#[test]
fn the_enemys_fire_resistance_and_damage_taken_over_time_count_only_in_effective_mode() {
    let mut effective = igniting();
    effective
        .enemy_mod(modifier("FireResist", ModKind::Base, 40.0))
        .enemy_mod(modifier("DamageTakenOverTime", ModKind::Inc, 10.0))
        .enemy_mod(modifier("ElementalDamageTaken", ModKind::More, 50.0))
        .damaging(BuffMode::Effective);
    let mult = (1.0 - 40.0 / 100.0) * (1.0 + 10.0 / 100.0) * 1.5;
    assert_eq!(effective.stat(OutStat::IgniteEffMult), Some(mult));
    let mut combat = igniting();
    combat
        .enemy_mod(modifier("FireResist", ModKind::Base, 40.0))
        .damaging(BuffMode::Combat);
    assert_eq!(combat.stat(OutStat::IgniteEffMult), None);
    let unmitigated = combat.stat(OutStat::IgniteDPS).unwrap();
    assert_eq!(effective.stat(OutStat::IgniteDPS), Some(unmitigated * mult));
}

#[test]
fn ignite_dps_as_burning_ground_takes_the_larger_percent_of_one_ignite() {
    let mut rig = igniting();
    rig.skill_mod(modifier("IgniteDpsAsBurningGround", ModKind::Max, 30.0))
        .enemy_mod(modifier("IgniteDpsAsBurningGround", ModKind::Max, 60.0))
        .damaging(BuffMode::Effective);
    let one =
        rig.stat(OutStat::IgniteDPS).unwrap() / rig.stat(OutStat::IgniteStackPotential).unwrap();
    let ground = rig.stat(OutStat::BurningGroundDPS).unwrap();
    assert!(
        (ground - one * 0.6).abs() <= 1e-12 * ground,
        "{ground} vs {}",
        one * 0.6
    );
    assert_eq!(
        rig.state
            .stats(PLAYER)
            .unwrap()
            .flag(OutStat::BurningGroundFromIgnite),
        Some(true)
    );
}

#[test]
fn a_skill_that_cannot_deal_fire_or_damage_over_time_does_not_ignite() {
    for blocker in ["DealNoFire", "DealNoDamage", "DealNoDamageOverTime"] {
        let mut rig = igniting();
        rig.skill_mod(flag(blocker)).damaging(BuffMode::Effective);
        assert_eq!(rig.stat(OutStat::IgniteDPS), None, "{blocker}");
        assert!(!rig.has_flag("ignite"), "{blocker}");
    }
}

#[test]
fn bleed_and_poison_with_a_chance_report_their_mechanics_and_deal_nothing() {
    let mut rig = igniting();
    rig.out(OutStat::BleedChanceOnCrit, 10.0)
        .out(OutStat::PoisonChanceOnHit, 10.0)
        .damaging(BuffMode::Effective);
    assert_eq!(rig.mechanics(), [damaging::BLEED, damaging::POISON]);
    assert_eq!(rig.stat(OutStat::BleedDPS), None);
}

#[test]
fn an_attack_combines_its_hands_ignite_chance_by_mean_and_dps_by_the_stronger_stack() {
    let mut rig = Rig::new(&["attack", "bothWeaponAttack"]);
    for (hand, chance, dps) in [(Hand::MainHand, 20.0, 100.0), (Hand::OffHand, 40.0, 50.0)] {
        rig.pass(
            Some(hand),
            &[
                (HandStat::IgniteChance, chance),
                (HandStat::IgniteDPS, dps),
                (HandStat::HitChance, 100.0),
            ],
        );
    }
    rig.out(OutStat::IgniteStacksMax, 4.0);
    rig.run_stage(&CombineAilments, None).unwrap();
    assert_eq!(rig.stat(OutStat::IgniteChance), Some(30.0));
    assert_eq!(
        rig.stat(OutStat::IgniteDPS),
        Some(100.0 * 0.25 + 50.0 * 0.75)
    );
    assert_eq!(rig.stat(OutStat::BleedChance), Some(0.0));
    assert_eq!(rig.stat(OutStat::BleedDPS), None);
}

#[test]
fn an_attack_with_one_hands_ignite_takes_that_hands_dps_and_damage() {
    let mut rig = Rig::new(&["attack", "bothWeaponAttack", "igniteCanStack"]);
    let ignite = [
        (HandStat::IgniteChance, 20.0),
        (HandStat::IgniteDPS, 100.0),
        (HandStat::IgniteDamage, 500.0),
        (HandStat::HitChance, 100.0),
    ];
    rig.pass(Some(Hand::OffHand), &ignite)
        .pass(Some(Hand::MainHand), &[(HandStat::HitChance, 100.0)]);
    rig.run_stage(&CombineAilments, None).unwrap();
    assert_eq!(rig.stat(OutStat::IgniteDPS), Some(100.0));
    assert_eq!(rig.stat(OutStat::IgniteDamage), Some(500.0));
    assert_eq!(rig.stat(OutStat::IgniteChance), Some(10.0));
}

#[test]
fn a_spell_combines_nothing() {
    let mut rig = Rig::spell();
    rig.run_stage(&CombineAilments, None).unwrap();
    assert_eq!(rig.stat(OutStat::IgniteChance), None);
}
