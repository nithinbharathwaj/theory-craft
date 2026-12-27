//! Composition root for the `tc` command line: wires data, a `ModSource` and the engine.
//!
//! Contains no domain logic.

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

/// The [`ModSource`] of oracle mode, which the `tc` commands hand the engine by default: PoB's own
/// answers from the data's oracle parse table (ADR-0001 §8).
#[must_use]
pub fn mod_source(data: &GameData) -> &dyn ModSource {
    data.oracle()
}

/// Where `tc calc` takes the parse of each mod line from: `--mods oracle|parser`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mods {
    /// PoB's own answers, from the data's oracle parse table.
    #[default]
    Oracle,
    /// Our parser, cold and without the oracle fallback.
    Parser,
}

impl Mods {
    /// The mode a `--mods` value names.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "oracle" => Some(Self::Oracle),
            "parser" => Some(Self::Parser),
            _ => None,
        }
    }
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
