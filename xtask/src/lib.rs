//! Repository checks behind `cargo xtask`; a library so integration tests can drive them.

pub mod coverage_check;
pub mod deps_check;
pub mod doc_examples;
pub mod flags;
#[cfg(unix)]
pub mod gate;
pub mod git;
pub mod guard;
pub mod harness;
pub mod pob;
pub mod process;
