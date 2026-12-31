//! One `calcs.perform` call for a main skill on the top pass: the perform stages, then the
//! player's offence (docs/design/notes/0030-full-dps-passes.md §5.1).

// Behaviour reference: Modules/CalcPerform.lua calcs.perform § skipEHP, offence (lines 3739-3744);
// CalcOffence.lua calcs.offence § a disabled skill (lines 670-697) @ 868135ae

use tc_core::RequestBudget;

use super::Passes;
use crate::offence::{OffenceStages, PassList};
use crate::perform::{PerformOptions, PerformStages};
use crate::{ActorRef, CalcError, OutFamily, Scope, SkillRef, Step};

/// The mechanic of the [`DiagnosticKind::Failed`](crate::DiagnosticKind::Failed) an offence
/// error reports.
const OFFENCE_ERROR: &str = "offence.error";

/// The steps of one perform call: the perform stages for the player, as `options` say, then the
/// player's offence when the call has it.
#[derive(Clone, Copy, Debug)]
pub struct PerformCall<'s> {
    perform: PerformStages<'s>,
    offence: Option<OffenceStages<'s>>,
    options: PerformOptions,
}

impl<'s> PerformCall<'s> {
    /// A call of `perform` with `options` and no offence.
    #[must_use]
    pub const fn new(perform: PerformStages<'s>, options: PerformOptions) -> Self {
        Self {
            perform,
            offence: None,
            options,
        }
    }

    /// The call, with the player's offence after the perform stages.
    #[must_use]
    pub const fn with_offence(self, offence: OffenceStages<'s>) -> Self {
        Self {
            offence: Some(offence),
            ..self
        }
    }

    /// Pushes the call for main skill `main` onto the top pass of `passes` and runs it: the
    /// perform stages, then the offence, on the disabled path when the skill has `disable`. An
    /// offence error other than the budget's drops what offence wrote and is reported as
    /// `offence.error` on its `offence.skill_data` invocation.
    ///
    /// # Errors
    ///
    /// As [`Passes::run`] for the perform stages; [`CalcError::NoSkillCalc`] when the offence
    /// has no skill calc for `main`; [`CalcError::BudgetExceeded`].
    pub fn run(
        &self,
        passes: &mut Passes<'s>,
        main: &SkillRef,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let Self {
            perform,
            offence,
            options,
        } = *self;
        passes.run(
            |schedule, budget| perform.push(schedule, main, options, budget),
            budget,
        )?;
        match offence {
            Some(offence) => run_offence(passes, offence, main, budget),
            None => Ok(()),
        }
    }
}

fn run_offence<'s>(
    passes: &mut Passes<'s>,
    offence: OffenceStages<'s>,
    main: &SkillRef,
    budget: &mut RequestBudget,
) -> Result<(), CalcError> {
    let (_, env) = passes.top()?;
    let flags = &passes.envs().state(env)?.skill_calc(main)?.flags;
    let disabled = flags.contains("disable");
    let list = PassList::from(flags);
    let scope = Scope::in_perform(ActorRef::Player, main.clone());
    let mut first = None;
    let ran = passes.run(
        |schedule, budget| {
            let start = schedule.steps().len();
            if disabled {
                offence.push_disabled(schedule, &scope, budget)?;
            } else {
                offence.push(schedule, &scope, list, budget)?;
            }
            first = (schedule.steps().get(start)).and_then(|step| match step {
                Step::Run { id, .. } => Some(id.clone()),
                _ => None,
            });
            Ok(())
        },
        budget,
    );
    match (ran, first) {
        (Ok(()), _) => Ok(()),
        (Err(err @ CalcError::BudgetExceeded(_)), _) | (Err(err), None) => Err(err),
        (Err(err), Some(invocation)) => {
            let families: Vec<OutFamily> = (offence.in_order().iter())
                .flat_map(|stage| stage.writes().iter().copied())
                .collect();
            passes.fail(invocation, OFFENCE_ERROR, &err, &families, budget)
        }
    }
}
