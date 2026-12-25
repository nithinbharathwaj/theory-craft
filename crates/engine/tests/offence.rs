//! The offence family's schedule entries: the stage order, the per-pass scopes and the
//! `AfterOffence` checkpoint (docs/design/notes/0010-offence-framework.md §3).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use tc_core::budget::RequestBudget;
use tc_engine::offence::{AttackHands, OffenceStages, PassList};
use tc_engine::{
    ActorRef, CalcError, InvocationId, OutFamily, PassEnv, PassKind, Schedule, Scope, SkillId,
    Stage, StageCtx, StageId, State, Step,
};
use tc_moddb::Precision;

/// A stage that does nothing, under the id of a slot.
struct Stub(&'static str);

impl Stage for Stub {
    fn id(&self) -> StageId {
        StageId::new(self.0)
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, _: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        Ok(())
    }
}

const STUBS: [Stub; 12] = [
    Stub("offence.skill_data"),
    Stub("offence.costs"),
    Stub("offence.conversion"),
    Stub("offence.pass_list"),
    Stub("offence.hit_chance_speed"),
    Stub("offence.combine_speed"),
    Stub("offence.hand_buffs"),
    Stub("offence.crit"),
    Stub("offence.damage_effects"),
    Stub("offence.hit_damage"),
    Stub("offence.average_dps"),
    Stub("offence.combine_dps"),
];

fn stages(stubs: &[Stub; 12]) -> OffenceStages<'_> {
    OffenceStages {
        skill_data: &stubs[0],
        costs: &stubs[1],
        conversion: &stubs[2],
        pass_list: &stubs[3],
        hit_chance_speed: &stubs[4],
        combine_speed: &stubs[5],
        hand_buffs: &stubs[6],
        crit: &stubs[7],
        damage_effects: &stubs[8],
        hit_damage: &stubs[9],
        average_dps: &stubs[10],
        combine_dps: &stubs[11],
    }
}

/// The instance keys of the steps offence pushes for the player's `skill` in a main pass, after
/// running them on a state with the player and the skill.
fn keys(skill: &str, passes: PassList) -> Vec<String> {
    let mut budget = RequestBudget::default();
    let mut state = State::new(Precision::new(2).unwrap());
    state.add_actor(ActorRef::Player, &mut budget).unwrap();
    let id = SkillId::new(skill).unwrap();
    let main = state.add_skill(ActorRef::Player, id, &mut budget).unwrap();
    let scope = Scope::in_perform(ActorRef::Player, main);

    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, &mut budget)
        .unwrap();
    stages(&STUBS)
        .push(&mut schedule, &scope, passes, &mut budget)
        .unwrap();
    schedule.end_pass(&mut budget).unwrap();
    let keys = schedule
        .steps()
        .iter()
        .filter_map(|step| match step {
            Step::Run { id, .. } => Some(id.to_string()),
            Step::Checkpoint { instance } => Some(instance.to_string()),
            _ => None,
        })
        .collect();
    schedule
        .run(&mut tc_engine::Envs::new(state), &mut budget)
        .unwrap();
    keys
}

#[test]
fn dual_wield_runs_each_loop_hand_by_hand_between_skill_level_stages() {
    let keys = keys("BoneshatterPlayer", PassList::Attack(AttackHands::Both));
    let want = [
        "offence.skill_data|player|BoneshatterPlayer|-|main|1",
        "offence.costs|player|BoneshatterPlayer|-|main|1",
        "offence.conversion|player|BoneshatterPlayer|-|main|1",
        "offence.pass_list|player|BoneshatterPlayer|-|main|1",
        "offence.hit_chance_speed|player|BoneshatterPlayer|MainHand|main|1",
        "offence.hit_chance_speed|player|BoneshatterPlayer|OffHand|main|1",
        "offence.combine_speed|player|BoneshatterPlayer|-|main|1",
        "offence.hand_buffs|player|BoneshatterPlayer|MainHand|main|1",
        "offence.crit|player|BoneshatterPlayer|MainHand|main|1",
        "offence.damage_effects|player|BoneshatterPlayer|MainHand|main|1",
        "offence.hit_damage|player|BoneshatterPlayer|MainHand|main|1",
        "offence.average_dps|player|BoneshatterPlayer|MainHand|main|1",
        "offence.hand_buffs|player|BoneshatterPlayer|OffHand|main|1",
        "offence.crit|player|BoneshatterPlayer|OffHand|main|1",
        "offence.damage_effects|player|BoneshatterPlayer|OffHand|main|1",
        "offence.hit_damage|player|BoneshatterPlayer|OffHand|main|1",
        "offence.average_dps|player|BoneshatterPlayer|OffHand|main|1",
        "offence.combine_dps|player|BoneshatterPlayer|-|main|1",
        "AfterOffence|player|BoneshatterPlayer|-|main|1",
    ];
    assert_eq!(keys, want);
}

#[test]
fn a_spell_runs_each_loop_once_with_no_hand() {
    let keys = keys("FireballPlayer", PassList::NonAttack);
    let want = [
        "offence.skill_data|player|FireballPlayer|-|main|1",
        "offence.costs|player|FireballPlayer|-|main|1",
        "offence.conversion|player|FireballPlayer|-|main|1",
        "offence.pass_list|player|FireballPlayer|-|main|1",
        "offence.hit_chance_speed|player|FireballPlayer|-|main|1",
        "offence.combine_speed|player|FireballPlayer|-|main|1",
        "offence.hand_buffs|player|FireballPlayer|-|main|1",
        "offence.crit|player|FireballPlayer|-|main|1",
        "offence.damage_effects|player|FireballPlayer|-|main|1",
        "offence.hit_damage|player|FireballPlayer|-|main|1",
        "offence.average_dps|player|FireballPlayer|-|main|1",
        "offence.combine_dps|player|FireballPlayer|-|main|1",
        "AfterOffence|player|FireballPlayer|-|main|1",
    ];
    assert_eq!(keys, want);
}

#[test]
fn an_attack_no_hand_can_use_skips_the_loops() {
    let keys = keys("MeleeBowPlayer", PassList::Attack(AttackHands::Neither));
    let stages: Vec<_> = keys
        .iter()
        .map(|key| key.split('|').next().unwrap())
        .collect();
    assert_eq!(
        stages,
        [
            "offence.skill_data",
            "offence.costs",
            "offence.conversion",
            "offence.pass_list",
            "offence.combine_speed",
            "offence.combine_dps",
            "AfterOffence",
        ]
    );
}
