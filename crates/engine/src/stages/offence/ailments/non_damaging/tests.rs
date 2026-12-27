use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::model::{ActorLink, ModKind, ModValue, Modifier, SkillTypeId};
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::stages::offence::ailments::AilmentMode;
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::test_data::DATA;
use crate::{
    ActorRef, CalcError, Hand, HandStat, InvocationId, OutStat, PassKind, SkillCalc, SkillData,
    SkillFlags, SkillId, SkillRef, Stage, StageCtx, State,
};

const PLAYER: ActorRef = ActorRef::Player;
const ENEMY: ActorRef = ActorRef::Enemy;

/// PoB's `data.monsterPoiseThresholdTable` at enemy level 1.
const POISE_AT_LEVEL_1: f64 = 30.0;

fn modifier(name: &str, kind: ModKind, value: f64) -> Modifier {
    NewMod::new(name, kind, value).build()
}

fn flag(name: &str) -> Modifier {
    NewMod::new(name, ModKind::Flag, true).build()
}

fn game(key: &'static str) -> f64 {
    Tables::new(&DATA).constant("gameConstants", key).unwrap()
}

struct Rig {
    state: State,
    budget: RequestBudget,
    skill: SkillRef,
}

impl Rig {
    /// A skill with the skill `flags`, PoB skill `types` and skill `data`; an attack has a cfg
    /// per hand.
    fn new(flags: &[&str], types: &[&'static str], data: &[(&str, ModValue)]) -> Self {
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
        let mut cfg = QueryCfg::table();
        cfg.skill.types = types
            .iter()
            .map(|name| {
                let value = Tables::new(&DATA).constant("SkillType", name).unwrap();
                SkillTypeId::from_pob(value).unwrap()
            })
            .collect();
        let attack = flags.contains(&"attack");
        let entries: BTreeMap<Box<str>, ModValue> = data
            .iter()
            .map(|(key, value)| (Box::from(*key), value.clone()))
            .collect();
        let calc = SkillCalc::new(
            SkillFlags::from_iter(flags.iter().copied()),
            SkillData::try_from(entries).unwrap(),
            cfg,
            [(); 2].map(|()| attack.then(QueryCfg::table)),
        );
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        Self {
            state,
            budget,
            skill,
        }
    }

    /// A hitting spell critting `crit` percent of the time against an enemy threshold of 1000.
    fn spell(crit: f64) -> Self {
        let mut rig = Self::new(&["hit"], &[], &[]);
        rig.out(OutStat::EnemyAilmentThreshold, 1000.0)
            .pass(None, &[(HandStat::CritChance, crit)]);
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

    fn set_flag(&mut self, name: &str) -> &mut Self {
        let calc = self.state.skill_calc_mut(&self.skill).unwrap();
        calc.flags.set(name);
        self
    }

    fn run(&mut self, stage: &dyn Stage, hand: Option<Hand>) -> Result<(), CalcError> {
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
        let stage = NonDamagingChances::new(&DATA, mode, 1.0).unwrap();
        self.run(&stage, None).unwrap();
        self
    }

    fn stat(&self, stat: OutStat) -> Option<f64> {
        self.state.stats(PLAYER).unwrap().get(stat)
    }

    fn has_flag(&self, name: &str) -> bool {
        let calc = self.state.skill_calc(&self.skill).unwrap();
        calc.flags.contains(name)
    }
}

/// Every non-crit and crit average damage of a pass at 0, which PoB reads as numbers.
fn no_averages() -> Vec<(HandStat, f64)> {
    [
        HandStat::PhysicalHitAverage,
        HandStat::LightningHitAverage,
        HandStat::ColdHitAverage,
        HandStat::FireHitAverage,
        HandStat::ChaosHitAverage,
        HandStat::PhysicalCritAverage,
        HandStat::LightningCritAverage,
        HandStat::ColdCritAverage,
        HandStat::FireCritAverage,
        HandStat::ChaosCritAverage,
    ]
    .map(|stat| (stat, 0.0))
    .to_vec()
}

#[test]
fn secondary_chances_zero_the_legacy_chances_and_knock_back_by_flag() {
    for (knocks, want) in [(false, 0.0), (true, 100.0)] {
        let mut rig = Rig::spell(0.0);
        if knocks {
            rig.skill_mod(flag("Knockback"));
        }
        rig.run(&SecondaryChances::new(), None).unwrap();
        for stat in [
            OutStat::ImpaleChance,
            OutStat::ImpaleChanceOnCrit,
            OutStat::ScorchChance,
            OutStat::BrittleChance,
            OutStat::SappedChance,
            OutStat::ChaosPoisonChance,
        ] {
            assert_eq!(rig.stat(stat), Some(0.0), "{stat:?}");
        }
        assert_eq!(rig.stat(OutStat::KnockbackChanceOnHit), Some(want));
        assert_eq!(rig.stat(OutStat::KnockbackChanceOnCrit), Some(want));
    }
}

#[test]
fn chill_is_certain_only_above_the_threshold_over_its_effect_multiplier() {
    let minimum = 1000.0 / game("ChillEffectMultiplier");
    for (cold, chills) in [(minimum, false), (minimum + 1.0, true)] {
        let mut rig = Rig::spell(0.0);
        let mut averages = no_averages();
        averages.push((HandStat::ColdHitAverage, cold));
        rig.pass(None, &averages).chances(AilmentMode::Average);
        let chance = if chills { 100.0 } else { 0.0 };
        assert_eq!(rig.stat(OutStat::ChillMinimumThreshold), Some(minimum));
        assert_eq!(rig.stat(OutStat::ChillChanceOnHit), Some(chance), "{cold}");
        assert_eq!(rig.stat(OutStat::ChillChanceOnCrit), Some(chance), "{cold}");
        assert_eq!(rig.has_flag("inflictChill"), chills, "{cold}");
        assert_eq!(rig.stat(OutStat::FreezeChanceOnHit), Some(0.0));
        assert_eq!(rig.stat(OutStat::FreezeChanceOnCrit), Some(0.0));
    }
}

/// A spell critting 25% of the time whose physical hits store 10-30, average 20 and crit 40,
/// with physical hits building up 50% more heavy stun and the enemy's poise 55% higher.
fn stunning() -> Rig {
    let mut rig = Rig::spell(25.0);
    let mut stats = no_averages();
    stats.extend([
        (HandStat::PhysicalStoredHitMin, 10.0),
        (HandStat::PhysicalStoredHitMax, 30.0),
        (HandStat::PhysicalHitAverage, 20.0),
        (HandStat::PhysicalCritAverage, 40.0),
    ]);
    rig.pass(None, &stats)
        .skill_mod(modifier("PhysicalHeavyStunBuildup", ModKind::More, 50.0))
        .skill_mod(modifier("EnemyHeavyStunBuildup", ModKind::Inc, 100.0))
        .enemy_mod(modifier("PoiseThreshold", ModKind::Inc, 55.0));
    rig
}

/// Heavy stun's buildup per point of damage against [`stunning`]'s enemy, before increases.
fn heavy_stun_rate() -> f64 {
    let threshold = (POISE_AT_LEVEL_1 * 1.55_f64).floor();
    game("HeavyStunDamageScale") / threshold * 100.0
}

#[test]
fn heavy_stun_buildup_is_the_crit_weighted_average_against_the_floored_poise() {
    let mut rig = stunning();
    rig.enemy_mod(modifier("StunBuildup", ModKind::More, 100.0))
        .chances(AilmentMode::Average);
    let average = 30.0 * 0.75 + 60.0 * 0.25;
    let want = average * (heavy_stun_rate() * 2.0 * 2.0);
    assert_eq!(rig.stat(OutStat::HeavyStunBuildupAvg), Some(want));
    assert_eq!(rig.stat(OutStat::HeavyStunPhysicalMin), Some(15.0));
    assert_eq!(rig.stat(OutStat::HeavyStunPhysicalMax), Some(30.0));
    assert_eq!(rig.stat(OutStat::PinBuildupAvg), Some(0.0));
    assert_eq!(rig.stat(OutStat::PinPhysicalMin), None);
}

#[test]
fn heavy_stun_buildup_variants_change_its_increase_crits_or_whether_it_counts() {
    let rate = heavy_stun_rate();
    let cases: [(&str, &str, f64, Option<f64>); 4] = [
        (
            "pin instead ignores its own increase",
            "PinBuildupInsteadOfHeavyStunBuildup",
            37.5 * rate,
            Some(30.0),
        ),
        (
            "never from crits uses non-crits only",
            "AilmentsAreNeverFromCrit",
            30.0 * (rate * 2.0),
            Some(30.0),
        ),
        (
            "cannot inflict it builds nothing from any type",
            "CannotHeavyStun",
            0.0,
            None,
        ),
        ("a fake hit builds nothing", "fakeHit", 0.0, Some(30.0)),
    ];
    for (case, name, want, max) in cases {
        let mut rig = stunning();
        if name == "fakeHit" {
            rig.set_flag(name);
        } else {
            rig.skill_mod(flag(name));
        }
        rig.chances(AilmentMode::Average);
        assert_eq!(rig.stat(OutStat::HeavyStunBuildupAvg), Some(want), "{case}");
        assert_eq!(rig.stat(OutStat::HeavyStunPhysicalMax), max, "{case}");
    }
}

/// A spell critting 20% of the time whose lightning hits store 100-300 and crits 200-600, half
/// of which the enemy mitigates.
fn shocking() -> Rig {
    let mut rig = Rig::spell(20.0);
    let mut stats = no_averages();
    stats.extend([
        (HandStat::LightningStoredHitMin, 100.0),
        (HandStat::LightningStoredHitMax, 300.0),
        (HandStat::LightningStoredCritMin, 200.0),
        (HandStat::LightningStoredCritMax, 600.0),
        (HandStat::LightningEffMult, 0.5),
    ]);
    rig.pass(None, &stats);
    rig
}

#[test]
fn shock_chance_is_the_mitigated_halfway_hit_against_the_threshold() {
    let mut rig = shocking();
    rig.skill_mod(modifier("EnemyShockChance", ModKind::Inc, 100.0))
        .enemy_mod(modifier("SelfShockChance", ModKind::Base, 1.0))
        .chances(AilmentMode::Average);
    let multiplier = game("ShockChanceMultiplier");
    let chance = |damage: f64| (damage / 1000.0 * multiplier + 1.0) * 2.0;
    assert_eq!(rig.stat(OutStat::ShockChanceOnHit), Some(chance(100.0)));
    assert_eq!(rig.stat(OutStat::ShockChanceOnCrit), Some(chance(200.0)));
    assert_eq!(rig.stat(OutStat::ShockLightningMin), Some(50.0));
    assert_eq!(rig.stat(OutStat::ShockLightningMax), Some(150.0));
    assert!(rig.has_flag("inflictShock"));
}

#[test]
fn shock_chance_is_capped_and_zero_for_a_fake_hit_or_a_skill_that_cannot_shock() {
    let mut capped = shocking();
    capped
        .skill_mod(modifier("EnemyShockChance", ModKind::Base, 500.0))
        .chances(AilmentMode::Average);
    assert_eq!(capped.stat(OutStat::ShockChanceOnHit), Some(100.0));
    for fake in [true, false] {
        let mut rig = shocking();
        if fake {
            rig.set_flag("fakeHit");
        } else {
            rig.skill_mod(flag("CannotShock"));
        }
        rig.chances(AilmentMode::Average);
        assert_eq!(rig.stat(OutStat::ShockChanceOnHit), Some(0.0), "{fake}");
        assert_eq!(rig.stat(OutStat::ShockChanceOnCrit), Some(0.0), "{fake}");
        assert!(!rig.has_flag("inflictShock"), "{fake}");
    }
}

#[test]
fn crit_mode_zeroes_each_non_crit_chance_and_keeps_the_crit_chances() {
    let mut rig = shocking();
    rig.pass(None, &[(HandStat::ColdHitAverage, 1000.0)])
        .chances(AilmentMode::Crit);
    for stat in [
        OutStat::ChillChanceOnHit,
        OutStat::FreezeChanceOnHit,
        OutStat::ShockChanceOnHit,
    ] {
        assert_eq!(rig.stat(stat), Some(0.0), "{stat:?}");
    }
    assert_eq!(rig.stat(OutStat::ChillChanceOnCrit), Some(100.0));
    let on_crit = rig.stat(OutStat::ShockChanceOnCrit);
    assert!(on_crit.is_some_and(|chance| chance > 0.0), "{on_crit:?}");
}

#[test]
fn exposure_applies_by_its_chance_or_to_every_element_by_flag() {
    let mut rig = shocking();
    rig.skill_mod(modifier("FireExposureChance", ModKind::Base, 10.0))
        .chances(AilmentMode::Average);
    assert!(rig.has_flag("applyFireExposure"));
    assert!(!rig.has_flag("applyColdExposure") && !rig.has_flag("applyLightningExposure"));
    let mut every = shocking();
    every
        .skill_mod(flag("InflictExposure"))
        .chances(AilmentMode::Average);
    for element in ["Fire", "Cold", "Lightning"] {
        assert!(
            every.has_flag(&format!("apply{element}Exposure")),
            "{element}"
        );
    }
}

#[test]
fn an_enemy_level_off_the_poise_table_is_missing_data() {
    let stage = NonDamagingChances::new(&DATA, AilmentMode::Average, 82.5).unwrap();
    let result = shocking().run(&stage, None);
    assert!(
        matches!(
            result,
            Err(CalcError::MissingData {
                table: "monsterPoiseThresholdTable",
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn an_attack_averages_both_hands_and_one_hand_keeps_its_own() {
    let mut dual = Rig::new(&["attack", "bothWeaponAttack"], &[], &[]);
    dual.pass(
        Some(Hand::MainHand),
        &[
            (HandStat::ChillEffectMod, 1.0),
            (HandStat::FreezeDurationMod, 1.0),
        ],
    )
    .pass(
        Some(Hand::OffHand),
        &[
            (HandStat::ChillEffectMod, 3.0),
            (HandStat::FreezeDurationMod, 2.0),
        ],
    );
    dual.run(&CombineNonDamaging, None).unwrap();
    assert_eq!(dual.stat(OutStat::ChillEffectMod), Some(2.0));
    assert_eq!(dual.stat(OutStat::FreezeDurationMod), Some(1.5));
    assert_eq!(dual.stat(OutStat::ImpaleStoredDamage), Some(0.0));
    let mut single = Rig::new(&["attack"], &[], &[]);
    single.pass(Some(Hand::MainHand), &[(HandStat::ChillEffectMod, 3.0)]);
    single.run(&CombineNonDamaging, None).unwrap();
    assert_eq!(single.stat(OutStat::ChillEffectMod), Some(3.0));
    assert_eq!(single.stat(OutStat::ImpaleStoredDamage), None);
    let mut spell = Rig::new(&[], &[], &[]);
    spell.run(&CombineNonDamaging, None).unwrap();
    assert_eq!(spell.stat(OutStat::FreezeDurationMod), None);
}
