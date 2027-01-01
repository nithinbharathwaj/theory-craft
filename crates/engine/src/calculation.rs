//! One request's calculation of a build: the schedule a composition root runs (design note 0002
//! §9, design note 0005 §2).

use tc_build::Build;
use tc_core::budget::BudgetedVec;
use tc_core::calc::full_dps::FullDpsPass;
use tc_core::canon::CanonValue;
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;

use crate::build_output::FullDpsOutput;
use crate::perform::PerformStages;
use crate::pipeline::{Calc, DotSources};
use crate::setup::{SetupKey, SetupStages, Setups, resolve};
use crate::{ActorRef, CalcEnv, CalcError, Capture, Diagnostic, Envs, Pipeline, State};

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
        let output = envs.main().stats(ActorRef::Player)?.project(budget)?;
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
        self.envs.main().diagnostics()
    }

    /// The harvest of each Full DPS round, in round order. A Living Lightning bolt runs no round,
    /// and no harvest has a minion actor; both are reported in the diagnostics.
    #[must_use]
    pub fn full_dps(&self) -> &[FullDpsPass] {
        self.envs.main().full_dps()
    }

    pub(crate) fn state(&self) -> &State {
        self.envs.main()
    }
}

/// Calculates `build` on `data`, with mod lines parsed by `source`: the main pass of setup, then,
/// for the main skill setup chose, the perform stages and the player's offence, with the Full DPS
/// pass inside it, then the build output, capturing each checkpoint, and projects the player's
/// output.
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
    let setups = Setups::new(resolve(build, data, source, budget)?, budget)?;
    let env = CalcEnv::new(build, data, setups.get(SetupKey::Main)?);
    let pipeline = Pipeline::new(build, data, &setups, &env, source)?;
    let run = pipeline.run(budget)?;
    Calculation::of(run.envs, run.captures, budget)
}

/// Calculates `build` on `data` with `perform` in the perform slots and no offence: resolves the
/// build, then runs the main pass of the setup steps and `perform`'s steps for the main skill
/// setup chose, with the Full DPS pass inside it, then the build output, capturing each
/// checkpoint, and projects the player's output.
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
    let setups = Setups::new(resolve(build, data, source, budget)?, budget)?;
    let setup = SetupStages::new(build, data, &setups, source);
    let full_dps_output = FullDpsOutput::new(data);
    let dot_sources = DotSources::new(data);
    let calc = Calc {
        data,
        setups: &setups,
        setup: &setup,
        perform,
        offence: None,
        full_dps_output: &full_dps_output,
        dot_sources: &dot_sources,
    };
    let run = calc.run(budget)?;
    Calculation::of(run.envs, run.captures, budget)
}
