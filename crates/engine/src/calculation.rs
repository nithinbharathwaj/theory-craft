//! One request's calculation of a build: the schedule a composition root runs (design note 0002
//! §9, design note 0005 §2).

use tc_build::Build;
use tc_core::budget::BudgetedVec;
use tc_core::canon::CanonValue;
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;

use crate::perform::{
    Attributes, BaseDefences, DEFAULT_MAIN_SKILL, PerformStages, Pools, Resistances,
};
use crate::setup::{SetupStages, new_state, resolve};
use crate::{
    ActiveSkill, ActorRef, CalcError, Capture, Diagnostic, Envs, PassEnv, PassKind, Schedule,
    SkillId, State,
};

/// A finished calculation: the player's output and the diagnostics the stages reported.
#[derive(Debug)]
pub struct Calculation {
    output: CanonValue,
    captures: BudgetedVec<Capture>,
    envs: Envs,
    main_effect: Option<usize>,
}

impl Calculation {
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

    /// The main skill's active skill: the main effect's, or PoB's default skill when the build
    /// has no main skill. `None` when setup recorded neither.
    #[must_use]
    pub fn main_skill(&self) -> Option<&ActiveSkill> {
        let state = self.state();
        match self.main_effect {
            Some(index) => state
                .effects()
                .iter()
                .find(|effect| effect.effect == index)
                .map(|effect| &effect.skill),
            None => state.default_skill(),
        }
    }

    pub(crate) fn state(&self) -> &State {
        self.envs.get(PassEnv::Main)
    }
}

/// Calculates `build` on `data`, with mod lines parsed by `source`: setup and the M1 perform
/// stages in one main pass, as [`calculate_with`] runs them.
///
/// # Errors
///
/// As [`calculate_with`].
pub fn calculate(
    build: &Build,
    data: &GameData,
    source: &dyn ModSource,
    budget: &mut RequestBudget,
) -> Result<Calculation, CalcError> {
    let (attributes, pools) = (Attributes::new(data), Pools::new(data));
    let (resistances, base_defences) = (Resistances::new(data), BaseDefences::new());
    let perform = PerformStages {
        attributes: &attributes,
        pools: &pools,
        resistances: &resistances,
        base_defences: &base_defences,
    };
    calculate_with(build, data, source, perform, budget)
}

/// Calculates `build` on `data` with `perform` in the perform slots: resolves the build, then runs
/// one main pass of the setup steps and `perform`'s steps for the main skill, capturing
/// each checkpoint, and projects the player's output.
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
    let setup = SetupStages::new(build, data, &resolved, source);
    let mut state = new_state(data, budget)?;
    let main_effect = resolved.skills().main_index();
    let main_skill = resolved.skills().main_skill();
    let skill = SkillId::new(main_skill.map_or(DEFAULT_MAIN_SKILL, |effect| &effect.skill.id))?;
    let main = state.add_skill(ActorRef::Player, skill, budget)?;
    let mut schedule = Schedule::new();
    schedule.begin_pass(PassKind::Main, PassEnv::Main, budget)?;
    setup.push(&mut schedule, budget)?;
    perform.push(&mut schedule, &main, budget)?;
    schedule.end_pass(budget)?;
    let mut envs = Envs::new(state);
    let captures = schedule.run_captured(&mut envs, budget)?;
    let output = envs
        .get(PassEnv::Main)
        .stats(ActorRef::Player)?
        .project(budget)?;
    Ok(Calculation {
        output,
        captures,
        envs,
        main_effect,
    })
}
