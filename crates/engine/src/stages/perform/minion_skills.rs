//! `perform.minion_skills`: the main skill's minion, made again each perform with its skills
//! (design note 0028 §3, §4).

// Behaviour reference: src/Modules/CalcPerform.lua calcs.perform § build minion skills
// (lines 1413-1421), env.minion (line 1433) @ 868135ae. Other skills' minions are not actors:
// their skills only feed buffs (design note 0028 §5). `skillPartName` is display only.

use tc_data::GameData;

use crate::stages::setup::create_minion_skills;
use crate::{ActorRef, CalcError, InvocationId, OutFamily, Stage, StageCtx, StageId};

/// Gives the state the minion of the player's main skill, if it has one, with fresh stores and
/// the minion's skills, else no minion.
#[derive(Debug)]
pub struct MinionSkills<'d> {
    data: &'d GameData,
}

impl<'d> MinionSkills<'d> {
    /// The stage, building minion skills from `data`.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self { data }
    }
}

impl Stage for MinionSkills<'_> {
    fn id(&self) -> StageId {
        StageId::new("perform.minion_skills")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(ctx.state().effects().len())?;
        let state = ctx.state();
        let main = state.main_skill(ActorRef::Player)?;
        let effects = state.effects();
        let at = main.and_then(|main| effects.iter().position(|e| e.skill.mod_list == *main));
        let summoner = at.and_then(|at| effects.get(at));
        let summoner = summoner.filter(|effect| effect.skill.minion.is_some());
        let bytes = summoner.map_or(0, |effect| {
            effect.skill.heap_bytes() + std::mem::size_of_val(&*effect.supports)
        });
        ctx.reserve_bytes(bytes)?;
        let summoner = (at.and_then(|at| ctx.state().effects().get(at)))
            .filter(|effect| effect.skill.minion.is_some())
            .map(|effect| (effect.skill.clone(), effect.supports.clone()));
        ctx.reset_minion(
            summoner
                .as_ref()
                .and_then(|(skill, _)| skill.minion.as_ref()),
        )?;
        match summoner {
            Some((skill, supports)) => create_minion_skills(ctx, self.data, &skill, &supports),
            None => Ok(()),
        }
    }
}
