//! One calculation's schedule, run in groups, with a stack of open passes
//! (docs/design/notes/0030-full-dps-passes.md §5.1).

use std::error::Error as _;

use tc_core::RequestBudget;
use tc_core::budget::BudgetedVec;

use crate::{
    ActorRef, CalcError, Capture, Diagnostic, DiagnosticKind, Envs, InvocationId, OutFamily,
    PassEnv, PassKind, Progress, Schedule, ScheduleProblem,
};

/// A finished run of a schedule: the schedule, the envs it ran on and its captures.
#[derive(Debug)]
pub struct ScheduleRun<'s> {
    /// The schedule, every step pushed.
    pub schedule: Schedule<'s>,
    /// The envs after the last step.
    pub envs: Envs,
    /// Each checkpoint step's capture, in step order.
    pub captures: BudgetedVec<Capture>,
}

/// The passes of one calculation, run in groups as they are pushed, capturing each checkpoint.
///
/// Passes do not nest in the schedule: a pass that runs inside another suspends it (ends it),
/// and the outer pass resumes (begins again on its env) once the inner one closes. Occurrences
/// count per pass kind across the whole calculation, so a resumed pass continues its counts.
#[derive(Debug)]
pub struct Passes<'s> {
    schedule: Schedule<'s>,
    envs: Envs,
    progress: Progress,
    stack: Vec<(PassKind, PassEnv)>,
}

impl<'s> Passes<'s> {
    /// No pass yet, on `envs`.
    #[must_use]
    pub fn new(envs: Envs) -> Self {
        Self {
            schedule: Schedule::new(),
            envs,
            progress: Progress::capturing(),
            stack: Vec::new(),
        }
    }

    /// The envs, as the steps run so far left them.
    #[must_use]
    pub fn envs(&self) -> &Envs {
        &self.envs
    }

    /// The envs, to add an env before a pass opens on it.
    pub fn envs_mut(&mut self) -> &mut Envs {
        &mut self.envs
    }

    /// The kind and env of the top pass.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::NoSuspendedPass`] when no pass is open.
    pub fn top(&self) -> Result<(PassKind, PassEnv), CalcError> {
        (self.stack.last().copied()).ok_or(problem(ScheduleProblem::NoSuspendedPass))
    }

    /// Opens a pass of `kind` on `env` above the suspended top pass, if any, and runs the steps
    /// `push` appends.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::NestedPass`] when the top pass is not suspended; otherwise as
    /// [`run`](Self::run).
    pub fn open(
        &mut self,
        kind: PassKind,
        env: PassEnv,
        push: impl FnOnce(&mut Schedule<'s>, &mut RequestBudget) -> Result<(), CalcError>,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        self.schedule.begin_pass(kind, env, budget)?;
        self.stack.push((kind, env));
        self.run(push, budget)
    }

    /// Runs the steps `push` appends to the top pass.
    ///
    /// # Errors
    ///
    /// As `push` and [`Schedule::run_pending`].
    pub fn run(
        &mut self,
        push: impl FnOnce(&mut Schedule<'s>, &mut RequestBudget) -> Result<(), CalcError>,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        push(&mut self.schedule, budget)?;
        (self.schedule).run_pending(&mut self.progress, &mut self.envs, budget)
    }

    /// Ends the top pass so that another can open; [`resume`](Self::resume) begins it again.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::EndOutsidePass`] when no pass runs; [`CalcError::BudgetExceeded`].
    pub fn suspend(&mut self, budget: &mut RequestBudget) -> Result<(), CalcError> {
        self.schedule.end_pass(budget)
    }

    /// Begins the suspended top pass again, of its kind on its env.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::NoSuspendedPass`] when no pass is open;
    /// [`ScheduleProblem::NestedPass`] when the top pass runs; [`CalcError::BudgetExceeded`].
    pub fn resume(&mut self, budget: &mut RequestBudget) -> Result<(), CalcError> {
        let (kind, env) = self.top()?;
        self.schedule.begin_pass(kind, env, budget)
    }

    /// Ends the top pass and drops it from the stack; the pass below, if any, stays suspended.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::EndOutsidePass`] when no pass runs; [`CalcError::BudgetExceeded`].
    pub fn close(&mut self, budget: &mut RequestBudget) -> Result<(), CalcError> {
        self.suspend(budget)?;
        self.stack.pop();
        Ok(())
    }

    /// Drops the player's values of `families` in the top pass's env and reports `err`, with
    /// its sources, there as `invocation`'s [`DiagnosticKind::Failed`] `mechanic`.
    ///
    /// # Errors
    ///
    /// As [`top`](Self::top); [`ScheduleProblem::MissingEnv`] when the envs lack its env;
    /// [`CalcError::BudgetExceeded`].
    pub fn fail(
        &mut self,
        invocation: InvocationId,
        mechanic: &'static str,
        err: &CalcError,
        families: &[OutFamily],
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let mut message = err.to_string();
        let mut source = err.source();
        while let Some(cause) = source {
            message.push_str(": ");
            message.push_str(&cause.to_string());
            source = cause.source();
        }
        let kind = DiagnosticKind::Failed {
            mechanic,
            message: message.into(),
        };
        budget.reserve_bytes(kind.heap_bytes())?;
        let (_, env) = self.top()?;
        let state = self.envs.state_mut(env)?;
        state.stats_mut(ActorRef::Player)?.drop_families(families);
        state.report(Diagnostic { invocation, kind }, budget)
    }

    /// The finished run, once every pass closed.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::UnclosedPass`] when a pass is open; otherwise as
    /// [`Schedule::run_pending`].
    pub fn finish(mut self, budget: &mut RequestBudget) -> Result<ScheduleRun<'s>, CalcError> {
        if !self.stack.is_empty() {
            return Err(problem(ScheduleProblem::UnclosedPass));
        }
        (self.schedule).run_pending(&mut self.progress, &mut self.envs, budget)?;
        Ok(ScheduleRun {
            schedule: self.schedule,
            envs: self.envs,
            captures: self.progress.into_captures(),
        })
    }
}

fn problem(problem: ScheduleProblem) -> CalcError {
    CalcError::Schedule { problem }
}

#[cfg(test)]
mod tests {
    use tc_moddb::Precision;

    use super::*;
    use crate::{
        ActorRef, InvocationId, OutFamily, OutStat, Scope, Stage, StageCtx, StageId, State, Step,
    };

    /// Counts its runs in the player's `Str` of the env it runs on.
    struct Count;

    impl Stage for Count {
        fn id(&self) -> StageId {
            StageId::new("count")
        }

        fn writes(&self) -> &'static [OutFamily] {
            &[OutFamily::Attributes]
        }

        fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
            let runs = ctx.state().stats(ActorRef::Player)?.get(OutStat::Str);
            ctx.set_stat(ActorRef::Player, OutStat::Str, runs.unwrap_or(0.0) + 1.0)
        }
    }

    fn state(budget: &mut RequestBudget) -> State {
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, budget).unwrap();
        state
    }

    fn count<'s>(schedule: &mut Schedule<'s>, budget: &mut RequestBudget) -> Result<(), CalcError> {
        schedule.invoke(&Count, Scope::actor(ActorRef::Player), budget)
    }

    fn runs(envs: &Envs, env: PassEnv) -> Option<f64> {
        envs.get(env)
            .unwrap()
            .stats(ActorRef::Player)
            .unwrap()
            .get(OutStat::Str)
    }

    fn problem_of(result: Result<impl std::fmt::Debug, CalcError>) -> ScheduleProblem {
        match result {
            Err(CalcError::Schedule { problem }) => problem,
            other => panic!("expected a schedule problem, got {other:?}"),
        }
    }

    #[test]
    fn passes_resume_a_pass_suspended_two_levels_deep_and_both_outer_passes_continue_their_counts()
    {
        let budget = &mut RequestBudget::default();
        let mut envs = Envs::new(state(budget));
        envs.set_full_dps(state(budget));
        let skill = envs.add_skill(state(budget), budget).unwrap();
        assert_eq!(skill, PassEnv::Skill(0));
        let mut passes = Passes::new(envs);
        passes
            .open(PassKind::Main, PassEnv::Main, count, budget)
            .unwrap();
        passes.suspend(budget).unwrap();
        (passes.open(PassKind::FullDps, PassEnv::FullDps, count, budget)).unwrap();
        passes.suspend(budget).unwrap();
        passes.open(PassKind::Skill, skill, count, budget).unwrap();
        passes.close(budget).unwrap();
        passes.resume(budget).unwrap();
        passes.run(count, budget).unwrap();
        passes.close(budget).unwrap();
        passes.resume(budget).unwrap();
        passes.run(count, budget).unwrap();
        passes.close(budget).unwrap();
        let run = passes.finish(budget).unwrap();

        let begins: Vec<_> = (run.schedule.steps().iter())
            .filter_map(|step| match step {
                Step::PassBegin { kind, env } => Some((*kind, *env)),
                _ => None,
            })
            .collect();
        assert_eq!(
            begins,
            [
                (PassKind::Main, PassEnv::Main),
                (PassKind::FullDps, PassEnv::FullDps),
                (PassKind::Skill, skill),
                (PassKind::FullDps, PassEnv::FullDps),
                (PassKind::Main, PassEnv::Main),
            ]
        );
        let ids: Vec<_> = run
            .schedule
            .invocations()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            ids,
            [
                "count|player|-|-|main|1",
                "count|player|-|-|fulldps|1",
                "count|player|-|-|skill|1",
                "count|player|-|-|fulldps|2",
                "count|player|-|-|main|2",
            ]
        );
        assert_eq!(runs(&run.envs, PassEnv::Main), Some(2.0));
        assert_eq!(runs(&run.envs, PassEnv::FullDps), Some(2.0));
        assert_eq!(runs(&run.envs, skill), Some(1.0));
    }

    #[test]
    fn passes_open_while_the_top_pass_runs_is_a_nested_pass() {
        let budget = &mut RequestBudget::default();
        let mut passes = Passes::new(Envs::new(state(budget)));
        passes
            .open(PassKind::Main, PassEnv::Main, count, budget)
            .unwrap();
        let nested = passes.open(PassKind::Skill, PassEnv::Main, count, budget);
        assert_eq!(problem_of(nested), ScheduleProblem::NestedPass);
    }

    #[test]
    fn passes_resume_with_no_open_pass_is_no_suspended_pass() {
        let budget = &mut RequestBudget::default();
        let mut passes = Passes::new(Envs::new(state(budget)));
        passes
            .open(PassKind::Main, PassEnv::Main, count, budget)
            .unwrap();
        passes.close(budget).unwrap();
        let resumed = passes.resume(budget);
        assert_eq!(problem_of(resumed), ScheduleProblem::NoSuspendedPass);
    }

    #[test]
    fn passes_finish_with_a_suspended_pass_is_an_unclosed_pass() {
        let budget = &mut RequestBudget::default();
        let mut passes = Passes::new(Envs::new(state(budget)));
        passes
            .open(PassKind::Main, PassEnv::Main, count, budget)
            .unwrap();
        passes.suspend(budget).unwrap();
        assert_eq!(
            problem_of(passes.finish(budget)),
            ScheduleProblem::UnclosedPass
        );
    }

    #[test]
    fn passes_open_on_an_env_the_envs_lack_is_a_missing_env() {
        let budget = &mut RequestBudget::default();
        let mut passes = Passes::new(Envs::new(state(budget)));
        let missing = passes.open(PassKind::FullDps, PassEnv::FullDps, count, budget);
        assert_eq!(problem_of(missing), ScheduleProblem::MissingEnv);
    }
}
