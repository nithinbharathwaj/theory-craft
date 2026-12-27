//! One request's calculation of a build: the schedule a composition root runs (design note 0002
//! §9, design note 0005 §2).

use tc_build::Build;
use tc_core::budget::BudgetedVec;
use tc_core::canon::CanonValue;
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;

use crate::perform::PerformStages;
use crate::pipeline::{main_skill, run_main_pass};
use crate::setup::{SetupStages, resolve};
use crate::{
    ActorRef, CalcEnv, CalcError, Capture, Diagnostic, Envs, PassEnv, Pipeline, SkillFlags,
};

/// A finished calculation: the player's output and the diagnostics the stages reported.
#[derive(Debug)]
pub struct Calculation {
    output: CanonValue,
    captures: BudgetedVec<Capture>,
    envs: Envs,
}

impl Calculation {
    fn of(
        envs: Envs,
        captures: BudgetedVec<Capture>,
        budget: &mut RequestBudget,
    ) -> Result<Self, CalcError> {
        let output = envs
            .get(PassEnv::Main)
            .stats(ActorRef::Player)?
            .project(budget)?;
        Ok(Self {
            output,
            captures,
            envs,
        })
    }

    /// The player's output table after the last step, in the nested canon form of
    /// [`StatStore::project`](crate::StatStore::project).
    #[must_use]
    pub fn output(&self) -> &CanonValue {
        &self.output
    }

    /// Each checkpoint step's instance and its actor's output, in step order.
    #[must_use]
    pub fn captures(&self) -> &[Capture] {
        self.captures.as_slice()
    }

    /// The diagnostics, in the order the stages reported them. Results that a diagnostic names
    /// may differ from PoB's.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        self.envs.get(PassEnv::Main).diagnostics()
    }

    /// The player's main skill's flags, PoB's `skillFlags`, as the pass left them: offence's
    /// changes (`showAverage`, `notAverage` and the rest) included. A main skill without a
    /// calculation state gives the flags setup built it with. `None` when setup chose no main
    /// skill.
    #[must_use]
    pub fn main_skill_flags(&self) -> Option<&SkillFlags> {
        let state = self.envs.get(PassEnv::Main);
        let main = state.main_skill(ActorRef::Player).ok().flatten()?;
        if let Ok(calc) = state.skill_calc(main) {
            return Some(&calc.flags);
        }
        let built = state.effects().iter().map(|effect| &effect.skill);
        built
            .chain(state.default_skill())
            .find(|skill| skill.mod_list == *main)
            .map(|skill| &skill.flags)
    }
}

/// Calculates `build` on `data`, with mod lines parsed by `source`: one main pass of setup, then,
/// for the main skill setup chose, the perform stages and the player's offence, capturing each
/// checkpoint, and projects the player's output.
///
/// # Errors
///
/// As [`calculate_with`]; [`CalcError::MissingData`] when the data lacks a constant an offence
/// stage reads.
pub fn calculate(
    build: &Build,
    data: &GameData,
    source: &dyn ModSource,
    budget: &mut RequestBudget,
) -> Result<Calculation, CalcError> {
    let resolved = resolve(build, data, budget)?;
    let env = CalcEnv::new(build, data, &resolved)?;
    let pipeline = Pipeline::new(build, data, &resolved, &env, source)?;
    let run = pipeline.run(budget)?;
    Calculation::of(run.envs, run.captures, budget)
}

/// Calculates `build` on `data` with `perform` in the perform slots: resolves the build, then runs
/// one main pass of the setup steps and `perform`'s steps for the main skill setup chose,
/// capturing each checkpoint, and projects the player's output.
///
/// # Errors
///
/// [`CalcError::InvalidBuild`] when PoB would refuse the build; [`CalcError::BudgetExceeded`];
/// otherwise the first error of a stage.
pub fn calculate_with(
    build: &Build,
    data: &GameData,
    source: &dyn ModSource,
    perform: PerformStages<'_>,
    budget: &mut RequestBudget,
) -> Result<Calculation, CalcError> {
    let resolved = resolve(build, data, budget)?;
    let env = CalcEnv::new(build, data, &resolved)?;
    let setup = SetupStages::new(build, data, &resolved, &env, source);
    let run = run_main_pass(&setup, data, budget, |schedule, state, budget| {
        perform.push(schedule, &main_skill(state)?, budget)
    })?;
    Calculation::of(run.envs, run.captures, budget)
}
