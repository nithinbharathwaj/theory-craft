//! `perform.start`: what each perform call starts anew, before its first merge.

// Behaviour reference: src/Modules/CalcPerform.lua calcs.perform (lines 1429-1444) @ 60e8e7c4b

use crate::{ActorRef, CalcError, InvocationId, OutFamily, Stage, StageCtx, StageId};

/// Empties the merged keystones, gives each of the player's skills a fresh mod list under its
/// base list, and drops the player's and the enemy's results and offence calls.
#[derive(Debug)]
pub(super) struct PerformStart;

impl Stage for PerformStart {
    fn id(&self) -> StageId {
        StageId::new("perform.start")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        ctx.clear_keystones();
        ctx.charge_iter(ctx.state().skills().len())?;
        ctx.renew_skill_lists(ActorRef::Player)?;
        for actor in [ActorRef::Player, ActorRef::Enemy] {
            if ctx.state().mod_db(actor).is_ok() {
                ctx.reset_results(actor)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::canon;
    use tc_core::model::Modifier;
    use tc_core::stats::OutStat;
    use tc_moddb::Precision;

    use super::*;
    use crate::{Envs, PassEnv, PassKind, Schedule, Scope, SkillId, State};

    fn life() -> Modifier {
        let json = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}"#;
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    /// What a round leaves: a mod in its skill's list, results and a merged keystone.
    struct Round;

    impl Stage for Round {
        fn id(&self) -> StageId {
            StageId::new("round")
        }

        fn writes(&self) -> &'static [OutFamily] {
            &[OutFamily::Attributes]
        }

        fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
            ctx.add_skill_mod(invocation.skill.as_ref().unwrap(), life())?;
            for actor in [ActorRef::Player, ActorRef::Enemy] {
                ctx.set_stat(actor, OutStat::Str, 1.0)?;
            }
            ctx.add_keystone("Keystone")
        }
    }

    #[test]
    fn perform_start_gives_each_player_skill_an_empty_list_under_its_base_and_drops_results() {
        let budget = &mut RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        for actor in [ActorRef::Player, ActorRef::Enemy] {
            state.add_actor(actor, budget).unwrap();
        }
        let id = SkillId::new("ArcPlayer").unwrap();
        let main = state.add_skill(ActorRef::Player, id, budget).unwrap();
        let base = state.skill(&main).unwrap().base_list();
        state.world_mut().add_mod(base, life(), budget).unwrap();
        let mut schedule = Schedule::new();
        (schedule.begin_pass(PassKind::Main, PassEnv::Main, budget)).unwrap();
        let scope = Scope::in_perform(ActorRef::Player, main.clone());
        for stage in [&PerformStart as &dyn Stage, &Round, &PerformStart] {
            schedule.invoke(stage, scope.clone(), budget).unwrap();
        }
        schedule.end_pass(budget).unwrap();
        let mut envs = Envs::new(state);
        schedule.run(&mut envs, budget).unwrap();

        let state = envs.main();
        let list = state.skill(&main).unwrap().mod_list();
        assert_ne!(list, base);
        assert_eq!(state.world().parent_of(list), Ok(Some(base)));
        assert_eq!(state.world().list_mods(list), Ok(&[][..]));
        assert_eq!(state.world().list_mods(base).unwrap(), [life()]);
        for actor in [ActorRef::Player, ActorRef::Enemy] {
            assert_eq!(state.stats(actor).unwrap().get(OutStat::Str), None);
            let id = state.actor_id(actor).unwrap();
            assert_eq!(state.world().stats(id).unwrap().count(), 0);
        }
        assert!(state.keystones().is_empty());
    }
}
