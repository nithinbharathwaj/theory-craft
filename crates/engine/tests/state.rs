//! The state stores: actors, their links and skills.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_core::model::ActorLink;
use tc_engine::{ActorRef, CalcError, SkillId, State};
use tc_moddb::Precision;

fn with_actors(actors: &[ActorRef], budget: &mut RequestBudget) -> State {
    let mut state = State::new(Precision::new(2).unwrap());
    for actor in actors {
        state.add_actor(*actor, budget).unwrap();
    }
    state
}

#[test]
fn resolve_follows_links_and_aliases_reach_one_actor() {
    let mut budget = RequestBudget::default();
    let actors = [ActorRef::Player, ActorRef::Enemy, ActorRef::Minion];
    let mut state = with_actors(&actors, &mut budget);
    let links = [
        (ActorRef::Player, ActorLink::Enemy, ActorRef::Enemy),
        (ActorRef::Enemy, ActorLink::Enemy, ActorRef::Player),
        (ActorRef::Minion, ActorLink::Parent, ActorRef::Player),
        (ActorRef::Minion, ActorLink::Enemy, ActorRef::Enemy),
        (ActorRef::Player, ActorLink::Player, ActorRef::Player),
    ];
    for (from, link, to) in links {
        state.link(from, link, to, &mut budget).unwrap();
    }
    let player = Some(ActorRef::Player);
    assert_eq!(state.resolve(ActorRef::Minion, ActorLink::Parent), player);
    assert_eq!(state.resolve(ActorRef::Minion, ActorLink::Player), player);
    let enemy = state.resolve(ActorRef::Minion, ActorLink::Enemy);
    assert_eq!(enemy, Some(ActorRef::Enemy));
    assert_eq!(state.resolve(ActorRef::Enemy, ActorLink::Enemy), player);
    assert_eq!(state.resolve(ActorRef::Player, ActorLink::Minion), None);
    let enemy_db = state.mod_db(ActorRef::Enemy).unwrap();
    assert_ne!(enemy_db, state.mod_db(ActorRef::Player).unwrap());
}

#[test]
fn link_to_or_from_a_missing_actor_is_rejected() {
    let mut budget = RequestBudget::default();
    let mut state = with_actors(&[ActorRef::Player], &mut budget);
    for (from, to) in [
        (ActorRef::Player, ActorRef::Minion),
        (ActorRef::Enemy, ActorRef::Player),
    ] {
        let missing = if from == ActorRef::Player { to } else { from };
        let err = state
            .link(from, ActorLink::Enemy, to, &mut budget)
            .unwrap_err();
        assert!(matches!(err, CalcError::UnknownActor { actor } if actor == missing));
    }
    assert_eq!(state.resolve(ActorRef::Player, ActorLink::Enemy), None);
}

#[test]
fn add_actor_twice_is_rejected() {
    let mut budget = RequestBudget::default();
    let mut state = with_actors(&[ActorRef::Enemy], &mut budget);
    let err = state.add_actor(ActorRef::Enemy, &mut budget).unwrap_err();
    assert!(matches!(
        err,
        CalcError::DuplicateActor {
            actor: ActorRef::Enemy
        }
    ));
}

#[test]
fn add_skill_records_the_skill_and_rejects_refs_of_another_state() {
    let mut budget = RequestBudget::default();
    let mut state = with_actors(&[ActorRef::Player], &mut budget);
    let id = SkillId::new("MeleeUnarmedPlayer").unwrap();
    let skill = state
        .add_skill(ActorRef::Player, id.clone(), &mut budget)
        .unwrap();
    let added = state.skill(&skill).unwrap();
    assert_eq!((added.id(), added.actor()), (&id, ActorRef::Player));
    assert_ne!(Some(added.mod_list()), state.mod_db(ActorRef::Player).ok());

    let other = with_actors(&[ActorRef::Player], &mut budget);
    assert!(matches!(other.skill(&skill), Err(CalcError::UnknownSkill)));
    let missing = state.add_skill(ActorRef::Minion, id, &mut budget);
    assert!(matches!(
        missing,
        Err(CalcError::UnknownActor {
            actor: ActorRef::Minion
        })
    ));
}

#[test]
fn add_actor_over_the_memory_budget_fails_and_adds_nothing() {
    let limits = BudgetLimits::default().with(Counter::Memory, 0);
    let mut budget = RequestBudget::new(limits);
    let mut state = State::new(Precision::new(2).unwrap());
    let err = state.add_actor(ActorRef::Player, &mut budget).unwrap_err();
    assert!(
        matches!(err, CalcError::BudgetExceeded(exceeded) if exceeded.counter == Counter::Memory)
    );
    assert!(matches!(
        state.mod_db(ActorRef::Player),
        Err(CalcError::UnknownActor { .. })
    ));
    let mut budget = RequestBudget::default();
    state.add_actor(ActorRef::Player, &mut budget).unwrap();
}

#[test]
fn skill_id_rejects_what_cannot_be_an_instance_key_field() {
    for id in ["", "-", "Melee|Unarmed", "Melee\nUnarmed", "\u{7f}"] {
        assert!(
            matches!(SkillId::new(id), Err(CalcError::InvalidSkillId)),
            "{id:?}"
        );
    }
    for id in ["MeleeUnarmedPlayer", "--", "Skill-Two"] {
        assert_eq!(SkillId::new(id).unwrap().as_str(), id);
    }
}
