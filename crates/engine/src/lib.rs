//! The explicit `Schedule`, stages, state stores, `StatStore`, projection and checkpoint
//! instances.
//!
//! Does no I/O, uses no time or randomness, and must not depend on `tc-modparser`.
//!
//! A calculation's [`State`] is a ModDb per actor in one `tc_moddb::World`, with conditions,
//! multipliers and links, plus skills and a [`StatStore`] per actor. Every invocation has a
//! scoped [`InvocationId`], which displays as a trace instance key
//! (docs/design/notes/0002-engine-core.md §4).

#![deny(clippy::indexing_slicing)]

mod error;
mod ids;
mod state;
mod stats;

pub use error::CalcError;
pub use ids::{ActorRef, Hand, InvocationId, PassKind, SkillId, SkillRef, StageId};
pub use state::{SkillState, State};
pub use stats::{OutFamily, StatStore};
