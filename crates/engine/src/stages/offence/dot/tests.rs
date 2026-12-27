use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::calc::damage::DamageTypeMap;
use tc_core::model::{ActorLink, KeywordFlags, ModFlags, ModKind, ModValue, Modifier, SkillTypeId};
use tc_core::stats::OutStat;
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::stages::offence::BuffMode;
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::test_data::DATA;
use crate::{
    ActorRef, CalcError, DiagnosticKind, InvocationId, PassKind, SkillCalc, SkillData, SkillFlags,
    SkillId, SkillRef, Stage, StageCtx, State,
};

const PLAYER: ActorRef = ActorRef::Player;
const ENEMY: ActorRef = ActorRef::Enemy;

fn modifier(name: &str, kind: ModKind, value: f64) -> Modifier {
    NewMod::new(name, kind, value).build()
}

fn flag(name: &str) -> Modifier {
    NewMod::new(name, ModKind::Flag, true).build()
}

fn skill_type(name: &'static str) -> SkillTypeId {
    let value = Tables::new(&DATA).constant("SkillType", name).unwrap();
    SkillTypeId::from_pob(value).unwrap()
}

fn cap() -> f64 {
    Tables::new(&DATA).constant("misc", "DotDpsCap").unwrap()
}

struct Rig {
    state: State,
    budget: RequestBudget,
    skill: SkillRef,
}

impl Rig {
    fn new(flags: &[&str], data: &[(&str, ModValue)], cfg: QueryCfg) -> Self {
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
        let data: BTreeMap<Box<str>, ModValue> = (data.iter())
            .map(|(key, value)| ((*key).into(), value.clone()))
            .collect();
        let calc = SkillCalc::new(
            SkillFlags::from_iter(flags.iter().copied()),
            SkillData::try_from(data).unwrap(),
            cfg,
            [None, None],
        );
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        Self {
            state,
            budget,
            skill,
        }
    }

    fn chaos_spell() -> Self {
        Self::with_data(&[("ChaosDot", ModValue::Number(10.0))])
    }

    fn with_data(data: &[(&str, ModValue)]) -> Self {
        let mut cfg = QueryCfg::table();
        cfg.flags = ModFlags::SPELL | ModFlags::HIT | ModFlags::AREA;
        cfg.keyword_flags = Some(KeywordFlags::SPELL | KeywordFlags::HIT);
        Self::new(&[], data, cfg)
    }

    fn skill_mod(&mut self, modifier: Modifier) -> &mut Self {
        let store = self.state.skill(&self.skill).unwrap().mod_list();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
        self
    }

    fn actor_mod(&mut self, actor: ActorRef, modifier: Modifier) -> &mut Self {
        let store = self.state.mod_db(actor).unwrap();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
        self
    }

    fn out(&mut self, stat: OutStat, value: f64) -> &mut Self {
        let budget = &mut self.budget;
        self.state.set_stat(PLAYER, stat, value, budget).unwrap();
        self
    }

    fn run(&mut self, stage: &dyn Stage) -> Result<(), CalcError> {
        let invocation = InvocationId {
            stage: stage.id(),
            actor: PLAYER,
            skill: Some(self.skill.clone()),
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, stage, &invocation);
        stage.run(&mut ctx, &invocation)
    }

    fn skill_dot(&mut self, mode: BuffMode) -> &mut Self {
        let stage = SkillDot::new(&DATA, mode, DamageTypeMap::from_fn(|_| None)).unwrap();
        self.run(&stage).unwrap();
        self
    }

    fn combined(&mut self) -> Result<(), CalcError> {
        self.run(&CombinedDps::new(&DATA).unwrap())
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
fn skill_dot_scales_the_base_and_meets_the_enemy_resist_and_damage_taken() {
    let mut rig = Rig::chaos_spell();
    rig.skill_mod(modifier("Damage", ModKind::Inc, 50.0))
        .skill_mod(modifier("ChaosDamage", ModKind::More, 20.0))
        .skill_mod(modifier("DotMultiplier", ModKind::Base, 10.0))
        .skill_mod(modifier("ChaosDotMultiplier", ModKind::Base, 20.0))
        .actor_mod(ENEMY, modifier("ChaosResist", ModKind::Base, 25.0))
        .actor_mod(ENEMY, modifier("DamageTakenOverTime", ModKind::Inc, 10.0))
        .skill_dot(BuffMode::Effective);
    let effective = (1.0 - 25.0 / 100.0) * (1.0 + 10.0 / 100.0) * 1.0;
    let total = 10.0 * 1.5 * 1.2 * (1.0 + 30.0 / 100.0) * 1.0 * effective;
    assert_eq!(rig.stat(OutStat::ChaosDotEffMult), Some(effective));
    assert_eq!(rig.stat(OutStat::ChaosDot), Some(total));
    for stat in [
        OutStat::TotalDotInstance,
        OutStat::TotalDot,
        OutStat::TotalDotCalcSection,
    ] {
        assert_eq!(rig.stat(stat), Some(total), "{stat:?}");
    }
    assert!(rig.has_flag("dot"));
    assert_eq!(rig.stat(OutStat::FireDot), None);
    assert!(rig.mechanics().is_empty());
}

#[test]
fn skill_dot_outside_effective_mode_ignores_the_enemy() {
    let mut rig = Rig::chaos_spell();
    rig.actor_mod(ENEMY, modifier("ChaosResist", ModKind::Base, 25.0))
        .skill_dot(BuffMode::Buffed);
    assert_eq!(rig.stat(OutStat::ChaosDot), Some(10.0));
    assert_eq!(rig.stat(OutStat::ChaosDotEffMult), None);
}

#[test]
fn skill_dot_of_an_element_adds_the_elemental_damage_and_damage_taken() {
    let mut rig = Rig::with_data(&[("FireDot", ModValue::Number(100.0))]);
    rig.skill_mod(modifier("ElementalDamage", ModKind::Inc, 50.0))
        .actor_mod(ENEMY, modifier("FireDamageTaken", ModKind::Inc, 10.0))
        .actor_mod(ENEMY, modifier("ElementalDamageTaken", ModKind::Inc, 20.0))
        .actor_mod(ENEMY, modifier("ElementalDamageTaken", ModKind::More, 50.0))
        .skill_dot(BuffMode::Effective);
    let effective = 1.0 * (1.0 + 30.0 / 100.0) * 1.5;
    assert_eq!(rig.stat(OutStat::FireDotEffMult), Some(effective));
    assert_eq!(rig.stat(OutStat::FireDot), Some(100.0 * 1.5 * effective));
}

#[test]
fn skill_dot_of_physical_damage_meets_the_capped_physical_damage_reduction() {
    let mut rig = Rig::with_data(&[("PhysicalDot", ModValue::Number(100.0))]);
    rig.actor_mod(
        ENEMY,
        modifier("PhysicalDamageReduction", ModKind::Base, 90.0),
    )
    .actor_mod(ENEMY, modifier("PhysicalResist", ModKind::Base, 50.0))
    .skill_dot(BuffMode::Effective);
    assert_eq!(rig.stat(OutStat::PhysicalDotEffMult), Some(0.25));
    assert_eq!(rig.stat(OutStat::PhysicalDot), Some(25.0));
}

#[test]
fn skill_dot_cfg_drops_area_spell_and_hit_unless_the_skill_data_keeps_them() {
    let scaled = |data: &[(&str, ModValue)]| {
        let mut rig = Rig::with_data(data);
        for flags in [ModFlags::AREA, ModFlags::SPELL] {
            let more = NewMod::new("Damage", ModKind::More, 100.0).flags(flags);
            rig.skill_mod(more.build());
        }
        let hit = NewMod::new("Damage", ModKind::More, 100.0).keyword_flags(KeywordFlags::HIT);
        let dot = NewMod::new("Damage", ModKind::More, 100.0)
            .flags(ModFlags::DOT)
            .keyword_flags(KeywordFlags::CHAOS_DOT);
        let taken = NewMod::new("DamageTaken", ModKind::More, 100.0).flags(ModFlags::SPELL);
        rig.skill_mod(hit.build())
            .skill_mod(dot.build())
            .actor_mod(ENEMY, taken.build())
            .skill_dot(BuffMode::Effective);
        rig.stat(OutStat::ChaosDot).unwrap()
    };
    let base = ("ChaosDot", ModValue::Number(10.0));
    assert_eq!(scaled(std::slice::from_ref(&base)), 20.0);
    let area = ("dotIsArea", ModValue::Bool(true));
    assert_eq!(scaled(&[base.clone(), area]), 40.0);
    let spell = ("dotIsSpell", ModValue::Bool(true));
    assert_eq!(scaled(&[base, spell]), 40.0);
}

#[test]
fn skill_dot_cfg_drops_attack_projectile_and_hit_unless_the_skill_data_keeps_them() {
    let scaled = |kept: Option<&str>| {
        let mut data = vec![("ChaosDot", ModValue::Number(10.0))];
        data.extend(kept.map(|key| (key, ModValue::Bool(true))));
        let mut cfg = QueryCfg::table();
        cfg.flags = ModFlags::ATTACK | ModFlags::PROJECTILE | ModFlags::HIT;
        let mut rig = Rig::new(&[], &data, cfg);
        for flags in [ModFlags::ATTACK, ModFlags::PROJECTILE, ModFlags::HIT] {
            let more = NewMod::new("Damage", ModKind::More, 100.0).flags(flags);
            rig.skill_mod(more.build());
        }
        rig.skill_dot(BuffMode::Buffed);
        rig.stat(OutStat::ChaosDot).unwrap()
    };
    assert_eq!(scaled(None), 10.0);
    for key in ["dotIsAttack", "dotIsProjectile", "dotIsHit"] {
        assert_eq!(scaled(Some(key)), 20.0, "{key}");
    }
}

#[test]
fn skill_dot_multiplier_override_replaces_both_sums() {
    let mut rig = Rig::chaos_spell();
    rig.skill_mod(modifier("DotMultiplier", ModKind::Override, 50.0))
        .skill_mod(modifier("ChaosDotMultiplier", ModKind::Base, 20.0))
        .skill_dot(BuffMode::Buffed);
    assert_eq!(rig.stat(OutStat::ChaosDot), Some(15.0));
}

#[test]
fn skill_dot_of_an_aura_scales_by_aura_effect_and_magnitude_unless_remote_mined() {
    let dot = |types: &[&'static str]| {
        let mut cfg = QueryCfg::table();
        cfg.skill.types = types.iter().map(|name| skill_type(name)).collect();
        let mut rig = Rig::new(&[], &[("ChaosDot", ModValue::Number(10.0))], cfg);
        rig.skill_mod(modifier("AuraEffect", ModKind::Inc, 50.0))
            .skill_mod(modifier("Magnitude", ModKind::Inc, 20.0))
            .skill_dot(BuffMode::Buffed);
        rig.stat(OutStat::ChaosDot).unwrap()
    };
    assert_eq!(dot(&[]), 10.0);
    assert_eq!(dot(&["Aura"]), 10.0 * 1.5 * 1.2);
    assert_eq!(dot(&["Aura", "RemoteMined"]), 10.0);
}

#[test]
fn skill_dot_is_not_dealt_without_dot_or_the_damage_type() {
    for name in ["DealNoDamageOverTime", "DealNoChaos", "DealNoDamage"] {
        let mut rig = Rig::chaos_spell();
        rig.skill_mod(flag(name)).skill_dot(BuffMode::Effective);
        assert_eq!(rig.stat(OutStat::ChaosDot), None, "{name}");
        assert_eq!(rig.stat(OutStat::TotalDot), Some(0.0), "{name}");
        assert!(!rig.has_flag("dot"), "{name}");
    }
}

#[test]
fn skill_dot_caps_the_instance_after_each_type() {
    let huge = ModValue::Number(cap());
    let mut rig = Rig::with_data(&[("FireDot", huge.clone()), ("ChaosDot", huge)]);
    rig.skill_dot(BuffMode::Buffed);
    assert_eq!(rig.stat(OutStat::TotalDotInstance), Some(cap()));
    assert_eq!(rig.stat(OutStat::TotalDot), Some(cap()));
}

#[test]
fn corrupting_blood_moves_the_instance_out_of_the_skill_dot() {
    let mut rig = Rig::chaos_spell();
    rig.skill_mod(flag("dotIsCorruptingBlood"))
        .skill_dot(BuffMode::Buffed);
    assert_eq!(rig.stat(OutStat::TotalDot), Some(0.0));
    assert_eq!(rig.stat(OutStat::TotalDotCalcSection), Some(10.0));
    assert_eq!(rig.stat(OutStat::CorruptingBloodDPS), Some(10.0));
}

#[test]
fn skill_dot_reports_decay_burning_ground_and_the_variants_it_does_not_calculate() {
    let mut rig = Rig::with_data(&[("decay", ModValue::Number(50.0))]);
    rig.skill_dot(BuffMode::Buffed);
    assert_eq!(rig.mechanics(), [DECAY]);
    let mut rig = Rig::with_data(&[("ChaosDotIfDecay", ModValue::Number(50.0))]);
    rig.skill_dot(BuffMode::Buffed);
    assert_eq!(rig.mechanics(), [DECAY]);
    let mut rig = Rig::chaos_spell();
    rig.actor_mod(PLAYER, modifier("DropsBurningGround", ModKind::Base, 30.0))
        .skill_mod(flag("DotCanStack"))
        .skill_dot(BuffMode::Buffed);
    assert_eq!(rig.mechanics(), [DROPS_BURNING_GROUND, DOT_VARIANT]);
    let mut rig = Rig::with_data(&[("decay", ModValue::Number(50.0))]);
    rig.actor_mod(PLAYER, modifier("DropsBurningGround", ModKind::Base, 30.0))
        .skill_mod(flag("DealNoDamageOverTime"))
        .skill_dot(BuffMode::Buffed);
    assert!(rig.mechanics().is_empty());
}

fn hits(flags: &[&str], data: &[(&str, ModValue)]) -> Rig {
    let mut rig = Rig::new(flags, data, QueryCfg::table());
    rig.out(OutStat::TotalDPS, 100.0)
        .out(OutStat::AverageDamage, 50.0)
        .out(OutStat::CullMultiplier, 1.0)
        .out(OutStat::ReservationDpsMultiplier, 1.0)
        .out(OutStat::TotalDot, 0.0);
    rig
}

#[test]
fn combined_dps_of_hits_alone_is_the_hit_dps_with_culling_and_reservation() {
    let mut rig = hits(&[], &[]);
    rig.out(OutStat::CullMultiplier, 1.25)
        .out(OutStat::ReservationDpsMultiplier, 1.5);
    rig.combined().unwrap();
    assert_eq!(rig.stat(OutStat::CullingDPS), Some(25.0));
    assert_eq!(rig.stat(OutStat::ReservationDPS), Some(50.0));
    assert_eq!(rig.stat(OutStat::CombinedDPS), Some(100.0 * 1.25 * 1.5));
    assert_eq!(rig.stat(OutStat::CombinedAvg), Some(100.0));
    assert_eq!(rig.stat(OutStat::TotalDotDPS), Some(0.0));
    assert_eq!(rig.stat(OutStat::WithDotDPS), None);
    for stat in [
        OutStat::WithBleedDPS,
        OutStat::WithPoisonDPS,
        OutStat::WithIgniteDPS,
    ] {
        assert_eq!(rig.stat(stat), Some(100.0), "{stat:?}");
    }
    assert_eq!(
        rig.state
            .stats(PLAYER)
            .unwrap()
            .flag(OutStat::ShowTotalDotDPS),
        None
    );
}

#[test]
fn combined_dps_culling_below_one_counts_as_none() {
    let mut rig = hits(&[], &[]);
    rig.out(OutStat::CullMultiplier, 0.5);
    rig.combined().unwrap();
    assert_eq!(rig.stat(OutStat::CullingDPS), Some(0.0));
    assert_eq!(rig.stat(OutStat::CombinedDPS), Some(100.0));
}

#[test]
fn combined_dps_adds_the_skill_dot_and_each_ailment() {
    let mut rig = hits(&["dot", "ignite", "poison", "poisonCanStack"], &[]);
    rig.out(OutStat::TotalDot, 20.0)
        .out(OutStat::IgniteDPS, 5.0)
        .out(OutStat::PoisonDPS, 2.0)
        .out(OutStat::TotalPoisonDPS, 3.0)
        .out(OutStat::BleedDPS, 7.0)
        .out(OutStat::BurningGroundDPS, 11.0)
        .out(OutStat::CorruptingBloodDPS, 13.0)
        .out(OutStat::CausticGroundDPS, 17.0)
        .out(OutStat::DecayDPS, 19.0);
    rig.combined().unwrap();
    assert_eq!(rig.stat(OutStat::WithDotDPS), Some(120.0));
    assert_eq!(rig.stat(OutStat::WithIgniteDPS), Some(105.0));
    assert_eq!(rig.stat(OutStat::WithPoisonDPS), Some(103.0));
    assert_eq!(rig.stat(OutStat::WithBleedDPS), Some(100.0));
    let total = 20.0 + 3.0 + 17.0 + 5.0 + 11.0 + 7.0 + 13.0 + 19.0;
    assert_eq!(rig.stat(OutStat::TotalDotDPS), Some(total));
    assert_eq!(rig.stat(OutStat::CombinedDPS), Some(100.0 + total));
    assert_eq!(rig.stat(OutStat::CombinedAvg), Some(100.0));
}

fn stacking_ignite_and_bleed(data: &[(&str, ModValue)]) -> Rig {
    let flags = ["ignite", "igniteCanStack", "bleed", "bleedCanStack"];
    let mut rig = hits(&flags, data);
    rig.out(OutStat::IgniteDPS, 5.0)
        .out(OutStat::TotalIgniteDPS, 9.0)
        .out(OutStat::IgniteDamage, 8.0)
        .out(OutStat::BleedDPS, 2.0)
        .out(OutStat::TotalBleedDPS, 4.0)
        .out(OutStat::BleedDamage, 3.0);
    rig.combined().unwrap();
    rig
}

#[test]
fn combined_dps_of_stacking_ailments_adds_their_total_dps() {
    let rig = stacking_ignite_and_bleed(&[]);
    assert_eq!(rig.stat(OutStat::WithIgniteDPS), Some(109.0));
    assert_eq!(rig.stat(OutStat::WithBleedDPS), Some(104.0));
    assert_eq!(rig.stat(OutStat::TotalDotDPS), Some(13.0));
    assert_eq!(rig.stat(OutStat::CombinedDPS), Some(113.0));
    assert_eq!(rig.stat(OutStat::CombinedAvg), Some(100.0));
}

#[test]
fn combined_dps_of_stacking_ailments_showing_average_keeps_the_last_ailments_damage() {
    let rig = stacking_ignite_and_bleed(&[("showAverage", ModValue::Bool(true))]);
    assert_eq!(rig.stat(OutStat::WithIgniteDPS), None);
    assert_eq!(rig.stat(OutStat::WithBleedDPS), None);
    assert_eq!(rig.stat(OutStat::CombinedAvg), Some(50.0 + 8.0));
    assert_eq!(rig.stat(OutStat::TotalDotDPS), Some(13.0));
    assert_eq!(rig.stat(OutStat::CombinedDPS), Some(50.0));
}

#[test]
fn combined_dps_caps_the_total_dot_and_flags_it() {
    let mut rig = hits(&["dot"], &[]);
    rig.out(OutStat::TotalDot, cap())
        .out(OutStat::IgniteDPS, 1.0);
    rig.combined().unwrap();
    assert_eq!(rig.stat(OutStat::TotalDotDPS), Some(cap()));
    let stats = rig.state.stats(PLAYER).unwrap();
    assert_eq!(stats.flag(OutStat::ShowTotalDotDPS), Some(true));
}

#[test]
fn combined_dps_of_a_skill_showing_average_adds_ailment_damage_to_the_average_only() {
    let average = [("showAverage", ModValue::Bool(true))];
    let flags = ["bleed", "poison", "poisonCanStack", "ignite"];
    let mut rig = hits(&flags, &average);
    rig.out(OutStat::BleedDamage, 3.0)
        .out(OutStat::PoisonDamage, 4.0)
        .out(OutStat::IgniteDPS, 5.0)
        .out(OutStat::IgniteDamage, 8.0);
    rig.combined().unwrap();
    assert_eq!(rig.stat(OutStat::WithBleedDPS), Some(53.0));
    assert_eq!(rig.stat(OutStat::WithPoisonDPS), None);
    assert_eq!(rig.stat(OutStat::WithIgniteDPS), Some(58.0));
    assert_eq!(rig.stat(OutStat::CombinedAvg), Some(50.0 + 4.0 + 8.0));
    assert_eq!(rig.stat(OutStat::TotalDotDPS), Some(5.0));
    assert_eq!(rig.stat(OutStat::CombinedDPS), Some(50.0));
}

#[test]
fn combined_dps_without_the_stats_it_adds_is_pobs_lua_error() {
    let mut rig = Rig::new(&[], &[], QueryCfg::table());
    let error = rig.combined().unwrap_err();
    assert!(
        matches!(
            error,
            CalcError::NotANumber {
                stat: "TotalDPS",
                ..
            }
        ),
        "{error:?}"
    );
    let mut rig = hits(&["ignite"], &[]);
    let error = rig.combined().unwrap_err();
    assert!(
        matches!(
            error,
            CalcError::NotANumber {
                stat: "IgniteDPS",
                ..
            }
        ),
        "{error:?}"
    );
}
