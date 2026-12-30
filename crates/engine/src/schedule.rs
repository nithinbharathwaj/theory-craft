//! The explicit, ordered schedule of stage invocations, checkpoints and pass boundaries
//! (ADR-0001 §5).

use std::fmt;
use std::num::NonZeroU32;

use tc_core::budget::{
    BudgetExceeded, BudgetedMap, BudgetedVec, Counter, REQUEST_STAGE, RequestBudget,
};

use crate::{
    ActorRef, CalcError, Capture, CheckpointId, CheckpointInstance, Hand, InvocationId, PassEnv,
    PassKind, ScheduleProblem, SkillId, SkillRef, Stage, StageCtx, StageId, State,
};

/// What an invocation or checkpoint runs for, apart from its point and pass.
///
/// The skill is the one PoB's trace records for the call: the skill it was passed, else its
/// actor's main skill, else, for `calcs.perform`, the player's main skill. Setup, which runs in
/// `initEnv`, has none.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Scope {
    /// The actor.
    pub actor: ActorRef,
    /// The skill, if any.
    pub skill: Option<SkillRef>,
    /// The hand, if any.
    pub hand: Option<Hand>,
}

impl Scope {
    /// `actor`, with no skill and no hand, as setup runs.
    #[must_use]
    pub const fn actor(actor: ActorRef) -> Self {
        Self {
            actor,
            skill: None,
            hand: None,
        }
    }

    /// `actor` inside a perform call whose recorded skill is `main`, with no hand.
    #[must_use]
    pub fn in_perform(actor: ActorRef, main: SkillRef) -> Self {
        Self {
            actor,
            skill: Some(main),
            hand: None,
        }
    }

    /// This scope for `hand`.
    #[must_use]
    pub fn with_hand(self, hand: Hand) -> Self {
        Self {
            hand: Some(hand),
            ..self
        }
    }
}

/// One step of a [`Schedule`].
#[non_exhaustive]
pub enum Step<'s> {
    /// A pass of `kind` begins on `env`.
    PassBegin {
        /// The pass's kind.
        kind: PassKind,
        /// The env it runs on.
        env: PassEnv,
    },
    /// A stage runs.
    Run {
        /// The stage.
        stage: &'s dyn Stage,
        /// The invocation's id.
        id: InvocationId,
    },
    /// A checkpoint is captured.
    Checkpoint {
        /// The capture's instance.
        instance: CheckpointInstance,
    },
    /// The open pass ends.
    PassEnd,
}

impl fmt::Debug for Step<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PassBegin { kind, env } => f
                .debug_struct("PassBegin")
                .field("kind", kind)
                .field("env", env)
                .finish(),
            Self::Run { id, .. } => f.debug_tuple("Run").field(&format_args!("{id}")).finish(),
            Self::Checkpoint { instance } => f
                .debug_tuple("Checkpoint")
                .field(&format_args!("{instance}"))
                .finish(),
            Self::PassEnd => f.write_str("PassEnd"),
        }
    }
}

/// The envs a schedule runs on, one [`State`] each.
#[derive(Debug)]
pub struct Envs {
    main: State,
    full_dps: Option<State>,
    skill: BudgetedVec<State>,
}

impl Envs {
    /// The envs whose main env is `main`, with no other env.
    #[must_use]
    pub fn new(main: State) -> Self {
        Self {
            main,
            full_dps: None,
            skill: BudgetedVec::new(),
        }
    }

    /// The state of the main env.
    #[must_use]
    pub fn main(&self) -> &State {
        &self.main
    }

    /// The state of `env`, if the envs have it.
    #[must_use]
    pub fn get(&self, env: PassEnv) -> Option<&State> {
        match env {
            PassEnv::Main => Some(&self.main),
            PassEnv::FullDps => self.full_dps.as_ref(),
            PassEnv::Skill(n) => self.skill.as_slice().get(usize::from(n)),
        }
    }

    /// Makes `state` the Full DPS env, replacing any earlier one.
    pub fn set_full_dps(&mut self, state: State) {
        self.full_dps = Some(state);
    }

    /// Adds `state` as the next `skill` pass env, and returns that env.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`], also when the envs have `u16::MAX + 1` `skill` envs.
    pub fn add_skill(
        &mut self,
        state: State,
        budget: &mut RequestBudget,
    ) -> Result<PassEnv, CalcError> {
        let n = u16::try_from(self.skill.len()).map_err(|_| BudgetExceeded {
            stage: REQUEST_STAGE,
            counter: Counter::ScheduleSteps,
        })?;
        self.skill.push(state, budget)?;
        Ok(PassEnv::Skill(n))
    }

    pub(crate) fn state(&self, env: PassEnv) -> Result<&State, CalcError> {
        self.get(env).ok_or(problem(ScheduleProblem::MissingEnv))
    }

    pub(crate) fn state_mut(&mut self, env: PassEnv) -> Result<&mut State, CalcError> {
        let state = match env {
            PassEnv::Main => Some(&mut self.main),
            PassEnv::FullDps => self.full_dps.as_mut(),
            PassEnv::Skill(n) => self.skill.iter_mut().nth(usize::from(n)),
        };
        state.ok_or(problem(ScheduleProblem::MissingEnv))
    }
}

/// The fields an occurrence counts repeats of, after the point.
type Key<P> = (P, ActorRef, Option<SkillId>, Option<Hand>, PassKind);

/// An ordered list of stage invocations inside explicit pass boundaries.
///
/// Steps run in the order they are pushed; nothing is sorted or derived. Each invocation's id and
/// each checkpoint's instance is fixed when it is pushed, with its occurrence counted among the
/// earlier steps of the same kind and key. Passes do not nest, and every invocation and
/// checkpoint is inside one.
///
/// Occurrences count within one calculation, as PoB's trace counts them within one fixture run,
/// so a request builds one schedule.
///
/// ```
/// use tc_core::budget::RequestBudget;
/// use tc_engine::{ActorRef, CalcError, Envs, InvocationId, OutFamily, PassEnv, PassKind};
/// use tc_engine::{Schedule, Scope, Stage, StageCtx, StageId, State};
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
///     schedule.begin_pass(PassKind::Main, PassEnv::Main, &mut budget)?;
///     schedule.invoke(&Noop, Scope::actor(ActorRef::Player), &mut budget)?;
///     schedule.end_pass(&mut budget)?;
/// }
/// let ids: Vec<_> = schedule.invocations().map(ToString::to_string).collect();
/// assert_eq!(ids, ["noop|player|-|-|main|1", "noop|player|-|-|main|2"]);
///
/// let mut state = State::new(Precision::new(2)?);
/// state.add_actor(ActorRef::Player, &mut budget)?;
/// schedule.run(&mut Envs::new(state), &mut budget)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Default)]
pub struct Schedule<'s> {
    steps: BudgetedVec<Step<'s>>,
    open: Option<(PassKind, PassEnv)>,
    runs: BudgetedMap<Key<StageId>, NonZeroU32>,
    checkpoints: BudgetedMap<Key<CheckpointId>, NonZeroU32>,
}

impl<'s> Schedule<'s> {
    /// An empty schedule.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Begins a pass of `kind` on `env`.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::NestedPass`] when a pass is open; [`CalcError::BudgetExceeded`].
    pub fn begin_pass(
        &mut self,
        kind: PassKind,
        env: PassEnv,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        if self.open.is_some() {
            return Err(problem(ScheduleProblem::NestedPass));
        }
        self.steps.push(Step::PassBegin { kind, env }, budget)?;
        self.open = Some((kind, env));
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
    /// [`ScheduleProblem::RunOutsidePass`] when no pass is open; [`CalcError::BudgetExceeded`],
    /// which appends and counts nothing.
    pub fn invoke(
        &mut self,
        stage: &'s dyn Stage,
        scope: Scope,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let pass = self.open_pass()?;
        self.steps.reserve(1, budget)?;
        let occurrence = count(&mut self.runs, stage.id(), &scope, pass, budget)?;
        let Scope { actor, skill, hand } = scope;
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

    /// Appends a capture of `checkpoint` for `scope` to the open pass.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::RunOutsidePass`] when no pass is open; [`CalcError::BudgetExceeded`],
    /// which appends and counts nothing.
    pub fn checkpoint(
        &mut self,
        checkpoint: CheckpointId,
        scope: Scope,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let pass = self.open_pass()?;
        self.steps.reserve(1, budget)?;
        let occurrence = count(&mut self.checkpoints, checkpoint, &scope, pass, budget)?;
        let Scope { actor, skill, hand } = scope;
        let instance = CheckpointInstance {
            checkpoint,
            actor,
            skill,
            hand,
            pass,
            occurrence,
        };
        Ok(self.steps.push(Step::Checkpoint { instance }, budget)?)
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
            Step::PassBegin { .. } | Step::Checkpoint { .. } | Step::PassEnd => None,
        })
    }

    /// The instances of the checkpoints, in the order they are captured.
    pub fn checkpoints(&self) -> impl Iterator<Item = &CheckpointInstance> {
        self.steps.iter().filter_map(|step| match step {
            Step::Checkpoint { instance } => Some(instance),
            Step::PassBegin { .. } | Step::Run { .. } | Step::PassEnd => None,
        })
    }

    /// Runs every step in order, each pass on its env in `envs`. Charges every step to
    /// [`Counter::ScheduleSteps`] before the first one runs; the first error ends the run.
    /// Checkpoints capture nothing; [`run_captured`](Self::run_captured) captures them.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::UnclosedPass`] when a pass is open; [`CalcError::BudgetExceeded`]
    /// before any step runs when the steps exceed the budget; [`CalcError::UnknownSkill`] when a
    /// step's skill is not in its env; otherwise the first stage error.
    pub fn run(&self, envs: &mut Envs, budget: &mut RequestBudget) -> Result<(), CalcError> {
        self.closed()?;
        self.run_pending(&mut Progress::new(), envs, budget)
    }

    /// Runs every step as [`run`](Self::run) does, and captures each checkpoint step: its
    /// instance and its actor's output at that step, in step order.
    ///
    /// # Errors
    ///
    /// As [`run`](Self::run); [`CalcError::BudgetExceeded`] also when an output or its capture
    /// exceeds the budget; [`CalcError::UnknownActor`] when a checkpoint's actor is not in its
    /// env.
    pub fn run_captured(
        &self,
        envs: &mut Envs,
        budget: &mut RequestBudget,
    ) -> Result<BudgetedVec<Capture>, CalcError> {
        self.closed()?;
        let mut progress = Progress::capturing();
        self.run_pending(&mut progress, envs, budget)?;
        Ok(progress.into_captures())
    }

    /// Runs the steps pushed since `progress` last ran, which may leave a pass open.
    ///
    /// # Errors
    ///
    /// As [`run_captured`](Self::run_captured), except that an open pass is no error.
    pub fn run_pending(
        &self,
        progress: &mut Progress,
        envs: &mut Envs,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let pending = self.steps.as_slice().get(progress.ran..).unwrap_or(&[]);
        budget.charge_iter(Counter::ScheduleSteps, pending.len())?;
        progress.ran = self.steps.len();
        for step in pending {
            match step {
                Step::PassBegin { env, .. } => progress.env = *env,
                Step::Run { stage, id } => {
                    let state = envs.state_mut(progress.env)?;
                    in_state(state, id.skill.as_ref())?;
                    let outer = budget.enter_stage(stage.id().name());
                    let result = stage.run(&mut StageCtx::new(state, budget, *stage, id), id);
                    budget.enter_stage(outer);
                    result?;
                }
                Step::Checkpoint { instance } => {
                    let state = envs.state(progress.env)?;
                    in_state(state, instance.skill.as_ref())?;
                    progress.captures.capture(instance, state, budget)?;
                }
                Step::PassEnd => {}
            }
        }
        Ok(())
    }

    fn closed(&self) -> Result<(), CalcError> {
        match self.open {
            Some(_) => Err(problem(ScheduleProblem::UnclosedPass)),
            None => Ok(()),
        }
    }

    fn open_pass(&self) -> Result<PassKind, CalcError> {
        let (pass, _) = self.open.ok_or(problem(ScheduleProblem::RunOutsidePass))?;
        Ok(pass)
    }
}

/// How far [`Schedule::run_pending`] has run a schedule, and what it captured.
#[derive(Debug)]
pub struct Progress {
    ran: usize,
    env: PassEnv,
    captures: Captures,
}

impl Progress {
    /// A run that has run nothing and captures nothing.
    #[must_use]
    pub const fn new() -> Self {
        Self::with(Captures::Skip)
    }

    /// A run that has run nothing and captures each checkpoint step as
    /// [`Schedule::run_captured`] does.
    #[must_use]
    pub const fn capturing() -> Self {
        Self::with(Captures::Keep(BudgetedVec::new()))
    }

    /// The captures, in step order; none when it does not capture.
    #[must_use]
    pub fn into_captures(self) -> BudgetedVec<Capture> {
        match self.captures {
            Captures::Skip => BudgetedVec::new(),
            Captures::Keep(captures) => captures,
        }
    }

    const fn with(captures: Captures) -> Self {
        Self {
            ran: 0,
            env: PassEnv::Main,
            captures,
        }
    }
}

impl Default for Progress {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug)]
enum Captures {
    Skip,
    Keep(BudgetedVec<Capture>),
}

impl Captures {
    fn capture(
        &mut self,
        instance: &CheckpointInstance,
        state: &State,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        match self {
            Self::Skip => Ok(()),
            Self::Keep(captures) => {
                let output = state.stats(instance.actor)?.project(budget)?;
                let instance = instance.clone();
                Ok(captures.push(Capture { instance, output }, budget)?)
            }
        }
    }
}

/// Counts one more step of `point` for `scope` in `pass`, and returns its occurrence.
fn count<P: Copy + Ord>(
    seen: &mut BudgetedMap<Key<P>, NonZeroU32>,
    point: P,
    scope: &Scope,
    pass: PassKind,
    budget: &mut RequestBudget,
) -> Result<NonZeroU32, CalcError> {
    let skill = scope.skill.as_ref().map(SkillRef::id).cloned();
    let key = (point, scope.actor, skill, scope.hand, pass);
    let occurrence = match seen.get(&key) {
        None => NonZeroU32::MIN,
        Some(seen) => seen.checked_add(1).ok_or(BudgetExceeded {
            stage: REQUEST_STAGE,
            counter: Counter::ScheduleSteps,
        })?,
    };
    seen.insert(key, occurrence, budget)?;
    Ok(occurrence)
}

/// Checks that `skill`, if any, is a skill of `state`.
fn in_state(state: &State, skill: Option<&SkillRef>) -> Result<(), CalcError> {
    skill.map_or(Ok(()), |skill| state.skill(skill).map(drop))
}

fn problem(problem: ScheduleProblem) -> CalcError {
    CalcError::Schedule { problem }
}
