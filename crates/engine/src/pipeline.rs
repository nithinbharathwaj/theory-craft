//! The passes of one calculation and the perform calls they run
//! (docs/design/notes/0030-full-dps-passes.md §5.1).

mod passes;
mod perform_call;

pub use self::passes::{Passes, ScheduleRun};
pub use self::perform_call::PerformCall;
