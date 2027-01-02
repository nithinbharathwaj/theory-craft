use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::calc::dps::HitAverages;
use tc_core::model::{ModKind, ModValue, Modifier, SkillTypeId};
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::test_data::DATA;
use crate::{ActorRef, Hand, PassKind, SkillCalc, SkillData, SkillFlags, SkillId, SkillRef, State};

const PLAYER: ActorRef = ActorRef::Player;
const AVERAGES: HitAverages = HitAverages {
    hit: 10.0,
    crit: 30.0,
};

struct Rig {
    state: State,
    budget: RequestBudget,
    skill: SkillRef,
}

fn skill_type(name: &'static str) -> SkillTypeId {
    let value = Tables::new(&DATA).constant("SkillType", name).unwrap();
    SkillTypeId::from_pob(value).unwrap()
}

fn flag(name: &str) -> Modifier {
    NewMod::new(name, ModKind::Flag, true).build()
}

impl Rig {
    fn new(flags: &[&str], types: &[&'static str], data: &[(&str, ModValue)]) -> Self {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(PLAYER, &mut budget).unwrap();
        let skill = SkillId::new("Skill").unwrap();
        let skill = state.add_skill(PLAYER, skill, &mut budget).unwrap();
        let entries: BTreeMap<Box<str>, ModValue> = data
            .iter()
            .map(|(key, value)| (Box::from(*key), value.clone()))
            .collect();
        let mut cfg = QueryCfg::table();
        cfg.skill.types = types.iter().map(|name| skill_type(name)).collect();
        let calc = SkillCalc::new(
            SkillFlags::from_iter(flags.iter().copied()),
            SkillData::try_from(entries).unwrap(),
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

    fn spell() -> Self {
        let mut rig = Self::new(&["spell", "hit"], &[], &[]);
        rig.averages(AVERAGES).stats(&[
            (OutStat::CritChance, 25.0),
            (OutStat::HitChance, 50.0),
            (OutStat::DpsMultiplier, 2.0),
            (OutStat::Speed, 1.5),
            (OutStat::Repeats, 1.0),
        ]);
        rig
    }

    fn attack(flags: &[&str], types: &[&'static str], data: &[(&str, ModValue)]) -> Self {
        let mut all = vec!["attack", "hit"];
        all.extend_from_slice(flags);
        let mut rig = Self::new(&all, types, data);
        rig.stats(&[(OutStat::Repeats, 1.0)]);
        rig
    }

    fn averages(&mut self, averages: HitAverages) -> &mut Self {
        let call = self.state.offence_call_mut(PLAYER, &mut self.budget);
        call.unwrap().set_hit_averages(averages);
        self
    }

    fn stats(&mut self, stats: &[(OutStat, f64)]) -> &mut Self {
        for &(stat, value) in stats {
            let budget = &mut self.budget;
            self.state.set_stat(PLAYER, stat, value, budget).unwrap();
        }
        self
    }

    fn hand_stats(&mut self, hand: Hand, stats: &[(HandStat, f64)]) -> &mut Self {
        for &(stat, value) in stats {
            let budget = &mut self.budget;
            let held = self.state.stats_mut(PLAYER).unwrap();
            held.set_hand(hand, stat, value, budget).unwrap();
        }
        self
    }

    fn skill_mod(&mut self, modifier: Modifier) -> &mut Self {
        let store = self.state.skill(&self.skill).unwrap().mod_list();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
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

    fn average(&mut self, hand: Option<Hand>) -> Result<(), CalcError> {
        self.run(&AverageDps::new(PvpScaling::Off), hand)
    }

    fn combine(&mut self) -> Result<(), CalcError> {
        self.run(&CombineDps::new(&DATA), None)
    }

    fn stat(&self, stat: OutStat) -> Option<f64> {
        self.state.stats(PLAYER).unwrap().get(stat)
    }

    fn hand(&self, hand: Hand, stat: HandStat) -> Option<f64> {
        self.state.stats(PLAYER).unwrap().hand(hand, stat)
    }

    fn show_burst(&self) -> Option<bool> {
        self.state.stats(PLAYER).unwrap().flag(OutStat::ShowBurst)
    }

    fn calc(&self) -> &SkillCalc {
        self.state.skill_calc(&self.skill).unwrap()
    }

    fn flags(&mut self) -> &mut SkillFlags {
        &mut self.state.skill_calc_mut(&self.skill).unwrap().flags
    }
}

#[test]
fn a_spell_pass_averages_its_hits_by_crit_chance_and_scales_dps_by_speed() {
    let mut rig = Rig::spell();
    rig.average(None).unwrap();
    let hit = 10.0 * (1.0 - 25.0 / 100.0) + 30.0 * 25.0 / 100.0;
    assert_eq!(rig.stat(OutStat::AverageHit), Some(hit));
    assert_eq!(rig.stat(OutStat::AverageDamage), Some(hit * 0.5));
    assert_eq!(rig.stat(OutStat::TotalDPS), Some(hit * 0.5 * 1.5 * 2.0));
    assert_eq!(rig.stat(OutStat::AverageBurstHits), None);
    assert_eq!(rig.stat(OutStat::AverageBurstDamage), None);
    assert_eq!(rig.show_burst(), None);
    rig.combine().unwrap();
    assert_eq!(rig.stat(OutStat::AverageBurstHits), Some(1.0));
    assert_eq!(rig.stat(OutStat::AverageBurstDamage), Some(hit * 0.5));
    assert_eq!(rig.show_burst(), Some(false));
}

#[test]
fn a_fake_hit_averages_zero() {
    let mut rig = Rig::spell();
    rig.flags().set("fakeHit");
    rig.average(None).unwrap();
    assert_eq!(rig.stat(OutStat::AverageHit), Some(0.0));
    assert_eq!(rig.stat(OutStat::TotalDPS), Some(0.0));
}

#[test]
fn dps_uses_the_hit_rate_over_the_speed_and_the_quantity_multiplier() {
    let mut rig = Rig::spell();
    rig.stats(&[(OutStat::HitSpeed, 4.0), (OutStat::QuantityMultiplier, 3.0)]);
    rig.average(None).unwrap();
    assert_eq!(rig.stat(OutStat::TotalDPS), Some(7.5 * 4.0 * 2.0 * 3.0));
}

#[test]
fn burst_counts_each_repeat_with_a_damage_seals_repeat_penalty() {
    let mut rig = Rig::spell();
    rig.stats(&[(OutStat::AverageBurstHits, 3.0)]);
    for name in ["HasSeals", "DamageSeal"] {
        rig.skill_mod(flag(name));
    }
    let penalty = NewMod::new("SealRepeatPenalty", ModKind::More, -50.0);
    rig.skill_mod(penalty.build());
    rig.average(None).unwrap();
    rig.combine().unwrap();
    assert_eq!(rig.stat(OutStat::AverageBurstHits), Some(3.0));
    let burst = rig.stat(OutStat::AverageBurstDamage);
    assert_eq!(burst, Some(7.5 + 7.5 * 2.0 * 0.5));
    assert_eq!(rig.show_burst(), Some(true));
    rig.skill_mod(flag("NoRepeatBonuses"));
    rig.combine().unwrap();
    assert_eq!(rig.stat(OutStat::AverageBurstDamage), Some(7.5 * 3.0));
}

#[test]
fn a_hand_pass_writes_only_its_table() {
    let mut rig = Rig::attack(&["weapon1Attack"], &[], &[]);
    rig.averages(AVERAGES)
        .stats(&[(OutStat::Speed, 2.0)])
        .hand_stats(
            Hand::MainHand,
            &[
                (HandStat::CritChance, 50.0),
                (HandStat::HitChance, 100.0),
                (HandStat::DpsMultiplier, 1.0),
            ],
        );
    rig.average(Some(Hand::MainHand)).unwrap();
    assert_eq!(rig.hand(Hand::MainHand, HandStat::AverageHit), Some(20.0));
    assert_eq!(
        rig.hand(Hand::MainHand, HandStat::AverageDamage),
        Some(20.0)
    );
    assert_eq!(rig.hand(Hand::MainHand, HandStat::TotalDPS), Some(40.0));
    assert_eq!(rig.stat(OutStat::AverageHit), None);
    assert_eq!(rig.stat(OutStat::AverageBurstDamage), None);
}

#[test]
fn average_damage_needs_the_hit_averages_and_the_pass_numbers() {
    let mut rig = Rig::new(&["spell", "hit"], &[], &[]);
    let got = rig.average(None);
    assert!(matches!(got, Err(CalcError::NoHitAverages)), "{got:?}");
    rig.averages(AVERAGES);
    let got = rig.average(None);
    assert!(
        matches!(
            got,
            Err(CalcError::NotANumber {
                stat: "CritChance",
                ..
            })
        ),
        "{got:?}"
    );
}

#[test]
fn a_monster_explosion_is_unsupported_and_every_pvp_flag_is_reset() {
    let mut rig = Rig::spell();
    for name in ["monsterExplode", "isPvP", "attackPvP"] {
        rig.flags().set(name);
    }
    rig.average(None).unwrap();
    let kinds: Vec<_> = rig.state.diagnostics().iter().map(|d| &d.kind).collect();
    let mechanic = "offence.corpse_explosion";
    assert_eq!(kinds, [&DiagnosticKind::Unsupported { mechanic }]);
    for (flag, _) in PVP_FLAGS {
        assert!(!rig.calc().flags.contains(flag), "{flag}");
    }
}

#[test]
fn pvp_scaling_sets_the_pvp_flags_from_the_skills_and_is_unsupported() {
    let mut rig = Rig::attack(&["weapon1Attack"], &[], &[]);
    rig.averages(AVERAGES)
        .stats(&[(OutStat::Speed, 2.0)])
        .hand_stats(
            Hand::MainHand,
            &[
                (HandStat::CritChance, 0.0),
                (HandStat::HitChance, 100.0),
                (HandStat::DpsMultiplier, 1.0),
            ],
        );
    let stage = AverageDps::new(PvpScaling::On);
    rig.run(&stage, Some(Hand::MainHand)).unwrap();
    let set: Vec<&str> = PVP_FLAGS
        .iter()
        .map(|&(flag, _)| flag)
        .filter(|flag| rig.calc().flags.contains(flag))
        .collect();
    assert_eq!(set, ["isPvP", "attackPvP", "weapon1AttackPvP"]);
    let kinds: Vec<_> = rig.state.diagnostics().iter().map(|d| &d.kind).collect();
    assert_eq!(kinds, [&DiagnosticKind::Unsupported { mechanic: PVP }]);
    assert_eq!(rig.hand(Hand::MainHand, HandStat::TotalDPS), Some(20.0));
}

fn dual_wield(data: &[(&str, ModValue)]) -> Rig {
    let flags = ["weapon1Attack", "weapon2Attack", "bothWeaponAttack"];
    let mut rig = Rig::attack(&flags, &[], data);
    rig.hand_stats(
        Hand::MainHand,
        &[
            (HandStat::CritChance, 10.0),
            (HandStat::TotalDPS, 30.0),
            (HandStat::LifeOnHit, 4.0),
        ],
    )
    .hand_stats(
        Hand::OffHand,
        &[(HandStat::CritChance, 20.0), (HandStat::TotalDPS, 10.0)],
    );
    rig
}

#[test]
fn dual_wield_averages_crit_and_halves_damage_with_a_missing_stat_as_zero() {
    let mut rig = dual_wield(&[]);
    rig.combine().unwrap();
    assert_eq!(rig.stat(OutStat::CritChance), Some(15.0));
    assert_eq!(rig.stat(OutStat::TotalDPS), Some(20.0));
    assert_eq!(rig.stat(OutStat::LifeOnHit), Some(2.0));
    assert_eq!(rig.stat(OutStat::PvpTotalDPS), Some(0.0));
    assert_eq!(rig.stat(OutStat::FiringRate), None);
}

#[test]
fn combined_dual_wield_hits_add_damage_and_crit_with_either_hand() {
    let mut rig = dual_wield(&[("combinesHitsWhenDualWielding", ModValue::Bool(true))]);
    rig.combine().unwrap();
    let crit = 10.0 + 20.0 - 10.0 * 20.0 / 100.0;
    assert_eq!(rig.stat(OutStat::CritChance), Some(crit));
    assert_eq!(rig.stat(OutStat::TotalDPS), Some(40.0));
}

#[test]
fn a_one_hand_attack_takes_its_hands_values_and_leaves_missing_ones_unset() {
    let mut rig = Rig::attack(&["weapon2Attack"], &[], &[]);
    let stats = [(HandStat::TotalDPS, 12.0), (HandStat::AverageDamage, 6.0)];
    rig.hand_stats(Hand::OffHand, &stats);
    rig.combine().unwrap();
    assert_eq!(rig.stat(OutStat::TotalDPS), Some(12.0));
    assert_eq!(rig.stat(OutStat::PvpTotalDPS), None);
}

#[test]
fn a_crossbow_attack_combines_its_ammo_stats_and_shows_dps() {
    let data = [("showAverage", ModValue::Bool(true))];
    let flags = ["weapon1Attack", "showAverage"];
    let mut rig = Rig::attack(&flags, &["CrossbowSkill"], &data);
    let stats = [(HandStat::BoltCount, 3.0), (HandStat::AverageDamage, 6.0)];
    rig.hand_stats(Hand::MainHand, &stats);
    rig.combine().unwrap();
    assert_eq!(rig.stat(OutStat::BoltCount), Some(3.0));
    assert!(!rig.calc().data.truthy("showAverage"));
    assert!(!rig.calc().flags.contains("showAverage"));
    assert!(rig.calc().flags.contains("notAverage"));
}

#[test]
fn a_crossbow_grenade_keeps_its_ammo_stats_per_hand() {
    let data = [("showAverage", ModValue::Bool(true))];
    let types = ["CrossbowSkill", "Grenade"];
    let mut rig = Rig::attack(&["weapon1Attack"], &types, &data);
    let stats = [(HandStat::BoltCount, 3.0), (HandStat::AverageDamage, 6.0)];
    rig.hand_stats(Hand::MainHand, &stats);
    rig.combine().unwrap();
    assert_eq!(rig.stat(OutStat::BoltCount), None);
    assert!(rig.calc().data.truthy("showAverage"));
    assert!(!rig.calc().flags.contains("notAverage"));
}

#[test]
fn a_spell_combines_nothing_and_takes_its_own_burst() {
    let mut rig = Rig::spell();
    rig.stats(&[(OutStat::AverageDamage, 4.0), (OutStat::Repeats, 2.0)]);
    rig.combine().unwrap();
    assert_eq!(rig.stat(OutStat::TotalDPS), None);
    assert_eq!(rig.stat(OutStat::AverageBurstDamage), Some(8.0));
}

#[test]
fn a_minion_skill_stores_its_summon_speed() {
    let mut rig = Rig::new(&["spell", "minion"], &[], &[]);
    rig.stats(&[
        (OutStat::Speed, 2.0),
        (OutStat::DpsMultiplier, 1.5),
        (OutStat::Repeats, 1.0),
        (OutStat::AverageDamage, 1.0),
    ]);
    let got = rig.combine();
    let per_cast = "SummonedMinionsPerCast";
    assert!(
        matches!(got, Err(CalcError::NotANumber { stat, .. }) if stat == per_cast),
        "{got:?}"
    );
    rig.stats(&[(OutStat::SummonedMinionsPerCast, 3.0)]);
    rig.combine().unwrap();
    let speed = rig.calc().data.number("summonSpeed");
    assert_eq!(speed, Some(3.0 * 2.0 * 1.5));
}

type BurstCase<'c> = (&'c [(&'c str, ModValue)], &'c [(OutStat, f64)], f64);

fn burst_hits(
    data: &[(&str, ModValue)],
    flags: &[&str],
    stats: &[(OutStat, f64)],
) -> Result<Option<f64>, CalcError> {
    let mut rig = Rig::new(flags, &[], data);
    rig.stats(&[(OutStat::AverageDamage, 1.0)]).stats(stats);
    rig.combine()?;
    Ok(rig.stat(OutStat::AverageBurstHits))
}

#[test]
fn burst_hits_take_the_skill_data_then_repeats_then_the_held_value_then_one() {
    let average = [("averageBurstHits", ModValue::Number(3.0))];
    let repeats = |n| (OutStat::Repeats, n);
    let held = (OutStat::AverageBurstHits, 5.0);
    let cases: [BurstCase<'_>; 5] = [
        (&average, &[repeats(2.0), held], 3.0),
        (&average, &[], 3.0),
        (&[], &[repeats(2.0), held], 2.0),
        (&[], &[repeats(1.0), held], 5.0),
        (&[], &[repeats(1.0)], 1.0),
    ];
    for (data, stats, want) in cases {
        let got = burst_hits(data, &["spell"], stats).unwrap();
        assert_eq!(got, Some(want), "{data:?} {stats:?}");
    }
}

#[test]
fn a_skill_hitting_with_each_weapon_doubles_its_burst_hits() {
    let doubles = [("doubleHitsWhenDualWielding", ModValue::Bool(true))];
    let repeats = [(OutStat::Repeats, 2.0)];
    let both = burst_hits(&doubles, &["bothWeaponAttack"], &repeats).unwrap();
    assert_eq!(both, Some(4.0));
    assert_eq!(burst_hits(&doubles, &[], &repeats).unwrap(), Some(2.0));
    let plain = burst_hits(&[], &["bothWeaponAttack"], &repeats).unwrap();
    assert_eq!(plain, Some(2.0));
}

#[test]
fn burst_without_repeats_or_average_damage_is_pobs_lua_error() {
    let missing = |got: Result<Option<f64>, CalcError>| match got {
        Err(CalcError::NotANumber { stat, .. }) => stat,
        got => panic!("{got:?}"),
    };
    let mut rig = Rig::new(&["spell"], &[], &[]);
    assert_eq!(missing(rig.combine().map(|()| None)), "Repeats");
    rig.stats(&[(OutStat::Repeats, 1.0)]);
    assert_eq!(missing(rig.combine().map(|()| None)), "AverageDamage");
}
