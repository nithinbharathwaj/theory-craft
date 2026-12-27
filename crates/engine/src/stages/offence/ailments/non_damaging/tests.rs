use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::model::{ActorLink, ModKind, ModValue, Modifier, SkillTypeId};
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::test_data::DATA;
use crate::{
    ActorRef, CalcError, Hand, HandStat, InvocationId, OutStat, PassKind, SkillCalc, SkillData,
    SkillFlags, SkillId, SkillRef, Stage, StageCtx, State,
};

const PLAYER: ActorRef = ActorRef::Player;
const ENEMY: ActorRef = ActorRef::Enemy;

fn flag(name: &str) -> Modifier {
    NewMod::new(name, ModKind::Flag, true).build()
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

    fn stat(&self, stat: OutStat) -> Option<f64> {
        self.state.stats(PLAYER).unwrap().get(stat)
    }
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
