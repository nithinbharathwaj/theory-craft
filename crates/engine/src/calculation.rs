//! One request's calculation of a build: the schedule a composition root runs (design note 0002
//! §9, design note 0005 §2).

use std::mem::size_of;

use tc_build::{Build, WeaponSet};
use tc_core::budget::BudgetedVec;
use tc_core::canon::CanonValue;
use tc_core::{ModSource, RequestBudget};
use tc_data::{GameData, NodeId};

use crate::perform::PerformStages;
use crate::pipeline::{MainPass, main_skill};
use crate::setup::{Setup, SetupStages, resolve};
use crate::{
    ActorRef, CalcEnv, CalcError, Capture, Diagnostic, Envs, PassEnv, Pipeline, SkillFlags, State,
};

/// A finished calculation: the player's output and the diagnostics the stages reported.
#[derive(Debug)]
pub struct Calculation {
    output: CanonValue,
    captures: BudgetedVec<Capture>,
    envs: Envs,
    main_skill_flags: SkillFlags,
    allocated_nodes: Box<[AllocatedPassive]>,
}

/// A passive node the active spec has allocated after setup's load.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct AllocatedPassive {
    /// The tree node.
    pub node: NodeId,
    /// The weapon set it is allocated for, if any.
    pub weapon_set: Option<WeaponSet>,
}

impl Calculation {
    fn of(
        setup: &Setup<'_>,
        envs: Envs,
        captures: BudgetedVec<Capture>,
        budget: &mut RequestBudget,
    ) -> Result<Self, CalcError> {
        let state = envs.get(PassEnv::Main);
        let output = state.stats(ActorRef::Player)?.project(budget)?;
        let flags = &state.skill_calc(&main_skill(state)?)?.flags;
        budget.reserve_bytes(flags.heap_bytes())?;
        let main_skill_flags = flags.clone();
        let allocated = setup.allocated();
        budget.reserve_bytes(
            allocated
                .len()
                .saturating_mul(size_of::<AllocatedPassive>()),
        )?;
        let mut allocated_nodes: Box<[AllocatedPassive]> = allocated
            .iter()
            .map(|allocated| AllocatedPassive {
                node: allocated.node.id,
                weapon_set: allocated.weapon_set,
            })
            .collect();
        allocated_nodes.sort_unstable_by_key(|allocated| allocated.node.get());
        Ok(Self {
            output,
            captures,
            envs,
            main_skill_flags,
            allocated_nodes,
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
    /// changes (`showAverage`, `notAverage` and the rest) included.
    #[must_use]
    pub fn main_skill_flags(&self) -> &SkillFlags {
        &self.main_skill_flags
    }

    /// The passive nodes the active spec has allocated after setup's load, the ones the tree
    /// stage reads, by ascending node id.
    #[must_use]
    pub fn allocated_nodes(&self) -> &[AllocatedPassive] {
        &self.allocated_nodes
    }

    pub(crate) fn state(&self) -> &State {
        self.envs.get(PassEnv::Main)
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
    Calculation::of(&resolved, run.envs, run.captures, budget)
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
    let mut pass = MainPass::begin(&setup, data, budget)?;
    let main = main_skill(pass.state())?;
    pass.run(
        |schedule, budget| perform.push(schedule, &main, budget),
        budget,
    )?;
    let run = pass.finish(budget)?;
    Calculation::of(&resolved, run.envs, run.captures, budget)
}
