//! The `Stage` trait and the context a stage runs in (ADR-0001 §5).

use std::mem::size_of;

use tc_core::budget::{Counter, RequestBudget};
use tc_core::model::{Modifier, Tag, VarId};
use tc_moddb::{StoreId, World};

use crate::{ActorRef, CalcError, Diagnostic, DiagnosticKind, InvocationId, OutFamily, State};
use crate::{StageId, StatStore};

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
/// charged to the budget, so a stage meters only its own loops, with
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

    /// The state, to read.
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

    /// Runs one ModDb query on `actor`'s main ModDb, charging one mod evaluation first.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`]; [`CalcError::ModDb`] with
    /// the query's error.
    pub fn query<T>(
        &mut self,
        actor: ActorRef,
        query: impl FnOnce(&World, StoreId) -> Result<T, tc_moddb::Error>,
    ) -> Result<T, CalcError> {
        let store = self.state.mod_db(actor)?;
        self.budget.charge_iter(Counter::ModEvals, 1)?;
        self.in_stage(query(self.state.world(), store))
    }

    /// Appends `modifier` to `actor`'s main ModDb.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn add_mod(&mut self, actor: ActorRef, modifier: Modifier) -> Result<(), CalcError> {
        let store = self.state.mod_db(actor)?;
        let tags = modifier.tags.len().saturating_mul(size_of::<Tag>());
        self.budget
            .reserve_bytes(size_of::<Modifier>().saturating_add(tags))?;
        let added = self.state.world_mut().add_mod(store, modifier);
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
        self.budget.reserve_bytes(size_of::<(VarId, bool)>())?;
        let set = self.state.world_mut().set_condition(store, var, value);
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
        self.budget.reserve_bytes(size_of::<(VarId, f64)>())?;
        let set = self.state.world_mut().set_multiplier(store, var, value);
        self.in_stage(set)
    }

    /// Sets `actor`'s result `stat`.
    ///
    /// # Errors
    ///
    /// [`CalcError::UndeclaredWrite`] when the stage does not declare `stat`;
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_stat(
        &mut self,
        actor: ActorRef,
        stat: OutFamily,
        value: f64,
    ) -> Result<(), CalcError> {
        if !self.writes.contains(&stat) {
            return Err(CalcError::UndeclaredWrite {
                stage: self.stage,
                family: stat,
            });
        }
        let stats: &mut StatStore = self.state.stats_mut(actor)?;
        Ok(stats.set(stat, value, self.budget)?)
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
        result.map_err(|source| CalcError::ModDb {
            stage: Some(self.stage),
            source,
        })
    }
}
