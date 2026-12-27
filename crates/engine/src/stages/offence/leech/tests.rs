use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::calc::dps::HitAverages;
use tc_core::model::{ModKind, Modifier};
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::stages::setup::new_mod::NewMod;
use crate::test_data::DATA;
use crate::{Hand, PassKind, SkillCalc, SkillData, SkillFlags, SkillId, SkillRef, State};

const PLAYER: ActorRef = ActorRef::Player;

fn base(name: &str, value: f64) -> Modifier {
    NewMod::new(name, ModKind::Base, value).build()
}

fn flag(name: &str) -> Modifier {
    NewMod::new(name, ModKind::Flag, true).build()
}

struct Rig {
    state: State,
    budget: RequestBudget,
    skill: SkillRef,
    hand: Option<Hand>,
}

impl Rig {
    /// A player skill with `flags` and nothing written yet.
    fn bare(flags: &[&str], hand: Option<Hand>) -> Self {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        for actor in [PLAYER, ActorRef::Enemy] {
            state.add_actor(actor, &mut budget).unwrap();
        }
        let id = SkillId::new("Probe").unwrap();
        let skill = state.add_skill(PLAYER, id, &mut budget).unwrap();
        let hands = hand.map(|_| QueryCfg::table());
        let calc = SkillCalc::new(
            SkillFlags::from_iter(flags.iter().copied()),
            SkillData::default(),
            QueryCfg::table(),
            [hands.clone(), hands],
        );
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        let mut rig = Self {
            state,
            budget,
            skill,
            hand,
        };
        if hand.is_some() {
            rig.with_ctx(|ctx| {
                for hand in Hand::ALL {
                    ctx.add_hand(PLAYER, hand).unwrap();
                }
            });
        }
        rig
    }

    /// A skill whose physical hit averages 100 (80 to 120) and crit 200 (160 to 240), all of the
    /// hit, at 2 uses per second, half of which hit, and 20% crit chance.
    fn new(flags: &[&str], hand: Option<Hand>) -> Self {
        let mut rig = Self::bare(flags, hand);
        rig.averages()
            .speed(2.0)
            .pass(HandStat::HitChance, 50.0)
            .pass(HandStat::DpsMultiplier, 1.0)
            .pass(HandStat::CritChance, 20.0);
        let stats = type_stats(DamageType::Physical);
        for (range, average) in [(stats.hit, 100.0), (stats.crit, 200.0)] {
            rig.pass(range.average, average)
                .pass(range.min, average * 0.8)
                .pass(range.max, average * 1.2);
        }
        rig
    }

    fn spell() -> Self {
        Self::new(&["spell", "hit"], None)
    }

    fn averages(&mut self) -> &mut Self {
        let call = self.state.offence_call_mut(PLAYER, &mut self.budget);
        call.unwrap().set_hit_averages(HitAverages {
            hit: 100.0,
            crit: 200.0,
        });
        self
    }

    fn speed(&mut self, speed: f64) -> &mut Self {
        let budget = &mut self.budget;
        self.state
            .set_stat(PLAYER, OutStat::Speed, speed, budget)
            .unwrap();
        self
    }

    fn with_ctx<T>(&mut self, run: impl FnOnce(&mut StageCtx<'_>) -> T) -> T {
        let stage = Leech::new(&DATA).unwrap();
        let invocation = self.invocation();
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, &stage, &invocation);
        run(&mut ctx)
    }

    fn invocation(&self) -> InvocationId {
        InvocationId {
            stage: ID,
            actor: PLAYER,
            skill: Some(self.skill.clone()),
            hand: self.hand,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        }
    }

    fn pass(&mut self, stat: HandStat, value: f64) -> &mut Self {
        let at = OffenceAt {
            actor: PLAYER,
            skill: self.skill.clone(),
            hand: self.hand,
        };
        self.with_ctx(|ctx| ctx.set_pass_stat(&at, stat, value).unwrap());
        self
    }

    fn skill_mod(&mut self, modifier: Modifier) -> &mut Self {
        let store = self.state.skill(&self.skill).unwrap().mod_list();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
        self
    }

    fn enemy_mod(&mut self, modifier: Modifier) -> &mut Self {
        let store = self.state.mod_db(ActorRef::Enemy).unwrap();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
        self
    }

    fn run(&mut self) -> Result<(), CalcError> {
        let stage = Leech::new(&DATA).unwrap();
        let invocation = self.invocation();
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, &stage, &invocation);
        stage.run(&mut ctx, &invocation)
    }

    fn get(&self, stat: HandStat) -> Option<f64> {
        let stats = self.state.stats(PLAYER).unwrap();
        match self.hand {
            Some(hand) => stats.hand(hand, stat),
            None => stats.get(OutStat::from_pob(stat.pob_name()).unwrap()),
        }
    }

    fn mechanics(&self) -> Vec<&'static str> {
        let diagnostics = self.state.diagnostics().iter();
        diagnostics
            .filter_map(|diagnostic| match diagnostic.kind {
                DiagnosticKind::Unsupported { mechanic } => Some(mechanic),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn physical_life_leech_takes_its_percent_of_each_inner_pass() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("PhysicalDamageLifeLeech", 10.0));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::LifeLeechFromPhysical), Some(10.0));
    assert_eq!(rig.get(HandStat::LifeLeechFromFire), Some(0.0));
    assert_eq!(rig.get(HandStat::LifeLeechAmountHitAvg), Some(10.0));
    assert_eq!(rig.get(HandStat::LifeLeechAmountHitMin), Some(8.0));
    assert_eq!(rig.get(HandStat::LifeLeechAmountHitMax), Some(12.0));
    assert_eq!(rig.get(HandStat::LifeLeechAmountCritAvg), Some(20.0));
    assert_eq!(rig.get(HandStat::LifeLeechAmountCritMax), Some(24.0));
    let average = rig.get(HandStat::LifeLeechAmountAvg);
    assert_eq!(average, Some(10.0 * 0.8 + 20.0 * 0.2));
    assert_eq!(rig.get(HandStat::ManaLeechAmountHitAvg), Some(0.0));
}

#[test]
fn leech_writes_duration_instances_and_the_effective_instance() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("PhysicalDamageLifeLeech", 10.0));
    rig.run().unwrap();
    let hit_rate = 50.0 / 100.0 * 2.0;
    assert_eq!(rig.get(HandStat::LifeLeechInstantProportion), Some(0.0));
    assert_eq!(rig.get(HandStat::LifeLeechDuration), Some(1.0));
    assert_eq!(rig.get(HandStat::LifeLeechInstances), Some(hit_rate));
    let range = |average: f64| LeechRange {
        average,
        min: average * 0.8,
        max: average * 1.2,
    };
    let hand = HandLeech {
        hit: range(10.0),
        crit: range(20.0),
        crit_chance: 20.0,
        duration: 1.0,
        instances: hit_rate,
    };
    let effective = hand.effective();
    let base = rig.get(HandStat::LifeLeechBaseEffective);
    assert_eq!(base, Some(effective.amount));
    let active = rig.get(HandStat::LifeLeechActiveInstances);
    assert_eq!(active, Some(effective.active_instances));
    let (min, max) = hand.base_range();
    assert_eq!(rig.get(HandStat::LifeLeechBaseMin), Some(min));
    assert_eq!(rig.get(HandStat::LifeLeechBaseMax), Some(max));
}

#[test]
fn a_damage_type_that_cannot_hit_leeches_nothing() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("PhysicalDamageLifeLeech", 10.0))
        .skill_mod(flag("DealNoPhysical"));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::LifeLeechFromPhysical), None);
    assert_eq!(rig.get(HandStat::LifeLeechAmountHitAvg), Some(0.0));
}

#[test]
fn cannot_leech_life_stops_life_but_not_mana() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("DamageLifeLeech", 10.0))
        .skill_mod(base("DamageManaLeech", 5.0))
        .skill_mod(flag("CannotLeechLife"));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::LifeLeechFromPhysical), Some(0.0));
    assert_eq!(rig.get(HandStat::LifeLeechAmountHitAvg), Some(0.0));
    assert_eq!(rig.get(HandStat::ManaLeechAmountHitAvg), Some(5.0));
}

#[test]
fn an_enemy_that_cannot_be_leeched_stops_that_resource() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("DamageManaLeech", 5.0))
        .enemy_mod(flag("CannotLeechManaFromSelf"));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::ManaLeechFromPhysical), Some(0.0));
}

#[test]
fn no_life_leech_from_a_type_gives_that_type_none() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("PhysicalDamageLifeLeech", 10.0))
        .skill_mod(base("DamageManaLeech", 5.0))
        .skill_mod(flag("Condition:NoLifeLeechFromPhysicalDamage"));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::LifeLeechFromPhysical), Some(0.0));
    assert_eq!(rig.get(HandStat::LifeLeechAmountHitAvg), Some(0.0));
    assert_eq!(rig.get(HandStat::ManaLeechFromPhysical), Some(5.0));
}

#[test]
fn no_leech_from_elemental_damage_spares_physical() {
    let mut rig = Rig::spell();
    let fire = type_stats(DamageType::Fire);
    for range in [fire.hit, fire.crit] {
        rig.pass(range.average, 50.0)
            .pass(range.min, 40.0)
            .pass(range.max, 60.0);
    }
    rig.skill_mod(base("DamageLifeLeech", 10.0))
        .skill_mod(flag("NoLifeLeechFromElementalDamage"));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::LifeLeechFromFire), Some(0.0));
    assert_eq!(rig.get(HandStat::LifeLeechFromPhysical), Some(10.0));
}

#[test]
fn the_enemys_leech_on_itself_adds_a_hundredth() {
    let mut rig = Rig::spell();
    rig.enemy_mod(base("SelfDamageLifeLeech", 300.0));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::LifeLeechFromPhysical), Some(3.0));
}

#[test]
fn ghost_reaver_moves_life_leech_to_energy_shield() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("DamageLifeLeech", 10.0))
        .skill_mod(base("DamageEnergyShieldLeech", 2.0))
        .skill_mod(flag("GhostReaver"));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::LifeLeechFromPhysical), Some(0.0));
    assert_eq!(rig.get(HandStat::EnergyShieldLeechFromPhysical), Some(12.0));
}

#[test]
fn a_totem_leeches_life_to_its_owner_and_gains_nothing_on_hit_or_kill() {
    let mut rig = Rig::new(&["spell", "hit", "totem"], None);
    rig.skill_mod(base("DamageLifeLeech", 10.0))
        .skill_mod(base("DamageLifeLeechToPlayer", 4.0))
        .skill_mod(base("DamageManaLeech", 5.0))
        .skill_mod(base("LifeOnHit", 7.0))
        .skill_mod(base("LifeOnKill", 7.0));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::LifeLeechFromPhysical), Some(4.0));
    assert_eq!(rig.get(HandStat::ManaLeechFromPhysical), Some(0.0));
    assert_eq!(rig.get(HandStat::LifeOnHit), Some(0.0));
    assert_eq!(rig.get(HandStat::LifeOnKill), Some(0.0));
}

#[test]
fn leech_based_on_another_type_is_reported_unsupported() {
    let mut rig = Rig::spell();
    rig.skill_mod(flag("LifeLeechBasedOnChaosDamage"));
    rig.run().unwrap();
    assert_eq!(rig.mechanics(), [CONVERSION]);
}

#[test]
fn leech_with_no_conversion_reports_nothing() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("DamageLifeLeech", 10.0));
    rig.run().unwrap();
    assert_eq!(rig.mechanics(), Vec::<&str>::new());
}

#[test]
fn fully_instant_leech_has_no_duration_and_its_average_as_base() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("DamageLifeLeech", 10.0))
        .skill_mod(base("InstantLifeLeech", 150.0));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::LifeLeechInstantProportion), Some(1.0));
    assert_eq!(rig.get(HandStat::LifeLeechDuration), Some(0.0));
    assert_eq!(rig.get(HandStat::LifeLeechInstances), Some(0.0));
    let average = rig.get(HandStat::LifeLeechAmountAvg);
    assert_eq!(rig.get(HandStat::LifeLeechBaseEffective), average);
}

#[test]
fn mana_leech_recovering_energy_shield_adds_the_instant_shares_up_to_one() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("InstantManaLeech", 70.0))
        .skill_mod(base("InstantEnergyShieldLeech", 40.0))
        .skill_mod(flag("ManaLeechRecoversEnergyShield"));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::ManaLeechInstantProportion), Some(0.7));
    let shield = rig.get(HandStat::EnergyShieldLeechInstantProportion);
    assert_eq!(shield, Some(1.0));
    assert_eq!(rig.get(HandStat::EnergyShieldLeechDuration), Some(0.0));
}

#[test]
fn a_dual_wield_hand_has_half_the_instances() {
    let flags = ["attack", "hit", "bothWeaponAttack"];
    let mut rig = Rig::new(&flags, Some(Hand::MainHand));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::LifeLeechInstances), Some(0.5));
}

#[test]
fn gains_on_hit_add_the_enemys_and_scale_by_hit_rate() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("ManaOnHit", 5.0))
        .enemy_mod(base("SelfManaOnHit", 2.0));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::ManaOnHit), Some(7.0));
    assert_eq!(rig.get(HandStat::ManaOnHitRate), Some(7.0 * 0.5 * 2.0));
}

#[test]
fn life_recovering_only_from_leech_gains_no_life_on_hit_or_kill() {
    let mut rig = Rig::spell();
    rig.skill_mod(base("LifeOnHit", 5.0))
        .skill_mod(base("LifeOnKill", 5.0))
        .skill_mod(base("ManaOnKill", 5.5))
        .skill_mod(flag("CannotRecoverLifeOutsideLeech"));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::LifeOnHit), Some(0.0));
    assert_eq!(rig.get(HandStat::LifeOnKill), Some(0.0));
    assert_eq!(rig.get(HandStat::ManaOnKill), Some(5.0));
}

#[test]
fn a_mine_gains_nothing_on_hit() {
    let mut rig = Rig::new(&["spell", "hit", "mine"], None);
    rig.skill_mod(base("ManaOnHit", 5.0));
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::ManaOnHit), Some(0.0));
}

#[test]
fn enemy_regeneration_is_the_enemys_increased_regeneration() {
    let mut rig = Rig::spell();
    let increased = NewMod::new("LifeRegen", ModKind::Inc, -40.0).build();
    rig.enemy_mod(increased);
    rig.run().unwrap();
    assert_eq!(rig.get(HandStat::EnemyLifeRegen), Some(-40.0));
    assert_eq!(rig.get(HandStat::EnemyManaRegen), Some(0.0));
}

#[test]
fn a_pass_without_hit_averages_is_an_error() {
    let mut rig = Rig::bare(&["spell", "hit"], None);
    assert!(matches!(rig.run(), Err(CalcError::NoHitAverages)));
}

#[test]
fn a_pass_without_hit_chance_is_an_error() {
    let mut rig = Rig::bare(&["spell", "hit"], None);
    rig.averages().speed(1.0);
    let err = rig.run().unwrap_err();
    let stat = "HitChance";
    assert!(matches!(err, CalcError::NotANumber { stage: ID, stat: s } if s == stat));
}
