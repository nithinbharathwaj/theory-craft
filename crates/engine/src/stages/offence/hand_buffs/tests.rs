use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::model::{ActorLink, KeywordFlags, Modifier};
use tc_moddb::{Precision, QueryCfg};

use tc_core::calc::pob_math::lua;

use super::*;
use crate::test_data::DATA;
use crate::{
    ActiveSkill, ActorRef, EffectState, PassKind, SkillCalc, SkillData, SkillFlags, SkillId,
    SkillRef, State,
};

const PLAYER: ActorRef = ActorRef::Player;

struct Rig {
    actor: ActorRef,
    state: State,
    budget: RequestBudget,
    skill: SkillRef,
}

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

impl Rig {
    fn new(id: &str, types: &[&'static str], data: &[(&str, ModValue)]) -> Self {
        Self::new_as(PLAYER, id, types, data)
    }

    fn new_as(
        actor: ActorRef,
        id: &str,
        types: &[&'static str],
        data: &[(&str, ModValue)],
    ) -> Self {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        for actor in [PLAYER, ActorRef::Enemy, ActorRef::Minion] {
            state.add_actor(actor, &mut budget).unwrap();
        }
        for from in [PLAYER, ActorRef::Minion] {
            let link = state.link(from, ActorLink::Enemy, ActorRef::Enemy, &mut budget);
            link.unwrap();
        }
        let skill = SkillId::new(id).unwrap();
        let skill = state.add_skill(actor, skill, &mut budget).unwrap();
        let entries: BTreeMap<Box<str>, ModValue> = data
            .iter()
            .map(|(key, value)| (Box::from(*key), value.clone()))
            .collect();
        let mut cfg = QueryCfg::table();
        cfg.skill.types = types.iter().map(|name| skill_type(name)).collect();
        let calc = SkillCalc::new(
            SkillFlags::default(),
            SkillData::try_from(entries).unwrap(),
            cfg,
            [None, None],
        );
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        Self {
            actor,
            state,
            budget,
            skill,
        }
    }

    fn spell() -> Self {
        Self::new("ArcPlayer", &[], &[])
    }

    fn push_effect(&mut self, id: &str, mod_list: SkillRef) -> &mut Self {
        let effect = EffectState {
            effect: 0,
            level: 1.0,
            quality: 0.0,
            stat_set: 1.0,
            supports: Box::new([]),
            skill: ActiveSkill {
                id: id.into(),
                types: Box::new([]),
                flags: SkillFlags::default(),
                supports: Box::new([]),
                weapon_flags: [ModFlags::empty(); 2],
                mod_flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                disabled: None,
                mod_list,
                buffs: Box::new([]),
            },
        };
        self.state.push_effect(effect, &mut self.budget).unwrap();
        self
    }

    /// Adds the player's warcry `id` as an effect with its own skill data and mod list.
    fn with_warcry(&mut self, id: &str, data: &[(&str, f64)], mods: &[Modifier]) -> &mut Self {
        let skill = SkillId::new(id).unwrap();
        let skill = self
            .state
            .add_skill(PLAYER, skill, &mut self.budget)
            .unwrap();
        let entries: BTreeMap<Box<str>, ModValue> = data
            .iter()
            .map(|(key, value)| (Box::from(*key), ModValue::Number(*value)))
            .collect();
        let data = SkillData::try_from(entries).unwrap();
        let calc = SkillCalc::new(SkillFlags::default(), data, QueryCfg::table(), [None, None]);
        self.state
            .set_skill_calc(&skill, calc, &mut self.budget)
            .unwrap();
        let store = self.state.skill(&skill).unwrap().mod_list();
        for modifier in mods {
            let world = self.state.world_mut();
            world
                .add_mod(store, modifier.clone(), &mut self.budget)
                .unwrap();
        }
        self.push_effect(id, skill)
    }

    fn player_mod(&mut self, modifier: Modifier) -> &mut Self {
        let store = self.state.mod_db(PLAYER).unwrap();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
        self
    }

    fn set(&mut self, stat: OutStat, value: f64) -> &mut Self {
        let stats = self.state.stats_mut(PLAYER).unwrap();
        stats.set(stat, value, &mut self.budget).unwrap();
        self
    }

    fn flag_of(&self, stat: OutStat) -> Option<bool> {
        self.state.stats(PLAYER).unwrap().flag(stat)
    }

    fn skill_mod(&mut self, modifier: Modifier) -> &mut Self {
        let store = self.state.skill(&self.skill).unwrap().mod_list();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
        self
    }

    fn with_ctx<T>(
        &mut self,
        stage: &HandBuffs<'_>,
        run: impl FnOnce(&mut StageCtx<'_>, &InvocationId) -> T,
    ) -> T {
        let invocation = InvocationId {
            stage: ID,
            actor: self.actor,
            skill: Some(self.skill.clone()),
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, stage, &invocation);
        run(&mut ctx, &invocation)
    }

    fn run_with(
        &mut self,
        mode: BuffMode,
        ruthless: Option<RuthlessMode>,
    ) -> Result<(), CalcError> {
        let stage = HandBuffs::new(&DATA, mode, ruthless).unwrap();
        self.with_ctx(&stage, |ctx, invocation| stage.run(ctx, invocation))
    }

    fn skill_sum(&mut self, kind: ModKind, cfg: &QueryCfg, name: &str) -> f64 {
        let skill = self.skill.clone();
        let stage = HandBuffs::new(&DATA, BuffMode::Effective, None).unwrap();
        self.with_ctx(&stage, |ctx, _| {
            let mods = Mods::skill(ctx, &skill).unwrap();
            let names = names([name]);
            match kind {
                ModKind::More => mods.more(ctx, CfgSel::Given(cfg), &names),
                _ => mods.sum(ctx, kind, CfgSel::Given(cfg), &names),
            }
            .unwrap()
        })
    }

    fn skill_more(&mut self, name: &str) -> f64 {
        self.skill_sum(ModKind::More, &QueryCfg::table(), name)
    }

    fn run(&mut self) -> &mut Self {
        self.run_with(BuffMode::Effective, Some(RuthlessMode::Average))
            .unwrap();
        self
    }

    fn stat(&self, stat: OutStat) -> Option<f64> {
        self.state.stats(PLAYER).unwrap().get(stat)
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
fn a_plain_skill_writes_the_defaults_and_no_uptime() {
    let mut rig = Rig::spell();
    rig.run();
    for (stat, want) in [
        (OutStat::OffensiveWarcryEffect, Some(1.0)),
        (OutStat::MaxOffensiveWarcryEffect, Some(1.0)),
        (OutStat::TheoreticalOffensiveWarcryEffect, Some(1.0)),
        (OutStat::TheoreticalMaxOffensiveWarcryEffect, Some(1.0)),
        (OutStat::RallyingHitEffect, Some(1.0)),
        (OutStat::AilmentWarcryEffect, Some(1.0)),
        (OutStat::GlobalWarcryUptimeRatio, Some(0.0)),
        (OutStat::FistOfWarDamageEffect, Some(1.0)),
        (OutStat::AncestralCallDamageEffect, Some(1.0)),
        (OutStat::AncestralEmpowermentDamageEffect, Some(1.0)),
        (OutStat::AncestralEmpowermentCombinedDamageEffect, Some(1.0)),
        (OutStat::FistOfWarCooldown, Some(0.0)),
        (OutStat::AncestralCallCooldown, Some(0.0)),
        (OutStat::ExertedAttackUptimeRatio, Some(0.0)),
        (OutStat::BoostedAttackUptimeRatio, Some(0.0)),
        (OutStat::ExertedAttackAvgDmg, None),
    ] {
        assert_eq!(rig.stat(stat), want, "{stat:?}");
    }
    assert!(rig.mechanics().is_empty());
}

#[test]
fn outside_combat_the_ancestral_boost_cooldowns_are_not_written() {
    let mut rig = Rig::spell();
    rig.run_with(BuffMode::Buffed, None).unwrap();
    assert_eq!(rig.stat(OutStat::FistOfWarCooldown), None);
    assert_eq!(rig.stat(OutStat::AncestralCallCooldown), None);
}

#[test]
fn average_ruthless_blows_add_their_share_of_stun_buildup() {
    let mut rig = Rig::spell();
    rig.skill_mod(modifier("RuthlessBlowMaxCount", ModKind::Base, 3.0))
        .skill_mod(modifier("RuthlessBlowStunMultiplier", ModKind::Base, 200.0))
        .run();
    assert_eq!(rig.skill_more("EnemyHeavyStunBuildup"), 1.66);
    assert_eq!(rig.skill_more("DPS"), 1.0);
}

#[test]
fn max_ruthless_blows_cut_dps_to_one_hit_in_the_count() {
    let mut rig = Rig::spell();
    rig.skill_mod(modifier("RuthlessBlowMaxCount", ModKind::Base, 4.0));
    rig.run_with(BuffMode::Effective, Some(RuthlessMode::Max))
        .unwrap();
    assert_eq!(rig.skill_more("DPS"), 0.25);
}

#[test]
fn an_unknown_ruthless_mode_is_pobs_lua_error_only_with_ruthless_blows() {
    let mut rig = Rig::spell();
    rig.run_with(BuffMode::Effective, None).unwrap();
    rig.skill_mod(modifier("RuthlessBlowMaxCount", ModKind::Base, 4.0));
    assert!(matches!(
        rig.run_with(BuffMode::Effective, None),
        Err(CalcError::NotANumber {
            stat: "ruthlessBlowChance",
            ..
        })
    ));
}

#[test]
fn a_mirage_deals_ruthless_blows_only_with_more_uses_than_the_count() {
    let data = [("mirageUses", ModValue::Number(3.0))];
    let mut rig = Rig::new("ArcPlayer", &[], &data);
    rig.skill_mod(modifier("RuthlessBlowMaxCount", ModKind::Base, 3.0))
        .skill_mod(modifier("RuthlessBlowStunMultiplier", ModKind::Base, 100.0));
    let skill = rig.skill.clone();
    let mut calc = rig.state.skill_calc(&skill).unwrap().clone();
    calc.set_condition(None, VarId::from_pob("usedByMirage"), true);
    rig.state
        .set_skill_calc(&skill, calc, &mut rig.budget)
        .unwrap();
    rig.run();
    assert_eq!(rig.skill_more("EnemyHeavyStunBuildup"), 1.0);
}

#[test]
fn a_forced_empowered_uptime_adds_its_damage_and_hit_effect_once() {
    let mut rig = Rig::spell();
    rig.skill_mod(flag("MaxEmpoweredUptimeRatio"))
        .skill_mod(modifier("EmpoweredIncrease", ModKind::Inc, 40.0))
        .run();
    assert_eq!(rig.stat(OutStat::ExertedAttackUptimeRatio), Some(100.0));
    assert_eq!(rig.stat(OutStat::ExertedAttackAvgDmg), Some(1.4));
    assert_eq!(rig.stat(OutStat::ExertedAttackHitEffect), Some(1.4));
    assert_eq!(rig.stat(OutStat::ExertedAttackMaxHitEffect), Some(1.4));
    let calculated = OutStat::ExertedAttackUptimeRatioCalculated;
    assert_eq!(
        rig.state.stats(PLAYER).unwrap().flag(calculated),
        Some(true)
    );
    let mut attack = QueryCfg::table();
    attack.flags = ModFlags::ATTACK;
    let damage = |rig: &mut Rig| rig.skill_sum(ModKind::Inc, &attack, "Damage");
    assert_eq!(damage(&mut rig), 40.0);
    rig.run();
    assert_eq!(damage(&mut rig), 40.0);
}

#[test]
fn an_infernal_cry_uptime_scales_empowered_damage() {
    let mut rig = Rig::spell();
    rig.set(OutStat::InfernalCryUptimeRatio, 50.0)
        .skill_mod(modifier("EmpoweredIncrease", ModKind::Inc, 40.0))
        .run();
    assert_eq!(rig.stat(OutStat::ExertedAttackUptimeRatio), Some(50.0));
    assert_eq!(
        rig.stat(OutStat::ExertedAttackHitEffect),
        Some(1.4 * 50.0 / 100.0)
    );
    assert_eq!(rig.stat(OutStat::BoostedAttackUptimeRatio), Some(0.0));
}

#[test]
fn a_boosted_uptime_is_reported_unsupported() {
    let mut rig = Rig::spell();
    rig.skill_mod(flag("MaxBoostedUptimeRatio")).run();
    assert_eq!(rig.stat(OutStat::BoostedAttackUptimeRatio), Some(100.0));
    assert_eq!(rig.stat(OutStat::ExertedAttackUptimeRatio), Some(100.0));
    assert_eq!(rig.mechanics(), [ANCESTRAL_BOOST]);
}

#[test]
fn a_fist_of_war_slam_is_reported_unsupported_but_not_a_vaal_one() {
    let mut rig = Rig::new("Slam", &["Slam"], &[]);
    rig.skill_mod(modifier("FistOfWarCooldown", ModKind::Base, 4.0))
        .run();
    assert_eq!(rig.stat(OutStat::FistOfWarCooldown), Some(4.0));
    assert_eq!(rig.mechanics(), [ANCESTRAL_BOOST]);
    let mut vaal = Rig::new("Slam", &["Slam", "Vaal"], &[]);
    vaal.skill_mod(modifier("FistOfWarCooldown", ModKind::Base, 4.0))
        .run();
    assert!(vaal.mechanics().is_empty());
}

#[test]
fn an_ancestral_call_on_a_channelled_skill_is_not_boosted() {
    let mut rig = Rig::new("Strike", &["Channel"], &[]);
    rig.skill_mod(modifier("AncestralCallCooldown", ModKind::Base, 2.0))
        .run();
    assert_eq!(rig.stat(OutStat::AncestralCallCooldown), Some(2.0));
    assert!(rig.mechanics().is_empty());
    let mut rig = Rig::new("Strike", &["Melee"], &[]);
    rig.skill_mod(modifier("AncestralCallCooldown", ModKind::Base, 2.0))
        .run();
    assert_eq!(rig.mechanics(), [ANCESTRAL_BOOST]);
}

/// The server tick rate, `data.misc.ServerTickRate`.
const TICK: f64 = 1.0 / 0.033;

/// Infernal Cry with an 8 second cooldown and duration, a 0.8 second cast time and 25%
/// increased warcry speed: a 0.64 second cast time.
fn infernal(rig: &mut Rig) -> &mut Rig {
    let mods = [
        modifier("WarcryCastTime", ModKind::Base, 0.8),
        modifier("WarcrySpeed", ModKind::Inc, 25.0),
    ];
    let data = [("cooldown", 8.0), ("duration", 8.0), ("storedUses", 1.0)];
    rig.with_warcry("InfernalCryPlayer", &data, &mods)
}

/// A melee attack at 2 attacks per second whose player has 3 Infernal empowers and 40% of
/// damage gained as extra fire from Infernal Cry.
fn melee_beside_infernal(types: &[&'static str]) -> Rig {
    let mut rig = Rig::new("Strike", types, &[]);
    rig.set(OutStat::Speed, 2.0)
        .set(OutStat::ActionSpeedMod, 1.0)
        .player_mod(modifier("NumInfernalEmpowers", ModKind::Base, 3.0))
        .player_mod(modifier("InfernalExtraFireDamage", ModKind::Base, 40.0));
    infernal(&mut rig);
    rig
}

fn melee_fire_gain(rig: &mut Rig) -> f64 {
    let mut melee = QueryCfg::table();
    melee.flags = ModFlags::MELEE;
    rig.skill_sum(ModKind::Base, &melee, "DamageGainAsFire")
}

#[test]
fn infernal_cry_exerts_a_melee_attack_for_its_empowers_over_its_cooldown_and_cast_time() {
    let mut rig = melee_beside_infernal(&["Melee"]);
    rig.run();
    let cooldown = (8.0 * TICK).ceil() / TICK;
    let uptime = lua::min(3.0 / 2.0 / (cooldown + 0.64), 1.0) * 100.0;
    for (stat, want) in [
        (OutStat::InfernalCryDuration, 8.0),
        (OutStat::InfernalCryCooldown, cooldown),
        (OutStat::InfernalCryCastTime, 0.64),
        (OutStat::InfernalEmpoweredCount, 3.0),
        (OutStat::InfernalCryUptimeRatio, uptime),
        (OutStat::GlobalWarcryUptimeRatio, uptime),
        (OutStat::ExertedAttackUptimeRatio, uptime),
    ] {
        assert_eq!(rig.stat(stat), Some(want), "{stat:?}");
    }
    assert_eq!(rig.flag_of(OutStat::InfernalCryCalculated), Some(true));
    assert_eq!(
        rig.flag_of(OutStat::CreateWarcryOffensiveCalcSection),
        Some(true)
    );
    assert_eq!(melee_fire_gain(&mut rig), 40.0 * uptime / 100.0);
    rig.run();
    assert_eq!(melee_fire_gain(&mut rig), 40.0 * uptime / 100.0);
    assert_eq!(rig.stat(OutStat::GlobalWarcryUptimeRatio), Some(0.0));
    assert_eq!(rig.stat(OutStat::InfernalCryUptimeRatio), Some(uptime));
    assert!(rig.mechanics().is_empty());
}

#[test]
fn infernal_cry_does_not_exert_unbuffed_a_spell_or_a_triggered_attack() {
    let mut unbuffed = melee_beside_infernal(&["Melee"]);
    unbuffed.run_with(BuffMode::Unbuffed, None).unwrap();
    let mut spell = melee_beside_infernal(&[]);
    spell.run();
    let mut triggered = melee_beside_infernal(&["Melee", "Triggered"]);
    triggered.run();
    for rig in [&unbuffed, &spell, &triggered] {
        assert_eq!(rig.stat(OutStat::InfernalCryUptimeRatio), None);
        assert_eq!(rig.flag_of(OutStat::InfernalCryCalculated), None);
        assert!(rig.mechanics().is_empty());
    }
}

#[test]
fn the_warcry_max_hit_gains_all_of_infernal_cry_and_seismic_cry_more_area() {
    let mut rig = melee_beside_infernal(&["Melee", "Slam"]);
    let seismic = [modifier("WarcryCastTime", ModKind::Base, 1.0)];
    rig.with_warcry("SeismicCryPlayer", &[("cooldown", 6.0)], &seismic)
        .player_mod(modifier("SeismicMoreAoE", ModKind::Base, 50.0))
        .skill_mod(flag("Condition:WarcryMaxHit"))
        .run();
    assert_eq!(melee_fire_gain(&mut rig), 40.0);
    assert_eq!(rig.skill_more("AreaOfEffect"), 1.5);
    assert_eq!(rig.stat(OutStat::SeismicExertsCount), Some(0.0));
    assert_eq!(rig.stat(OutStat::SeismicUpTimeRatio), Some(0.0));
    assert_eq!(rig.flag_of(OutStat::SeismicCryCalculated), Some(true));
    assert_eq!(rig.mechanics(), [WARCRIES]);
}

#[test]
fn seismic_cry_scales_its_more_area_by_its_uptime_rounded_down_with_its_own_stored_uses() {
    let mut rig = Rig::new("Slam", &["Slam"], &[]);
    let seismic = [
        modifier("WarcryCastTime", ModKind::Base, 1.0),
        modifier("AdditionalCooldownUses", ModKind::Base, 1.0),
    ];
    rig.set(OutStat::Speed, 1.0)
        .set(OutStat::ActionSpeedMod, 1.0)
        .with_warcry(
            "SeismicCryPlayer",
            &[("cooldown", 4.0), ("storedUses", 1.0)],
            &seismic,
        )
        .player_mod(modifier("NumSeismicExerts", ModKind::Base, 3.0))
        .player_mod(modifier("SeismicMoreAoE", ModKind::Base, 33.0))
        .run();
    let uptime = 3.0 / (4.0 + 1.0) * 100.0;
    assert_eq!(rig.stat(OutStat::SeismicCryCooldown), Some(4.0));
    assert_eq!(rig.stat(OutStat::SeismicUpTimeRatio), Some(uptime));
    let more = (33.0 / 100.0 * uptime).floor();
    assert_eq!(rig.skill_more("AreaOfEffect"), 1.0 + more / 100.0);
    assert_eq!(rig.mechanics(), [WARCRIES]);
}

#[test]
fn ancestral_cry_exerts_only_a_single_target_melee_attack_times_its_added_uses() {
    let mods = [
        modifier("WarcryCastTime", ModKind::Base, 1.0),
        modifier("AdditionalCooldownUses", ModKind::Base, 2.0),
    ];
    let ancestral = |types: &[&'static str]| {
        let mut rig = Rig::new("Strike", types, &[]);
        rig.set(OutStat::Speed, 1.0)
            .set(OutStat::ActionSpeedMod, 1.0)
            .with_warcry("AncestralCryPlayer", &[("cooldown", 10.0)], &mods)
            .player_mod(modifier("NumAncestralExerts", ModKind::Base, 4.0))
            .run();
        rig
    };
    let rig = ancestral(&["MeleeSingleTarget"]);
    let uptime = lua::min(100.0, lua::min(4.0 / 11.0, 1.0) * 100.0 * 2.0);
    assert_eq!(rig.stat(OutStat::AncestralCryCooldown), Some(10.0));
    assert_eq!(rig.stat(OutStat::AncestralCryCastTime), Some(1.0));
    assert_eq!(rig.stat(OutStat::AncestralExertsCount), Some(4.0));
    assert_eq!(rig.stat(OutStat::AncestralUpTimeRatio), Some(uptime));
    assert_eq!(rig.stat(OutStat::GlobalWarcryUptimeRatio), Some(uptime));
    assert_eq!(rig.flag_of(OutStat::AncestralCryCalculated), Some(true));
    assert_eq!(rig.flag_of(OutStat::CreateWarcryOffensiveCalcSection), None);
    assert_eq!(rig.stat(OutStat::ExertedAttackUptimeRatio), Some(0.0));
    let melee = ancestral(&["Melee"]);
    assert_eq!(melee.stat(OutStat::AncestralUpTimeRatio), None);
}

#[test]
fn a_minion_whose_skill_list_is_not_modelled_reports_warcries_unless_it_cannot_exert() {
    let mut rig = Rig::new_as(ActorRef::Minion, "Strike", &["Melee"], &[]);
    rig.run();
    assert_eq!(rig.mechanics(), [WARCRIES]);
    let mut triggered = Rig::new_as(ActorRef::Minion, "Strike", &["Triggered"], &[]);
    triggered.run();
    assert!(triggered.mechanics().is_empty());
}

#[test]
fn the_warcry_max_hit_shows_the_skill_as_an_average_hit() {
    let mut rig = Rig::spell();
    rig.skill_mod(flag("Condition:WarcryMaxHit")).run();
    let calc = rig.state.skill_calc(&rig.skill).unwrap();
    assert!(calc.flags.contains("showAverage"));
    assert!(!calc.flags.contains("notAverage"));
    assert_eq!(calc.data.get("showAverage"), Some(&ModValue::Bool(true)));
}
