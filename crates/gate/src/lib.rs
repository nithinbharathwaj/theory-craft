//! The crosscheck gate: the path guard and the BASE-code jobs that plan, collect and judge a PR
//! (docs/design/crosscheck.md §14). It depends only on the comparator crates, so everything
//! linked into the `tc-gate` binary is protected as a whole.

#![forbid(unsafe_code)]

pub mod coverage_check;
pub mod flags;
#[cfg(unix)]
pub mod gate;
pub mod git;
pub mod guard;
pub mod process;
