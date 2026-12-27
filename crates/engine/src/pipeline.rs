//! The stages of one calculation and the schedule that runs them, built in two phases at the
//! `initEnv` boundary (docs/design/notes/0015-offence-in-production.md §3, §4).

// Behaviour reference: Modules/Calcs.lua calcs.buildOutput (lines 508-519); CalcPerform.lua
// calcs.perform (lines 1403-1425, 3741-3752); CalcOffence.lua calcs.offence § a disabled skill
// (lines 670-697) @ 868135ae

use std::fmt;

use tc_build::Build;
use tc_core::budget::BudgetedVec;
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;

use crate::offence::{Offence, OffenceStages, PassList};
use crate::perform::{
    Attributes, BaseDefences, Charges, KeystoneMerge, Keystones, MiscBuffs, PerformStages, Pools,
    Resistances, SpeedMods,
};
use crate::setup::{Setup, SetupStages, new_state};
use crate::{
    ActorRef, CalcEnv, CalcError, Capture, Envs, PassEnv, PassKind, Progress, Schedule, Scope,
    SkillRef, Stage, State,
};

/// Every stage of one calculation of a build: setup, the perform stages and offence.
pub struct Pipeline<'d> {
    data: &'d GameData,
    setup: SetupStages<'d>,
    keystones: Keystones<'d>,
    attributes: Attributes<'d>,
    keystones_after_buffs: Keystones<'d>,
    charges: Charges,
    misc_buffs: MiscBuffs,
    pools: Pools<'d>,
    resistances: Resistances<'d>,
    base_defences: BaseDefences,
    speed: SpeedMods<'d>,
    offence: Offence<'d>,
}

/// A finished run of a schedule: the schedule, the envs it ran on and its captures.
#[derive(Debug)]
pub struct ScheduleRun<'s> {
    /// The schedule, every step pushed.
    pub schedule: Schedule<'s>,
    /// The envs after the last step.
    pub envs: Envs,
    /// Each checkpoint step's capture, in step order.
    pub captures: BudgetedVec<Capture>,
}

impl<'d> Pipeline<'d> {
    /// The stages for `build`, resolved as `setup`, in `env`, on `data`, parsing mod lines with
    /// `source`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks a constant or table an offence stage reads.
    pub fn new(
        build: &'d Build,
        data: &'d GameData,
        setup: &'d Setup<'d>,
        env: &CalcEnv,
        source: &'d dyn ModSource,
    ) -> Result<Self, CalcError> {
        Ok(Self {
            data,
            setup: SetupStages::new(build, data, setup, env, source),
            keystones: Keystones::new(data, source, KeystoneMerge::Start),
            attributes: Attributes::new(data),
            keystones_after_buffs: Keystones::new(data, source, KeystoneMerge::AfterBuffs),
            charges: Charges::new(),
            misc_buffs: MiscBuffs::new(),
            pools: Pools::new(data),
            resistances: Resistances::new(data),
            base_defences: BaseDefences::new(),
            speed: SpeedMods::new(data),
            offence: Offence::new(data, env)?,
        })
    }

    /// The perform stages, lent in schedule order.
    #[must_use]
    pub fn perform(&self) -> PerformStages<'_> {
        PerformStages {
            keystones: &self.keystones,
            attributes: &self.attributes,
            keystones_after_buffs: &self.keystones_after_buffs,
            charges: &self.charges,
            misc_buffs: &self.misc_buffs,
            pools: &self.pools,
            resistances: &self.resistances,
            base_defences: &self.base_defences,
            speed: &self.speed,
        }
    }

    /// Every stage the pipeline schedules, each once, in the order they first run.
    pub fn stages(&self) -> impl Iterator<Item = &dyn Stage> {
        let setup = self.setup.in_order();
        let perform = self.perform().in_order();
        let offence = self.offence.stages().in_order();
        setup.into_iter().chain(perform).chain(offence)
    }

    /// Runs one main pass: setup, then, for the main skill setup chose, the perform stages and
    /// the player's offence.
    ///
    /// # Errors
    ///
    /// [`CalcError::NoMainSkill`] when setup chose no main skill; [`CalcError::NoSkillCalc`]
    /// when it set none for it; otherwise the first error of a step or the budget.
    pub fn run(&self, budget: &mut RequestBudget) -> Result<ScheduleRun<'_>, CalcError> {
        run_main_pass(&self.setup, self.data, budget, |schedule, state, budget| {
            self.push_main(schedule, state, budget)
        })
    }

    fn push_main<'s>(
        &'s self,
        schedule: &mut Schedule<'s>,
        state: &State,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let main = main_skill(state)?;
        self.perform().push(schedule, &main, budget)?;
        let flags = &state.skill_calc(&main)?.flags;
        let scope = Scope::in_perform(ActorRef::Player, main.clone());
        let offence: OffenceStages<'s> = self.offence.stages();
        if flags.contains("disable") {
            offence.push_disabled(schedule, &scope, budget)
        } else {
            offence.push(schedule, &scope, PassList::from(flags), budget)
        }
    }
}

impl fmt::Debug for Pipeline<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ids: Vec<_> = self.stages().map(|stage| stage.id()).collect();
        f.debug_tuple("Pipeline").field(&ids).finish()
    }
}

/// The player's main skill, as setup chose it.
pub(crate) fn main_skill(state: &State) -> Result<SkillRef, CalcError> {
    (state.main_skill(ActorRef::Player)?.cloned()).ok_or(CalcError::NoMainSkill)
}

/// Runs one main pass on a new state in two phases: `setup` first, then the steps `push` appends
/// from the state setup left, capturing each checkpoint.
///
/// # Errors
///
/// [`CalcError::ModDb`] when the data's precision table is malformed; otherwise as
/// [`Schedule::run_pending`] and `push`.
pub(crate) fn run_main_pass<'s>(
    setup: &'s SetupStages<'_>,
    data: &GameData,
    budget: &mut RequestBudget,
    push: impl FnOnce(&mut Schedule<'s>, &State, &mut RequestBudget) -> Result<(), CalcError>,
) -> Result<ScheduleRun<'s>, CalcError> {
    let mut envs = Envs::new(new_state(data, budget)?);
    let mut schedule = Schedule::new();
    let mut progress = Progress::capturing();
    schedule.begin_pass(PassKind::Main, PassEnv::Main, budget)?;
    setup.push(&mut schedule, budget)?;
    schedule.run_pending(&mut progress, &mut envs, budget)?;
    push(&mut schedule, envs.get(PassEnv::Main), budget)?;
    schedule.end_pass(budget)?;
    schedule.run_pending(&mut progress, &mut envs, budget)?;
    Ok(ScheduleRun {
        schedule,
        envs,
        captures: progress.into_captures(),
    })
}
