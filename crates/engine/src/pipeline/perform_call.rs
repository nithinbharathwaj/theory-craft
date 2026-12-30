//! One `calcs.perform` call for a main skill on the top pass
//! (docs/design/notes/0030-full-dps-passes.md §5.1).

// Behaviour reference: Modules/CalcPerform.lua calcs.perform § skipEHP (line 3808) @ 60e8e7c4

use tc_core::RequestBudget;

use super::Passes;
use crate::perform::{PerformOptions, PerformStages};
use crate::{CalcError, SkillRef};

/// The steps of one perform call: the perform stages for the player, as `options` say.
#[derive(Clone, Copy, Debug)]
pub struct PerformCall<'s> {
    perform: PerformStages<'s>,
    options: PerformOptions,
}

impl<'s> PerformCall<'s> {
    /// A call of `perform` with `options`.
    #[must_use]
    pub const fn new(perform: PerformStages<'s>, options: PerformOptions) -> Self {
        Self { perform, options }
    }

    /// Pushes the call for main skill `main` onto the top pass of `passes` and runs it.
    ///
    /// # Errors
    ///
    /// As [`Passes::run`].
    pub fn run(
        &self,
        passes: &mut Passes<'s>,
        main: &SkillRef,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let Self { perform, options } = *self;
        passes.run(
            |schedule, budget| perform.push(schedule, main, options, budget),
            budget,
        )
    }
}
