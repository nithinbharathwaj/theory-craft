use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::model::{ModKind, ModValue, Modifier};
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::stages::setup::new_mod::NewMod;
use crate::test_data::DATA;
use crate::{PassKind, SkillCalc, SkillData, SkillFlags, SkillId, SkillRef, State};

const PLAYER: ActorRef = ActorRef::Player;
const LEVEL: u32 = 40;

fn flag(name: &str) -> Modifier {
    NewMod::new(name, ModKind::Flag, true).build()
}

fn resistance() -> f64 {
    let entry = Tables::new(&DATA).entry(RESISTANCE_TABLE, LEVEL).unwrap();
    leech::resistance_multiplier(entry)
}

struct Rig {
    state: State,
    budget: RequestBudget,
    skill: SkillRef,
}

impl Rig {
    fn new(flags: &[&str], data: &[(&str, ModValue)]) -> Self {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(PLAYER, &mut budget).unwrap();
        let id = SkillId::new("Probe").unwrap();
        let skill = state.add_skill(PLAYER, id, &mut budget).unwrap();
        let entries: BTreeMap<Box<str>, ModValue> = data
            .iter()
            .map(|(key, value)| (Box::from(*key), value.clone()))
            .collect();
        let calc = SkillCalc::new(
            SkillFlags::from_iter(flags.iter().copied()),
            SkillData::try_from(entries).unwrap(),
            QueryCfg::table(),
            [None, None],
        );
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        let mut rig = Self {
            state,
            budget,
            skill,
        };
        rig.stats(&[
            (OutStat::HitChance, 50.0),
            (OutStat::Speed, 2.0),
            (OutStat::CritChance, 20.0),
        ]);
        for resource in Resource::ALL {
            let out = stats::combined(resource);
            rig.stats(&[
                (out.on_hit, 3.0),
                (out.on_hit_rate, 3.0),
                (out.instant, 0.0),
                (out.duration, 1.0),
                (out.instances, 1.0),
            ]);
        }
        rig
    }

    /// A spell whose life leech averages 10 a hit (8 to 12) and 20 a crit (16 to 24).
    fn spell(data: &[(&str, ModValue)]) -> Self {
        let mut rig = Self::new(&["spell", "hit"], data);
        let life = stats::combined(Resource::Life);
        rig.stats(&[
            (life.hit_min, 8.0),
            (life.hit_max, 12.0),
            (life.crit_min, 16.0),
            (life.crit_max, 24.0),
            (life.amount_average, 12.0),
        ]);
        rig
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
            let held = self.state.stats_mut(PLAYER).unwrap();
            held.set_hand(hand, stat, value, &mut self.budget).unwrap();
        }
        self
    }

    fn skill_mod(&mut self, modifier: Modifier) -> &mut Self {
        let store = self.state.skill(&self.skill).unwrap().mod_list();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
        self
    }

    fn run_at(&mut self, level: f64) -> Result<(), CalcError> {
        let stage = CombineLeech::new(&DATA, level).unwrap();
        let invocation = InvocationId {
            stage: ID,
            actor: PLAYER,
            skill: Some(self.skill.clone()),
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, &stage, &invocation);
        stage.run(&mut ctx, &invocation)
    }

    fn run(&mut self) -> Result<(), CalcError> {
        self.run_at(f64::from(LEVEL))
    }

    fn get(&self, stat: OutStat) -> Option<f64> {
        self.state.stats(PLAYER).unwrap().get(stat)
    }

    fn leeches(&self, resource: Resource) -> bool {
        let calc = self.state.skill_calc(&self.skill).unwrap();
        calc.flags.contains(skill_flag(resource))
    }
}

/// The life leech of [`Rig::spell`], effective over its one instance a second.
fn spell_life() -> Recovery {
    let hand = HandLeech {
        hit: range(8.0, 12.0),
        crit: range(16.0, 24.0),
        crit_chance: 20.0,
        duration: 1.0,
        instances: 1.0,
    };
    let effective = hand.effective();
    Recovery::new(&RecoveryInputs {
        amount_average: 12.0,
        effective: effective.amount,
        active_instances: effective.active_instances,
        duration: 1.0,
        instant: 0.0,
        amount_mod: 1.0,
        resistance: resistance(),
        recovery_rate: 1.0,
        hit_rate: 50.0 / 100.0 * 2.0,
    })
}

#[test]
fn a_spells_leech_totals_its_own_effective_instance_against_the_enemys_resistance() {
    let mut rig = Rig::spell(&[]);
    rig.run().unwrap();
    let want = spell_life();
    let life = stats::combined(Resource::Life);
    assert_eq!(rig.get(life.amount_instant), Some(want.amount_instant));
    assert_eq!(rig.get(life.rate_over_time), Some(want.rate_over_time));
    assert_eq!(rig.get(life.amount_total), Some(want.amount_total));
    assert_eq!(rig.get(life.rate_total), Some(want.rate_total));
    assert_eq!(rig.get(life.amount_per_hit), Some(want.amount_per_hit));
    assert_eq!(rig.get(life.gain_rate), Some(want.rate_total + 3.0));
    assert_eq!(rig.get(life.gain_per_hit), None);
    assert!(rig.leeches(Resource::Life));
    assert!(!rig.leeches(Resource::Mana));
    assert_eq!(
        rig.get(stats::combined(Resource::Mana).rate_total),
        Some(0.0)
    );
}

#[test]
fn a_skill_showing_its_average_gains_per_hit() {
    let mut rig = Rig::spell(&[("showAverage", ModValue::Bool(true))]);
    rig.run().unwrap();
    let life = stats::combined(Resource::Life);
    let per_hit = spell_life().amount_per_hit + 3.0;
    assert_eq!(rig.get(life.gain_per_hit), Some(per_hit));
    assert_eq!(rig.get(life.gain_rate), None);
}

#[test]
fn leech_amount_and_recovery_rate_scale_the_rate() {
    let mut rig = Rig::spell(&[]);
    rig.skill_mod(NewMod::new("LifeLeechAmount", ModKind::Inc, 50.0).build());
    let recovery = NewMod::new("LifeRecoveryRate", ModKind::More, 100.0).build();
    let store = rig.state.mod_db(PLAYER).unwrap();
    let world = rig.state.world_mut();
    world.add_mod(store, recovery, &mut rig.budget).unwrap();
    rig.run().unwrap();
    let life = stats::combined(Resource::Life);
    let plain = spell_life().rate_over_time;
    let scaled = rig.get(life.rate_over_time).unwrap();
    assert!(
        (scaled - plain * 1.5 * 2.0).abs() <= plain * 1e-12,
        "{scaled} {plain}"
    );
}

#[test]
fn unaffected_by_non_instant_life_leech_keeps_only_the_instant_part() {
    let mut rig = Rig::spell(&[]);
    rig.skill_mod(flag("UnaffectedByNonInstantLifeLeech"));
    rig.run().unwrap();
    let life = stats::combined(Resource::Life);
    assert_eq!(rig.get(life.rate_over_time), Some(0.0));
    assert_eq!(rig.get(life.instances), Some(0.0));
    assert_eq!(rig.get(life.rate_total), rig.get(life.rate_instant));
}

#[test]
fn immortal_ambition_moves_life_leech_totals_to_energy_shield() {
    let mut rig = Rig::spell(&[]);
    rig.skill_mod(flag("ImmortalAmbition"));
    rig.run().unwrap();
    let life = stats::combined(Resource::Life);
    let shield = stats::combined(Resource::EnergyShield);
    let want = spell_life();
    assert_eq!(rig.get(life.rate_total), Some(0.0));
    assert_eq!(rig.get(shield.rate_total), Some(want.rate_total));
    assert_eq!(rig.get(shield.amount_per_hit), Some(want.amount_per_hit));
    assert!(!rig.leeches(Resource::Life));
    assert!(rig.leeches(Resource::EnergyShield));
}

/// A dual wield attack of `data` whose main hand leeches over `main_duration` seconds with 0.25
/// instances and whose off hand over 0.8 seconds with 0.5, run, and each hand's leech.
fn dual_wield(data: &[(&str, ModValue)], main_duration: f64) -> (Rig, HandSide, HandSide) {
    let flags = ["attack", "hit", "bothWeaponAttack"];
    let mut rig = Rig::new(&flags, data);
    let pass = stats::pass(Resource::Life);
    let side = |duration, instances| HandSide {
        leech: HandLeech {
            hit: range(4.0, 8.0),
            crit: range(0.0, 0.0),
            crit_chance: 0.0,
            duration,
            instances,
        },
        average_hit: 50.0,
        amount_average: 6.0,
    };
    let (main, off) = (side(main_duration, 0.25), side(0.8, 0.5));
    for (hand, held) in [(Hand::MainHand, &main), (Hand::OffHand, &off)] {
        rig.hand_stats(
            hand,
            &[
                (pass.instant, 0.0),
                (pass.duration, held.leech.duration),
                (pass.instances, held.leech.instances),
                (pass.amount_average, held.amount_average),
                (pass.hit.min, held.leech.hit.min),
                (pass.hit.max, held.leech.hit.max),
                (HandStat::CritChance, 0.0),
                (HandStat::AverageHit, held.average_hit),
            ],
        );
    }
    rig.run().unwrap();
    (rig, main, off)
}

/// Asserts the rig's life instances and over-time rate are `wield`'s combination of the hands.
fn assert_combined_as(rig: &Rig, wield: Wield, main: &HandSide, off: &HandSide) {
    let combined = wield.combine(main, off);
    let life = stats::combined(Resource::Life);
    assert_eq!(rig.get(life.instances), Some(combined.active_instances));
    let want = Recovery::new(&RecoveryInputs {
        amount_average: rig.get(life.amount_average).unwrap(),
        effective: combined.amount,
        active_instances: combined.active_instances,
        duration: rig.get(life.duration).unwrap(),
        instant: rig.get(life.instant).unwrap(),
        amount_mod: 1.0,
        resistance: resistance(),
        recovery_rate: 1.0,
        hit_rate: 50.0 / 100.0 * 2.0,
    });
    assert_eq!(rig.get(life.rate_over_time), Some(want.rate_over_time));
}

#[test]
fn a_dual_wield_attack_alternates_its_hands_and_takes_the_longer_duration() {
    let (rig, main, off) = dual_wield(&[], 0.0);
    let life = stats::combined(Resource::Life);
    assert_eq!(rig.get(life.duration), Some(0.8));
    assert_combined_as(&rig, Wield::Alternating, &main, &off);
    assert!(rig.leeches(Resource::Life));
}

#[test]
fn a_dual_wield_attack_whose_hits_combine_adds_both_hands_under_the_cap() {
    let (rig, main, off) = dual_wield(
        &[("combinesHitsWhenDualWielding", ModValue::Bool(true))],
        0.6,
    );
    let cap = Tables::new(&DATA).constant("misc", "LeechDmgCap").unwrap();
    assert_combined_as(&rig, Wield::Combined { cap }, &main, &off);
}

#[test]
fn a_dual_wield_attack_hitting_with_both_hands_takes_the_strongest_instance() {
    let (rig, main, off) = dual_wield(&[("doubleHitsWhenDualWielding", ModValue::Bool(true))], 0.6);
    assert_combined_as(&rig, Wield::Double, &main, &off);
}

#[test]
fn life_recovering_only_from_leech_ignores_life_recovery_rate() {
    let mut rig = Rig::spell(&[]);
    let player = rig.state.mod_db(PLAYER).unwrap();
    let recovery = NewMod::new("LifeRecoveryRate", ModKind::More, 100.0).build();
    for modifier in [recovery, flag("CannotRecoverLifeOutsideLeech")] {
        let world = rig.state.world_mut();
        world.add_mod(player, modifier, &mut rig.budget).unwrap();
    }
    rig.run().unwrap();
    let life = stats::combined(Resource::Life);
    let want = spell_life().rate_over_time;
    assert_eq!(rig.get(life.rate_over_time), Some(want));
}

#[test]
fn an_enemy_level_outside_the_resistance_table_is_an_error() {
    let mut rig = Rig::spell(&[]);
    let err = rig.run_at(1000.0).unwrap_err();
    assert!(matches!(
        err,
        CalcError::MissingData {
            table: RESISTANCE_TABLE,
            ..
        }
    ));
}
