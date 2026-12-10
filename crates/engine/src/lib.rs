//! The explicit `Schedule`, stages, state stores, `StatStore`, projection and checkpoint
//! instances.
//!
//! Does no I/O, uses no time or randomness, and must not depend on `tc-modparser`.
//!
//! A calculation is a [`State`] (a ModDb per actor in one `tc_moddb::World`, with conditions,
//! multipliers and links, plus skills, a [`StatStore`] per actor and diagnostics), a
//! [`Schedule`] of stage invocations written out in order, and the request's
//! [`RequestBudget`](tc_core::RequestBudget). Every invocation has a scoped [`InvocationId`],
//! which displays as a trace instance key (docs/design/notes/0002-engine-core.md §4).

#![deny(clippy::indexing_slicing)]

mod diagnostics;
mod error;
mod ids;
mod schedule;
mod stage;
mod state;
mod stats;

pub use diagnostics::{Diagnostic, DiagnosticKind};
pub use error::{CalcError, ScheduleProblem};
pub use ids::{ActorRef, Hand, InvocationId, PassKind, SkillId, SkillRef, StageId};
pub use schedule::{Schedule, Scope, Step};
pub use stage::{Stage, StageCtx};
pub use state::{SkillState, State};
pub use stats::{OutFamily, StatStore};
