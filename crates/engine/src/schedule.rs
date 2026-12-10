//! The explicit, ordered schedule of stage invocations and pass boundaries (ADR-0001 §5).

use std::fmt;
use std::num::NonZeroU32;

use tc_core::budget::{
    BudgetExceeded, BudgetedMap, BudgetedVec, Counter, REQUEST_STAGE, RequestBudget,
};

use crate::{
    ActorRef, CalcError, Hand, InvocationId, PassKind, ScheduleProblem, SkillId, SkillRef, Stage,
    StageCtx, StageId, State,
};

/// What an invocation runs for, apart from its stage and pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    /// The actor.
    pub actor: ActorRef,
    /// The skill, if any.
    pub skill: Option<SkillRef>,
    /// The hand, if any.
    pub hand: Option<Hand>,
}

impl Scope {
    /// `actor`, with no skill and no hand.
    #[must_use]
    pub const fn actor(actor: ActorRef) -> Self {
        Self {
            actor,
            skill: None,
            hand: None,
        }
    }
}

/// One step of a [`Schedule`].
pub enum Step<'s> {
    /// A pass of `kind` begins.
    PassBegin(PassKind),
    /// A stage runs.
    Run {
        /// The stage.
        stage: &'s dyn Stage,
        /// The invocation's id.
        id: InvocationId,
    },
    /// The open pass ends.
    PassEnd,
}

impl fmt::Debug for Step<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PassBegin(kind) => f.debug_tuple("PassBegin").field(kind).finish(),
            Self::Run { id, .. } => f.debug_tuple("Run").field(&format_args!("{id}")).finish(),
            Self::PassEnd => f.write_str("PassEnd"),
        }
    }
}

/// The fields an occurrence counts repeats of.
type Key = (StageId, ActorRef, Option<SkillId>, Option<Hand>, PassKind);

/// An ordered list of stage invocations inside explicit pass boundaries.
///
/// Steps run in the order they are pushed; nothing is sorted or derived. Each invocation's id is
/// fixed when it is pushed, with its occurrence counted among the earlier invocations of the same
/// key. Passes do not nest, and every invocation is inside one.
///
/// ```
/// use tc_core::budget::RequestBudget;
/// use tc_engine::{ActorRef, CalcError, InvocationId, OutFamily, PassKind, Schedule, Scope};
/// use tc_engine::{Stage, StageCtx, StageId, State};
/// use tc_moddb::Precision;
///
/// struct Noop;
///
/// impl Stage for Noop {
///     fn id(&self) -> StageId {
///         StageId::new("noop")
///     }
///     fn writes(&self) -> &'static [OutFamily] {
///         &[]
///     }
///     fn run(&self, _: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
///         Ok(())
///     }
/// }
///
/// let mut budget = RequestBudget::default();
/// let mut schedule = Schedule::new();
/// for _ in 0..2 {
///     schedule.begin_pass(PassKind::Main, &mut budget)?;
///     schedule.invoke(&Noop, Scope::actor(ActorRef::Player), &mut budget)?;
///     schedule.end_pass(&mut budget)?;
/// }
/// let ids: Vec<_> = schedule.invocations().map(ToString::to_string).collect();
/// assert_eq!(ids, ["noop|player|-|-|main|1", "noop|player|-|-|main|2"]);
///
/// let mut state = State::new(Precision::new(2)?);
/// state.add_actor(ActorRef::Player, &mut budget)?;
/// schedule.run(&mut state, &mut budget)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Default)]
pub struct Schedule<'s> {
    steps: BudgetedVec<Step<'s>>,
    open: Option<PassKind>,
    occurrences: BudgetedMap<Key, NonZeroU32>,
}

impl<'s> Schedule<'s> {
    /// An empty schedule.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Begins a pass of `kind`.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::NestedPass`] when a pass is open; [`CalcError::BudgetExceeded`].
    pub fn begin_pass(
        &mut self,
        kind: PassKind,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        if self.open.is_some() {
            return Err(problem(ScheduleProblem::NestedPass));
        }
        self.steps.push(Step::PassBegin(kind), budget)?;
        self.open = Some(kind);
        Ok(())
    }

    /// Ends the open pass.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::EndOutsidePass`] when no pass is open; [`CalcError::BudgetExceeded`].
    pub fn end_pass(&mut self, budget: &mut RequestBudget) -> Result<(), CalcError> {
        if self.open.is_none() {
            return Err(problem(ScheduleProblem::EndOutsidePass));
        }
        self.steps.push(Step::PassEnd, budget)?;
        self.open = None;
        Ok(())
    }

    /// Appends an invocation of `stage` for `scope` to the open pass.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::RunOutsidePass`] when no pass is open; [`CalcError::BudgetExceeded`].
    pub fn invoke(
        &mut self,
        stage: &'s dyn Stage,
        scope: Scope,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let Some(pass) = self.open else {
            return Err(problem(ScheduleProblem::RunOutsidePass));
        };
        let Scope { actor, skill, hand } = scope;
        let key = (
            stage.id(),
            actor,
            skill.as_ref().map(SkillRef::id).cloned(),
            hand,
            pass,
        );
        let occurrence = match self.occurrences.get(&key) {
            None => NonZeroU32::MIN,
            Some(seen) => seen.checked_add(1).ok_or(BudgetExceeded {
                stage: REQUEST_STAGE,
                counter: Counter::ScheduleSteps,
            })?,
        };
        self.occurrences.insert(key, occurrence, budget)?;
        let id = InvocationId {
            stage: stage.id(),
            actor,
            skill,
            hand,
            pass,
            occurrence,
        };
        Ok(self.steps.push(Step::Run { stage, id }, budget)?)
    }

    /// The steps, in the order they run.
    #[must_use]
    pub fn steps(&self) -> &[Step<'s>] {
        self.steps.as_slice()
    }

    /// The ids of the invocations, in the order they run.
    pub fn invocations(&self) -> impl Iterator<Item = &InvocationId> {
        self.steps.iter().filter_map(|step| match step {
            Step::Run { id, .. } => Some(id),
            Step::PassBegin(_) | Step::PassEnd => None,
        })
    }

    /// Runs every step in order on `state`. Charges every step to
    /// [`Counter::ScheduleSteps`] before the first one runs; the first error ends the run.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::UnclosedPass`] when a pass is open; [`CalcError::BudgetExceeded`]
    /// before any step runs when the steps exceed the budget; otherwise the first stage error.
    pub fn run(&self, state: &mut State, budget: &mut RequestBudget) -> Result<(), CalcError> {
        if self.open.is_some() {
            return Err(problem(ScheduleProblem::UnclosedPass));
        }
        budget.charge_iter(Counter::ScheduleSteps, self.steps.len())?;
        for step in &self.steps {
            if let Step::Run { stage, id } = step {
                let outer = budget.enter_stage(stage.id().name());
                let result = stage.run(&mut StageCtx::new(state, budget, *stage, id), id);
                budget.enter_stage(outer);
                result?;
            }
        }
        Ok(())
    }
}

fn problem(problem: ScheduleProblem) -> CalcError {
    CalcError::Schedule { problem }
}
