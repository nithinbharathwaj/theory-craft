//! Composition root for the `tc` command line: wires data, a `ModSource` and the engine.
//!
//! Contains no domain logic.

// The parser edge ADR-0005 §1 allows; this crate wires `RustModParser` as a `ModSource`.
use tc_modparser as _;

pub mod calc;
pub mod diff;
mod error;
pub mod eval;
pub mod l4;
pub mod selftest;
pub mod workspace;

use std::fs::File;
use std::path::Path;

use tc_core::ModSource;
use tc_crosscheck::driver::read_capped;
use tc_data::GameData;

pub use error::CliError;

/// The [`ModSource`] the `tc` commands hand the engine: PoB's own answers from the data's oracle
/// parse table, until `RustModParser` arrives (ADR-0001 §8).
#[must_use]
pub fn mod_source(data: &GameData) -> &dyn ModSource {
    data.oracle()
}

/// Whether `path` is relative and names no `.` or `..` component: a path under the inputs.
pub(crate) fn is_relative(path: &str) -> bool {
    !path.is_empty()
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Reads the input `input`, a path relative to `inputs`, of at most `cap` bytes. The error is a
/// short fixed message.
pub(crate) fn read_input(inputs: &Path, input: &str, cap: u64) -> Result<Vec<u8>, &'static str> {
    if !is_relative(input) {
        return Err("input path is not relative");
    }
    let file = File::open(inputs.join(input)).map_err(|_| "input unreadable")?;
    read_capped("input", file, cap).map_err(|_| "input unreadable")
}
