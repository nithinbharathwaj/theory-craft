//! The crate's error type.

use tc_core::budget::{BudgetExceeded, REQUEST_STAGE};
use tc_core::stats::ValueKind;

use crate::{ActorRef, OutFamily, StageId};

/// Why a calculation stopped.
///
/// No variant carries input text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CalcError {
    /// The request ran out of budget.
    #[error(transparent)]
    BudgetExceeded(#[from] BudgetExceeded),
    /// A mod store operation failed.
    #[error("mod store operation in {}", stage.map_or(REQUEST_STAGE, StageId::name))]
    ModDb {
        /// The stage that made it, or `None` outside every stage.
        stage: Option<StageId>,
        /// What the store reported.
        #[source]
        source: tc_moddb::Error,
    },
    /// A stage wrote a stat whose family it does not declare in [`Stage::writes`](crate::Stage::writes).
    #[error("stage {stage} wrote {family}, which it does not declare")]
    UndeclaredWrite {
        /// The stage.
        stage: StageId,
        /// The undeclared family.
        family: OutFamily,
    },
    /// A stage wrote a stat as a value of another Lua type than the stat's.
    #[error("stage {stage} wrote {stat} as another Lua type than {expected:?}")]
    WrongKind {
        /// The stage.
        stage: StageId,
        /// PoB's key of the stat.
        stat: &'static str,
        /// The stat's Lua type.
        expected: ValueKind,
    },
    /// Projecting results to PoB's output table failed, other than by running out of budget.
    #[error("output projection")]
    Projection(#[source] tc_core::Error),
    /// The actor has not been added to the state.
    #[error("actor {} is not in the state", actor.name())]
    UnknownActor {
        /// The missing actor.
        actor: ActorRef,
    },
    /// The actor was added to the state twice.
    #[error("actor {} is already in the state", actor.name())]
    DuplicateActor {
        /// The repeated actor.
        actor: ActorRef,
    },
    /// The skill ref belongs to another state.
    #[error("skill is not in the state")]
    UnknownSkill,
    /// The skill id cannot be an instance key field.
    #[error("skill id is not a valid instance key field")]
    InvalidSkillId,
    /// The schedule's pass steps are out of order.
    #[error("schedule: {problem}")]
    Schedule {
        /// What is out of order.
        problem: ScheduleProblem,
    },
}

/// Why a [`Schedule`](crate::Schedule) rejects a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ScheduleProblem {
    /// A stage invocation outside every pass.
    #[error("a stage runs outside a pass")]
    RunOutsidePass,
    /// A pass begins inside another pass.
    #[error("a pass begins inside another pass")]
    NestedPass,
    /// A pass ends that has not begun.
    #[error("a pass ends that has not begun")]
    EndOutsidePass,
    /// The schedule runs with a pass still open.
    #[error("a pass is still open")]
    UnclosedPass,
}
