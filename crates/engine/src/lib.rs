//! The explicit `Schedule`, stages, state stores, `StatStore`, projection and checkpoint
//! instances.
//!
//! Does no I/O, uses no time or randomness, and must not depend on `tc-modparser`.
//!
//! A calculation is a [`State`] per env (a ModDb per actor in one `tc_moddb::World`, with
//! conditions, multipliers and links, plus skills, a [`StatStore`] per actor and diagnostics),
//! held in [`Envs`]; a [`Schedule`] of stage invocations and checkpoints written out in order;
//! and the request's [`RequestBudget`](tc_core::RequestBudget). Every invocation and checkpoint
//! has a scoped id, which displays as a trace instance key
//! (docs/design/notes/0002-engine-core.md §4).

#![deny(clippy::indexing_slicing)]

mod active_skill;
mod armour;
mod calc_env;
mod calculation;
mod capture;
mod diagnostics;
mod embedded;
mod env_setup;
mod error;
mod explain;
mod ids;
mod loadout;
mod offence_call;
mod pipeline;
mod projection;
mod schedule;
mod skill_calc;
mod stage;
mod stages;
mod state;
mod stats;
#[cfg(test)]
mod test_data;
#[cfg(feature = "testkit")]
pub mod testkit;
mod weapon;

pub use active_skill::{ActiveSkill, DisableReason, SkillBuff, SkillFlags, gem_cfg};
pub use armour::{Armour, ArmourPiece, ArmourSlot, Defence};
pub use calc_env::{CalcEnv, InputValue, OFFENCE_INPUTS, OffenceConfig};
pub use calculation::{Calculation, calculate, calculate_with};
pub use capture::{Capture, instances_json};
pub use diagnostics::{Diagnostic, DiagnosticKind, LineOrigin, LineProblem};
pub use embedded::{EmbeddedHook, embedded_hook};
pub use env_setup::{CalcMode, EnvSetup, SetupKey};
pub use error::{CalcError, InvalidBuild, ScheduleProblem};
pub use explain::{Contribution, ContributionKind, Term};
pub use ids::{
    ActorRef, CheckpointId, CheckpointInstance, Hand, InvocationId, PassEnv, PassKind, SkillId,
    SkillRef, StageId,
};
pub use offence_call::{OffenceCall, StoredAccuracy};
pub use pipeline::{DotSources, FullDpsRounds, Passes, PerformCall, Pipeline, ScheduleRun};
pub use schedule::{Envs, Progress, Schedule, Scope, Step};
pub use skill_calc::{CfgSel, SkillCalc, SkillData, SupportGem};
pub use stage::{DbLayer, OffenceAt, Stage, StageCtx};
pub use stages::{build_output, offence, perform, setup};
pub use state::{EffectState, SkillState, State, SupportState};
pub use stats::StatStore;
pub use tc_core::stats::{HandStat, Label, OutFamily, OutStat, SkillDpsEntry, ValueKind};
pub use weapon::{HitRange, PassSource, WeaponSource};
