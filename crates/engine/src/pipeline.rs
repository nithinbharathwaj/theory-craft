//! The stages of one calculation and the schedule that runs them, built in two phases at the
//! `initEnv` boundary (docs/design/notes/0015-offence-in-production.md §3, §4).

// Behaviour reference: Modules/Calcs.lua calcs.buildOutput (lines 508-519); CalcPerform.lua
// calcs.perform (lines 1403-1425, 3741-3752); CalcOffence.lua calcs.offence § a disabled skill
// (lines 670-697) @ 868135ae

use std::error::Error as _;
use std::fmt;
use std::num::NonZeroU32;

use tc_build::Build;
use tc_core::budget::BudgetedVec;
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;

use crate::offence::{Offence, OffenceStages, PassList};
use crate::perform::{
    ArmourItems, Attributes, BaseDefences, Block, Charges, KeystoneMerge, Keystones, MiscBuffs,
    Mitigation, PerformStages, Pools, Resistances, SpeedMods,
};
use crate::setup::{Setup, SetupStages, new_state};
use crate::{
    ActorRef, CalcEnv, CalcError, Capture, Diagnostic, DiagnosticKind, Envs, InvocationId,
    OutFamily, PassEnv, PassKind, Progress, Schedule, Scope, SkillRef, Stage, State,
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
    block: Block<'d>,
    base_defences: BaseDefences,
    mitigation: Mitigation<'d>,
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
            block: Block::new(data),
            base_defences: BaseDefences::new(),
            mitigation: Mitigation::new(data),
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
            armour_items: &ArmourItems,
            resistances: &self.resistances,
            block: &self.block,
            base_defences: &self.base_defences,
            mitigation: &self.mitigation,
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
    /// the player's offence. An offence error other than the budget's drops what offence wrote
    /// and is reported as [`DiagnosticKind::Failed`] (`offence.error`).
    ///
    /// # Errors
    ///
    /// [`CalcError::NoMainSkill`] when setup chose no main skill; [`CalcError::NoSkillCalc`]
    /// when it set none for it; otherwise the first error of a setup or perform step, or the
    /// budget.
    pub fn run(&self, budget: &mut RequestBudget) -> Result<ScheduleRun<'_>, CalcError> {
        let mut pass = MainPass::begin(&self.setup, self.data, budget)?;
        let main = main_skill(pass.state())?;
        let perform = self.perform();
        pass.run(
            |schedule, budget| perform.push(schedule, &main, budget),
            budget,
        )?;
        let flags = &pass.state().skill_calc(&main)?.flags;
        let disabled = flags.contains("disable");
        let passes = PassList::from(flags);
        let scope = Scope::in_perform(ActorRef::Player, main.clone());
        let offence: OffenceStages<'_> = self.offence.stages();
        let ran = pass.run(
            |schedule, budget| {
                if disabled {
                    offence.push_disabled(schedule, &scope, budget)
                } else {
                    offence.push(schedule, &scope, passes, budget)
                }
            },
            budget,
        );
        match ran {
            Ok(()) => {}
            Err(err @ CalcError::BudgetExceeded(_)) => return Err(err),
            Err(err) => {
                let families: Vec<OutFamily> = (offence.in_order().iter())
                    .flat_map(|stage| stage.writes().iter().copied())
                    .collect();
                let invocation = InvocationId {
                    stage: offence.skill_data.id(),
                    actor: ActorRef::Player,
                    skill: Some(main),
                    hand: None,
                    pass: PassKind::Main,
                    occurrence: NonZeroU32::MIN,
                };
                pass.fail(invocation, OFFENCE_ERROR, &err, &families, budget)?;
            }
        }
        pass.finish(budget)
    }
}

/// The mechanic of the [`DiagnosticKind::Failed`] an offence error reports.
const OFFENCE_ERROR: &str = "offence.error";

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

/// One main pass on a new state, run in phases: setup first, then each group of steps pushed
/// from the state the earlier ones left, capturing each checkpoint.
pub(crate) struct MainPass<'s> {
    schedule: Schedule<'s>,
    envs: Envs,
    progress: Progress,
}

impl<'s> MainPass<'s> {
    /// Opens the main pass and runs `setup`'s steps.
    ///
    /// # Errors
    ///
    /// [`CalcError::ModDb`] when the data's precision table is malformed; otherwise as
    /// [`Schedule::run_pending`].
    pub(crate) fn begin(
        setup: &'s SetupStages<'_>,
        data: &GameData,
        budget: &mut RequestBudget,
    ) -> Result<Self, CalcError> {
        let mut pass = Self {
            schedule: Schedule::new(),
            envs: Envs::new(new_state(data, budget)?),
            progress: Progress::capturing(),
        };
        (pass.schedule).begin_pass(PassKind::Main, PassEnv::Main, budget)?;
        pass.run(|schedule, budget| setup.push(schedule, budget), budget)?;
        Ok(pass)
    }

    /// The state the steps run so far left.
    pub(crate) fn state(&self) -> &State {
        self.envs.get(PassEnv::Main)
    }

    /// Runs the steps `push` appends.
    ///
    /// # Errors
    ///
    /// As `push` and [`Schedule::run_pending`].
    pub(crate) fn run(
        &mut self,
        push: impl FnOnce(&mut Schedule<'s>, &mut RequestBudget) -> Result<(), CalcError>,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        push(&mut self.schedule, budget)?;
        (self.schedule).run_pending(&mut self.progress, &mut self.envs, budget)
    }

    /// Drops the player's values of `families` and reports `err`, with its sources, as
    /// `invocation`'s [`DiagnosticKind::Failed`] `mechanic`.
    fn fail(
        &mut self,
        invocation: InvocationId,
        mechanic: &'static str,
        err: &CalcError,
        families: &[OutFamily],
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let mut message = err.to_string();
        let mut source = err.source();
        while let Some(cause) = source {
            message.push_str(": ");
            message.push_str(&cause.to_string());
            source = cause.source();
        }
        let kind = DiagnosticKind::Failed {
            mechanic,
            message: message.into(),
        };
        budget.reserve_bytes(kind.heap_bytes())?;
        let state = self.envs.get_mut(PassEnv::Main);
        state.stats_mut(ActorRef::Player)?.drop_families(families);
        state.report(Diagnostic { invocation, kind }, budget)
    }

    /// Closes the pass.
    ///
    /// # Errors
    ///
    /// As [`Schedule::end_pass`] and [`Schedule::run_pending`].
    pub(crate) fn finish(
        mut self,
        budget: &mut RequestBudget,
    ) -> Result<ScheduleRun<'s>, CalcError> {
        self.schedule.end_pass(budget)?;
        (self.schedule).run_pending(&mut self.progress, &mut self.envs, budget)?;
        Ok(ScheduleRun {
            schedule: self.schedule,
            envs: self.envs,
            captures: self.progress.into_captures(),
        })
    }
}
