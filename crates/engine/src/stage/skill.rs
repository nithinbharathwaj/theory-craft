//! The offence state a stage reads and changes through its context: the skill's calculation
//! state and mod list, the actor's weapons, the offence call and each pass's output
//! (docs/design/notes/0010-offence-framework.md §7.4, §7.5).

use std::borrow::Cow;
use std::mem::size_of;
use tc_core::calc::conversion::ConversionMatrix;
use tc_core::calc::dps::HitAverages;
use tc_core::model::{ModName, ModValue, Modifier, VarId};
use tc_core::stats::{Hand, HandStat, OutStat};
use tc_moddb::{QueryCfg, StoreId, World};

use super::{StageCtx, metered};
use crate::ids::by_hand;
use crate::offence::{OffencePass, PassList};
use crate::skill_calc::{SkillCalc, SkillData, entry_bytes};
use crate::weapon::{PassSource, WeaponSource};
use crate::{
    ActorRef, CalcError, CfgSel, InvocationId, OffenceCall, SkillRef, State, StoredAccuracy,
};

/// The actor, skill and hand of one offence invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OffenceAt {
    /// The actor offence runs for.
    pub actor: ActorRef,
    /// The skill offence runs for.
    pub skill: SkillRef,
    /// The hand of a hand pass; `None` for a skill-level stage or the `Skill` pass.
    pub hand: Option<Hand>,
}

impl OffenceAt {
    /// The actor, skill and hand of `invocation`.
    ///
    /// # Errors
    ///
    /// [`CalcError::NoInvocationSkill`] when the invocation has no skill.
    pub fn of(invocation: &InvocationId) -> Result<Self, CalcError> {
        let skill = invocation.skill.clone();
        Ok(Self {
            actor: invocation.actor,
            skill: skill.ok_or(CalcError::NoInvocationSkill)?,
            hand: invocation.hand,
        })
    }

    /// The pass the invocation runs in.
    #[must_use]
    pub fn pass(&self) -> OffencePass {
        self.hand.map_or(OffencePass::Skill, OffencePass::Hand)
    }

    /// The pass's cfg: the hand's cfg in a hand pass, else the skill cfg.
    #[must_use]
    pub fn cfg(&self) -> CfgSel<'_> {
        match self.hand {
            Some(hand) => CfgSel::Hand(&self.skill, hand),
            None => CfgSel::Skill(&self.skill),
        }
    }
}

/// The cfg `sel` selects in `state`, with `nil` standing for PoB's `nil` cfg.
fn select<'s>(
    state: &'s State,
    sel: CfgSel<'s>,
    nil: &'s QueryCfg,
) -> Result<&'s QueryCfg, CalcError> {
    match sel {
        CfgSel::Nil => Ok(nil),
        CfgSel::Given(cfg) => Ok(cfg),
        CfgSel::Skill(skill) => Ok(state.skill_calc(skill)?.cfg()),
        CfgSel::Hand(skill, hand) => state
            .skill_calc(skill)?
            .hand_cfg(hand)
            .ok_or(CalcError::NoPassSource { hand }),
    }
}

impl StageCtx<'_> {
    /// The calculation state of `skill`.
    ///
    /// # Errors
    ///
    /// As [`State::skill_calc`].
    pub fn skill_calc(&self, skill: &SkillRef) -> Result<&SkillCalc, CalcError> {
        self.state.skill_calc(skill)
    }

    /// `actor`'s weapon in `hand`, if it has one.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`].
    pub fn weapon(&self, actor: ActorRef, hand: Hand) -> Result<Option<&WeaponSource>, CalcError> {
        self.state.weapon(actor, hand)
    }

    /// `actor`'s current offence call, once a stage has written to it.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`].
    pub fn offence_call(&self, actor: ActorRef) -> Result<Option<&OffenceCall>, CalcError> {
        self.state.offence_call(actor)
    }

    /// The source `at`'s pass reads its base values from: the skill's data for the `Skill`
    /// pass, the hand's source in the pass list for a hand pass.
    ///
    /// # Errors
    ///
    /// [`CalcError::NoPassSource`] when the pass list gives the hand no source; the errors of
    /// [`skill_calc`](Self::skill_calc).
    pub fn pass_source(&self, at: &OffenceAt) -> Result<PassSource<'_>, CalcError> {
        let Some(hand) = at.hand else {
            return Ok(PassSource::Skill(&self.state.skill_calc(&at.skill)?.data));
        };
        let call = self.state.offence_call(at.actor)?;
        let source = call.and_then(|call| by_hand(call.sources(), hand).as_ref());
        source
            .map(PassSource::Hand)
            .ok_or(CalcError::NoPassSource { hand })
    }

    /// The value of `stat` in `at`'s pass output, if written: the hand's table for a hand pass,
    /// the actor's twin [`OutStat`] for the `Skill` pass.
    ///
    /// # Errors
    ///
    /// [`CalcError::NoSkillPassStat`] when `stat` has no twin; [`CalcError::UnknownActor`].
    pub fn pass_stat(&self, at: &OffenceAt, stat: HandStat) -> Result<Option<f64>, CalcError> {
        let stats = self.state.stats(at.actor)?;
        Ok(match at.hand {
            Some(hand) => stats.hand(hand, stat),
            None => stats.get(twin(stat)?),
        })
    }

    /// Runs ModDb queries on `store` with the cfg `cfg` selects, lent from the state, metered as
    /// [`query`](Self::query) meters them.
    ///
    /// # Errors
    ///
    /// [`CalcError::NoPassSource`] when a hand has no cfg; the errors of
    /// [`skill_calc`](Self::skill_calc) and [`query`](Self::query).
    pub fn query_store<T>(
        &mut self,
        store: StoreId,
        cfg: CfgSel<'_>,
        query: impl FnOnce(
            &World,
            StoreId,
            &QueryCfg,
            &mut tc_core::RequestBudget,
        ) -> Result<T, tc_moddb::Error>,
    ) -> Result<T, CalcError> {
        let nil = QueryCfg::default();
        let state: &State = self.state;
        let cfg = select(state, cfg, &nil)?;
        let result = metered(self.budget, |meter| query(state.world(), store, cfg, meter))?;
        self.in_stage(result)
    }

    /// `store:List(cfg, names…)` over `store` and its parents, in PoB's order, each value
    /// copied out once its memory is reserved.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; the errors of [`query_store`](Self::query_store).
    pub(crate) fn list_owned(
        &mut self,
        store: StoreId,
        cfg: CfgSel<'_>,
        names: &[ModName],
    ) -> Result<Vec<ModValue>, CalcError> {
        let nil = QueryCfg::default();
        let state: &State = self.state;
        let cfg = select(state, cfg, &nil)?;
        let listed = metered(self.budget, |meter| {
            state.world().list(store, cfg, names, meter)
        })?;
        let listed = self.in_stage(listed)?;
        let bytes = (listed.iter())
            .map(|value| size_of::<ModValue>().saturating_add(value.heap_bytes()))
            .fold(0, usize::saturating_add);
        self.budget.reserve_bytes(bytes)?;
        Ok(listed.into_iter().map(Cow::into_owned).collect())
    }

    /// Runs ModDb queries on `skill`'s mod list, as [`query_store`](Self::query_store) does.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownSkill`]; the errors of [`query_store`](Self::query_store).
    pub fn query_skill<T>(
        &mut self,
        skill: &SkillRef,
        cfg: CfgSel<'_>,
        query: impl FnOnce(
            &World,
            StoreId,
            &QueryCfg,
            &mut tc_core::RequestBudget,
        ) -> Result<T, tc_moddb::Error>,
    ) -> Result<T, CalcError> {
        let store = self.state.skill(skill)?.mod_list();
        self.query_store(store, cfg, query)
    }

    /// Replaces the first mod in `skill`'s mod list and its parents with `modifier`'s name, type
    /// and source, PoB's `ReplaceMod`. Returns whether one was replaced.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownSkill`].
    pub fn replace_skill_mod(
        &mut self,
        skill: &SkillRef,
        modifier: Modifier,
    ) -> Result<bool, CalcError> {
        let store = self.state.skill(skill)?.mod_list();
        self.budget.reserve_bytes(modifier.heap_bytes())?;
        let replaced = self
            .state
            .world_mut()
            .replace_mod(store, modifier, self.budget);
        self.in_stage(replaced)
    }

    /// Sets condition `var` of `skill`'s mod list, `skillModList.conditions`.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownSkill`].
    pub fn set_skill_list_condition(
        &mut self,
        skill: &SkillRef,
        var: VarId,
        value: bool,
    ) -> Result<(), CalcError> {
        let store = self.state.skill(skill)?.mod_list();
        let set = self
            .state
            .world_mut()
            .set_condition(store, var, value, self.budget);
        self.in_stage(set)
    }

    /// Sets `skillData[key]`.
    ///
    /// # Errors
    ///
    /// [`CalcError::SkillDataValue`] when `value` is not a number, a boolean or a string;
    /// [`CalcError::BudgetExceeded`]; the errors of [`skill_calc`](Self::skill_calc).
    pub fn set_skill_data(
        &mut self,
        skill: &SkillRef,
        key: &str,
        value: ModValue,
    ) -> Result<(), CalcError> {
        self.budget.reserve_bytes(entry_bytes(key, &value))?;
        let stage = self.stage;
        let calc = self.state.skill_calc_mut(skill)?;
        calc.data
            .set(key, value)
            .map_err(|_| CalcError::SkillDataValue {
                stage,
                key: key.into(),
            })
    }

    /// Empties `skill`'s `skillData`, giving back what it held.
    pub(crate) fn take_skill_data(&mut self, skill: &SkillRef) -> Result<SkillData, CalcError> {
        Ok(std::mem::take(&mut self.state.skill_calc_mut(skill)?.data))
    }

    /// Clears `skillData[key]`.
    ///
    /// # Errors
    ///
    /// The errors of [`skill_calc`](Self::skill_calc).
    pub fn remove_skill_data(&mut self, skill: &SkillRef, key: &str) -> Result<(), CalcError> {
        self.state.skill_calc_mut(skill)?.data.remove(key);
        Ok(())
    }

    /// Sets or clears `skillFlags[name]`.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; the errors of [`skill_calc`](Self::skill_calc).
    pub fn set_skill_flag(
        &mut self,
        skill: &SkillRef,
        name: &str,
        value: bool,
    ) -> Result<(), CalcError> {
        self.budget.reserve_bytes(name.len() + 32)?;
        let flags = &mut self.state.skill_calc_mut(skill)?.flags;
        if value {
            flags.set(name);
        } else {
            flags.unset(name);
        }
        Ok(())
    }

    /// Sets `cfg.skillCond[var]` of the skill cfg (`hand` `None`), inherited by every hand cfg
    /// without its own entry, or of `hand`'s cfg.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; the errors of [`skill_calc`](Self::skill_calc).
    pub fn set_cfg_condition(
        &mut self,
        skill: &SkillRef,
        hand: Option<Hand>,
        var: VarId,
        value: bool,
    ) -> Result<(), CalcError> {
        self.budget.reserve_bytes(3 * 32)?;
        self.state
            .skill_calc_mut(skill)?
            .set_condition(hand, var, value);
        Ok(())
    }

    /// Replaces `actor`'s conversion table.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_conversion(
        &mut self,
        actor: ActorRef,
        conversion: ConversionMatrix,
    ) -> Result<(), CalcError> {
        let call = self.state.offence_call_mut(actor, self.budget)?;
        call.set_conversion(conversion);
        Ok(())
    }

    /// Replaces `actor`'s pass list and hand sources, clears loop A's carry, and attaches the
    /// cfg of every hand that has a pass to its output table.
    ///
    /// # Errors
    ///
    /// [`CalcError::NoPassSource`] when a hand with a pass has no source or `skill` has no cfg
    /// for it; [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`]; the errors of
    /// [`skill_calc`](Self::skill_calc).
    pub fn set_passes(
        &mut self,
        actor: ActorRef,
        skill: &SkillRef,
        passes: PassList,
        sources: [Option<WeaponSource>; 2],
    ) -> Result<(), CalcError> {
        let calc = self.state.skill_calc(skill)?;
        let hands = || {
            passes.passes().filter_map(|pass| match pass {
                OffencePass::Hand(hand) => Some(hand),
                OffencePass::Skill => None,
            })
        };
        for hand in hands() {
            if by_hand(&sources, hand).is_none() || calc.hand_cfg(hand).is_none() {
                return Err(CalcError::NoPassSource { hand });
            }
        }
        let bytes: usize = sources.iter().flatten().map(WeaponSource::heap_bytes).sum();
        self.budget.reserve_bytes(bytes)?;
        let call = self.state.offence_call_mut(actor, self.budget)?;
        call.set_passes(skill, passes, sources);
        let calc = self.state.skill_calc_mut(skill)?;
        for hand in hands() {
            calc.attach(hand);
        }
        Ok(())
    }

    /// `actor`'s weapon range in `hand`, once a stage has set it.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`].
    pub fn weapon_range(&self, actor: ActorRef, hand: Hand) -> Result<Option<f64>, CalcError> {
        self.state.weapon_range(actor, hand)
    }

    /// Stores the main hand's accuracy for `actor`'s off hand.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_main_hand_accuracy(
        &mut self,
        actor: ActorRef,
        accuracy: StoredAccuracy,
    ) -> Result<(), CalcError> {
        let call = self.state.offence_call_mut(actor, self.budget)?;
        call.set_main_hand_accuracy(accuracy);
        Ok(())
    }

    /// Stores the hit averages of `actor`'s current pass.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_hit_averages(
        &mut self,
        actor: ActorRef,
        averages: HitAverages,
    ) -> Result<(), CalcError> {
        let call = self.state.offence_call_mut(actor, self.budget)?;
        call.set_hit_averages(averages);
        Ok(())
    }

    /// Sets the calculation state of `skill`, replacing any earlier one.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownSkill`].
    pub fn set_skill_calc(&mut self, skill: &SkillRef, calc: SkillCalc) -> Result<(), CalcError> {
        self.state.set_skill_calc(skill, calc, self.budget)
    }

    /// Sets `actor`'s weapon in `hand`.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_weapon(
        &mut self,
        actor: ActorRef,
        hand: Hand,
        weapon: WeaponSource,
    ) -> Result<(), CalcError> {
        self.state
            .set_weapon(actor, hand, Some(weapon), self.budget)
    }

    /// Sets `stat` in `at`'s pass output: in a hand pass, the hand's table and its cfg's skill
    /// stats once attached; in the `Skill` pass, the actor's twin [`OutStat`].
    ///
    /// # Errors
    ///
    /// [`CalcError::NoSkillPassStat`] when `stat` has no twin; the errors of
    /// [`set_hand_stat`](Self::set_hand_stat), [`set_stat`](Self::set_stat) and
    /// [`skill_calc`](Self::skill_calc).
    pub fn set_pass_stat(
        &mut self,
        at: &OffenceAt,
        stat: HandStat,
        value: f64,
    ) -> Result<(), CalcError> {
        match at.hand {
            Some(hand) => self.set_hand_stat(at.actor, hand, stat, value),
            None => self.set_stat(at.actor, twin(stat)?, value),
        }
    }

    /// Sets `actor`'s weapon range in `hand`, `actor.weaponRange1` or `weaponRange2`.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`].
    pub fn set_weapon_range(
        &mut self,
        actor: ActorRef,
        hand: Hand,
        range: f64,
    ) -> Result<(), CalcError> {
        self.state.set_weapon_range(actor, hand, range)
    }
}

/// The actor stat of `stat`'s name.
fn twin(stat: HandStat) -> Result<OutStat, CalcError> {
    OutStat::from_pob(stat.pob_name()).ok_or(CalcError::NoSkillPassStat {
        stat: stat.pob_name(),
    })
}
