//! The `Stage` trait and the context a stage runs in (ADR-0001 §5).

use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_core::model::{Modifier, VarId};
use tc_moddb::World;

use crate::StageId;
use tc_core::stats::{OutFamily, OutStat, ValueKind};

use crate::{ActorRef, CalcError, Diagnostic, DiagnosticKind, InvocationId, State};

/// One step of the calculation, run by the schedule for each of its invocations.
///
/// A stage reads and writes state only through its [`StageCtx`], and never calls another stage.
pub trait Stage: Send + Sync {
    /// The stage's id.
    fn id(&self) -> StageId;

    /// The output families the stage writes. A write to any other family fails with
    /// [`CalcError::UndeclaredWrite`].
    fn writes(&self) -> &'static [OutFamily];

    /// Runs one invocation of the stage.
    ///
    /// # Errors
    ///
    /// Whatever stops the calculation: an exhausted budget, a failed store operation, an
    /// undeclared write.
    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError>;
}

/// What one stage invocation may read and change.
///
/// Every change goes through a method that reserves its memory first, and every ModDb query is
/// charged per mod it scans, so a stage meters only its own loops, with
/// [`charge_iter`](Self::charge_iter).
#[derive(Debug)]
pub struct StageCtx<'a> {
    state: &'a mut State,
    budget: &'a mut RequestBudget,
    stage: StageId,
    writes: &'static [OutFamily],
    invocation: &'a InvocationId,
}

impl<'a> StageCtx<'a> {
    /// The context for running `invocation` of `stage`.
    pub fn new(
        state: &'a mut State,
        budget: &'a mut RequestBudget,
        stage: &dyn Stage,
        invocation: &'a InvocationId,
    ) -> Self {
        Self {
            state,
            budget,
            stage: stage.id(),
            writes: stage.writes(),
            invocation,
        }
    }

    /// The state, to read. It does not hand out the world: queries go through
    /// [`query`](Self::query).
    #[must_use]
    pub fn state(&self) -> &State {
        self.state
    }

    /// Charges `n` iterations, before a loop of `n` steps over input-dependent data.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn charge_iter(&mut self, n: usize) -> Result<(), CalcError> {
        Ok(self.budget.charge_iter(Counter::Iterations, n)?)
    }

    /// Runs ModDb queries on any store of the state, such as an actor's
    /// [`mod_db`](State::mod_db) or a skill's [`mod_list`](crate::SkillState::mod_list). Each
    /// query takes the budget it is handed and charges every mod it scans.
    ///
    /// That budget is a meter scoped to the call: it holds only what is left of the request's
    /// `ModEvals`, names this stage, and has nothing of any other counter, so a query can spend
    /// mod evaluations and nothing else. What it spent is then charged to the request.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::ModDb`] with any other query error.
    pub fn query<T>(
        &mut self,
        query: impl FnOnce(&World, &mut RequestBudget) -> Result<T, tc_moddb::Error>,
    ) -> Result<T, CalcError> {
        let evals = self.budget.remaining(Counter::ModEvals);
        let none = [Counter::ScheduleSteps, Counter::Iterations, Counter::Memory];
        let limits = none
            .into_iter()
            .fold(BudgetLimits::default(), |limits, counter| {
                limits.with(counter, 0)
            })
            .with(Counter::ModEvals, evals);
        let mut meter = RequestBudget::new(limits);
        meter.enter_stage(self.budget.stage());
        let result = query(self.state.world(), &mut meter);
        let used = usize::try_from(meter.used(Counter::ModEvals)).unwrap_or(usize::MAX);
        self.budget.charge_iter(Counter::ModEvals, used)?;
        self.in_stage(result)
    }

    /// Appends `modifier` to `actor`'s main ModDb, reserving its own heap
    /// ([`Modifier::heap_bytes`]) and its slot first.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn add_mod(&mut self, actor: ActorRef, modifier: Modifier) -> Result<(), CalcError> {
        let store = self.state.mod_db(actor)?;
        self.budget.reserve_bytes(modifier.heap_bytes())?;
        let added = self.state.world_mut().add_mod(store, modifier, self.budget);
        self.in_stage(added)
    }

    /// Sets condition `var` of `actor`.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_condition(
        &mut self,
        actor: ActorRef,
        var: VarId,
        value: bool,
    ) -> Result<(), CalcError> {
        let store = self.state.mod_db(actor)?;
        let set = self
            .state
            .world_mut()
            .set_condition(store, var, value, self.budget);
        self.in_stage(set)
    }

    /// Sets multiplier `var` of `actor`.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_multiplier(
        &mut self,
        actor: ActorRef,
        var: VarId,
        value: f64,
    ) -> Result<(), CalcError> {
        let store = self.state.mod_db(actor)?;
        let set = self
            .state
            .world_mut()
            .set_multiplier(store, var, value, self.budget);
        self.in_stage(set)
    }

    /// Sets `actor`'s result `stat`, and the output `GetStat` tags read.
    ///
    /// # Errors
    ///
    /// [`CalcError::UndeclaredWrite`] when the stage does not declare `stat`'s family;
    /// [`CalcError::NotANumber`] when `stat` is a flag;
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_stat(
        &mut self,
        actor: ActorRef,
        stat: OutStat,
        value: f64,
    ) -> Result<(), CalcError> {
        if !self.writes.contains(&stat.family()) {
            return Err(CalcError::UndeclaredWrite {
                stage: self.stage,
                family: stat.family(),
            });
        }
        if stat.kind() != ValueKind::Number {
            return Err(CalcError::NotANumber {
                stage: self.stage,
                stat,
            });
        }
        self.state.set_stat(actor, stat, value, self.budget)
    }

    /// Reports a problem for this invocation; the calculation goes on.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn diagnose(&mut self, kind: DiagnosticKind) -> Result<(), CalcError> {
        let diagnostic = Diagnostic {
            invocation: self.invocation.clone(),
            kind,
        };
        self.state.report(diagnostic, self.budget)
    }

    fn in_stage<T>(&self, result: Result<T, tc_moddb::Error>) -> Result<T, CalcError> {
        result.map_err(|source| match source {
            tc_moddb::Error::BudgetExceeded(exceeded) => CalcError::BudgetExceeded(exceeded),
            source => CalcError::ModDb {
                stage: Some(self.stage),
                source,
            },
        })
    }
}
