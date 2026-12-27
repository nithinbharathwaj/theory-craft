use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::model::{ActorLink, ModKind, ModValue, Modifier, SkillTypeId};
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::stages::offence::BuffMode;
use crate::stages::offence::ailments::{AilmentChances, AilmentMode};
use crate::stages::setup::new_mod::{NewMod, condition};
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
fn crit_only_knockback_counts_only_before_the_ailment_chances_leave_the_pass_critting() {
    for (secondary_first, want) in [(true, 0.0), (false, 100.0)] {
        let mut rig = Rig::spell(0.0);
        let on_crit =
            NewMod::new("Knockback", ModKind::Flag, true).tag(condition("CriticalStrike"));
        rig.skill_mod(on_crit.build())
            .out(OutStat::Speed, 2.0)
            .pass(
                None,
                &[
                    (HandStat::HitChance, 100.0),
                    (HandStat::DpsMultiplier, 1.0),
                    (HandStat::FireStoredHitMin, 0.0),
                    (HandStat::FireStoredHitMax, 0.0),
                    (HandStat::FireStoredCritMin, 0.0),
                    (HandStat::FireStoredCritMax, 0.0),
                ],
            );
        let ailments = AilmentChances::new(&DATA, AilmentMode::Average).unwrap();
        let secondary = SecondaryChances::new();
        let order: [&dyn Stage; 2] = if secondary_first {
            [&secondary, &ailments]
        } else {
            [&ailments, &secondary]
        };
        for stage in order {
            rig.run(stage, None).unwrap();
        }
        let on_hit = rig.stat(OutStat::KnockbackChanceOnHit);
        assert_eq!(on_hit, Some(want), "secondary first: {secondary_first}");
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

#[test]
fn each_buildup_reads_its_own_threshold_names_on_the_enemy() {
    let mut rig = stunning();
    rig.skill_mod(flag("PhysicalCanElectrocute"))
        .enemy_mod(modifier("HeavyStunThreshold", ModKind::Inc, 10.0))
        .enemy_mod(modifier("ElectrocuteThreshold", ModKind::Inc, 20.0))
        .enemy_mod(modifier("EnemyStunThreshold", ModKind::Inc, 30.0))
        .enemy_mod(modifier("EnemyAilmentThreshold", ModKind::Inc, 40.0))
        .chances(AilmentMode::Average);
    let heavy_stun = (POISE_AT_LEVEL_1 * 1.95_f64).floor();
    let heavy_stun_rate = game("HeavyStunDamageScale") / heavy_stun * 2.0 * 100.0;
    let electrocute = (POISE_AT_LEVEL_1 * 2.15_f64).floor();
    let electrocute_rate = game("ElectrocuteDamageScale") / electrocute * 100.0;
    let buildup = |stat| rig.stat(stat);
    assert_eq!(
        buildup(OutStat::HeavyStunBuildupAvg),
        Some((30.0 * 0.75 + 60.0 * 0.25) * heavy_stun_rate)
    );
    assert_eq!(
        buildup(OutStat::ElectrocuteBuildupAvg),
        Some((20.0 * 0.75 + 40.0 * 0.25) * electrocute_rate)
    );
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

/// A spell critting 20% of the time with no chance to chill, shock or knock back, whose
/// lightning hits average 100 and crits 300.
fn affecting(flags: &[&str], types: &[&'static str], data: &[(&str, ModValue)]) -> Rig {
    let mut rig = Rig::new(flags, types, data);
    let mut stats = no_averages();
    stats.extend([
        (HandStat::CritChance, 20.0),
        (HandStat::LightningHitAverage, 100.0),
        (HandStat::LightningCritAverage, 300.0),
        (HandStat::ChillChanceOnHit, 0.0),
        (HandStat::ChillChanceOnCrit, 0.0),
        (HandStat::ShockChanceOnHit, 0.0),
        (HandStat::ShockChanceOnCrit, 0.0),
        (HandStat::KnockbackChanceOnHit, 0.0),
        (HandStat::KnockbackChanceOnCrit, 0.0),
    ]);
    rig.pass(None, &stats);
    rig
}

fn effects(rig: &mut Rig, mode: BuffMode) {
    let stage = NonDamagingEffects::new(&DATA, mode).unwrap();
    rig.run(&stage, None).unwrap();
}

#[test]
fn shock_lasts_its_modified_duration_with_its_magnitude_once_inflicted() {
    for mode in [BuffMode::Effective, BuffMode::Unbuffed] {
        let mut rig = affecting(&["hit"], &[], &[]);
        rig.pass(
            None,
            &[
                (HandStat::ShockChanceOnHit, 50.0),
                (HandStat::ShockChanceOnCrit, 100.0),
            ],
        )
        .skill_mod(modifier("EnemyShockDuration", ModKind::Inc, 50.0))
        .skill_mod(modifier("EnemyShockMagnitude", ModKind::Inc, 20.0))
        .enemy_mod(modifier("SelfShockDuration", ModKind::More, 100.0))
        .enemy_mod(modifier("SelfShockMagnitude", ModKind::Inc, 50.0))
        .enemy_mod(modifier("BuffExpireFaster", ModKind::Inc, -90.0));
        effects(&mut rig, mode);
        let slow_cap = Tables::new(&DATA)
            .constant("misc", "BuffExpirationSlowCap")
            .unwrap();
        let debuff = if mode == BuffMode::Effective {
            1.0 / slow_cap.max(0.1)
        } else {
            1.0
        };
        let base = Tables::new(&DATA)
            .member(AILMENT_DATA, "Shock", "duration")
            .unwrap();
        assert_eq!(
            rig.stat(OutStat::ShockChance),
            Some(50.0 * 0.8 + 100.0 * 0.2)
        );
        let duration = base * 1.5 * 2.0 * debuff;
        assert_eq!(rig.stat(OutStat::ShockDuration), Some(duration), "{mode:?}");
        assert_eq!(rig.stat(OutStat::ShockEffectMod), Some(1.2 * 1.5));
        assert!(rig.has_flag("shock"));
        assert_eq!(rig.stat(OutStat::ChillChance), None);
    }
}

#[test]
fn an_ailment_with_no_application_writes_its_chance_and_nothing_else() {
    let mut rig = affecting(&["hit"], &[], &[]);
    rig.pass(
        None,
        &[
            (HandStat::CritChance, 0.0),
            (HandStat::ColdHitAverage, 500.0),
            (HandStat::ChillChanceOnCrit, 100.0),
        ],
    );
    effects(&mut rig, BuffMode::Effective);
    assert_eq!(rig.stat(OutStat::ChillChance), Some(0.0));
    assert_eq!(rig.stat(OutStat::ChillDuration), None);
    assert_eq!(rig.stat(OutStat::ChillEffectMod), None);
    assert!(!rig.has_flag("chill"));
}

#[test]
fn a_chilling_area_chills_by_its_magnitude_floored_and_capped() {
    for (max, want) in [(None, 50.0), (Some(70.0), 60.0)] {
        let mut rig = affecting(&[], &["ChillingArea"], &[]);
        rig.skill_mod(modifier("EnemyChillMagnitude", ModKind::Inc, 50.0))
            .skill_mod(modifier("AilmentMagnitude", ModKind::Inc, 10.0))
            .skill_mod(modifier("EnemyChillMagnitude", ModKind::More, 25.0))
            .skill_mod(modifier("EnemyChillDuration", ModKind::Inc, 20.0));
        if let Some(max) = max {
            rig.skill_mod(modifier("ChillMax", ModKind::Override, max));
        }
        effects(&mut rig, BuffMode::Effective);
        assert_eq!(rig.stat(OutStat::ChillEffectMod), Some(1.6 * 1.25));
        assert_eq!(rig.stat(OutStat::ChillDurationMod), Some(1.2));
        assert_eq!(rig.stat(OutStat::ChillSourceEffect), Some(want), "{max:?}");
        assert!(rig.has_flag("chill"));
    }
    let mut plain = affecting(&[], &[], &[]);
    effects(&mut plain, BuffMode::Effective);
    assert_eq!(plain.stat(OutStat::ChillEffectMod), None);
}

#[test]
fn knockback_distance_is_written_only_with_a_chance_to_knock_back() {
    let cases = [
        ("no chance", 0.0, 0.0, 0.0, None),
        ("certain on hit and crit", 100.0, 0.0, 100.0, Some(5.0)),
        ("the enemy's own chance", 0.0, 30.0, 30.0, Some(5.0)),
        ("capped at certain", 100.0, 30.0, 100.0, Some(5.0)),
    ];
    for (case, on_hit, enemy, chance, distance) in cases {
        let mut rig = affecting(&["hit"], &[], &[]);
        rig.pass(
            None,
            &[
                (HandStat::KnockbackChanceOnHit, on_hit),
                (HandStat::KnockbackChanceOnCrit, on_hit),
            ],
        )
        .skill_mod(modifier("EnemyKnockbackDistance", ModKind::Inc, 30.0))
        .enemy_mod(modifier("SelfKnockbackChance", ModKind::Base, enemy));
        effects(&mut rig, BuffMode::Effective);
        assert_eq!(rig.stat(OutStat::KnockbackChance), Some(chance), "{case}");
        assert_eq!(rig.stat(OutStat::KnockbackDistance), distance, "{case}");
    }
}

#[test]
fn stun_reads_the_skills_base_duration_and_the_threshold_reduction() {
    let half = ModValue::Number(0.5);
    for (data, base) in [(None, 0.35), (Some(half), 0.5)] {
        let data: Vec<_> = data
            .map(|value| ("baseStunDuration", value))
            .into_iter()
            .collect();
        let mut rig = affecting(&["hit"], &[], &data);
        rig.skill_mod(modifier("EnemyStunThreshold", ModKind::Inc, -100.0))
            .skill_mod(modifier("EnemyStunDuration", ModKind::Inc, 50.0))
            .skill_mod(modifier("EnemyStunDurationOnCrit", ModKind::Inc, 100.0))
            .enemy_mod(modifier("StunRecovery", ModKind::Inc, 100.0));
        effects(&mut rig, BuffMode::Effective);
        assert_eq!(rig.stat(OutStat::EnemyStunThresholdMod), Some(0.125));
        let want = base / 2.0 * (1.0 + (50.0 + 100.0 * 20.0 / 100.0) / 100.0);
        assert_eq!(rig.stat(OutStat::EnemyStunDuration), Some(want), "{base}");
    }
}

#[test]
fn freeze_duration_mod_adds_the_skills_and_the_enemys_increases() {
    let mut rig = affecting(&["hit"], &[], &[]);
    rig.skill_mod(modifier(
        "EnemyElementalAilmentDuration",
        ModKind::Inc,
        20.0,
    ))
    .enemy_mod(modifier("HoarfrostFreezeDuration", ModKind::Inc, 30.0));
    effects(&mut rig, BuffMode::Effective);
    assert_eq!(rig.stat(OutStat::FreezeDurationMod), Some(1.0 + 0.2 + 0.3));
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
