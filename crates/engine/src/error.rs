//! The crate's error type.

use tc_core::budget::{BudgetExceeded, REQUEST_STAGE};

use crate::{ActorRef, StageId};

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
}
