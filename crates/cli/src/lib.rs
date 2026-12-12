//! Composition root for the `tc` command line: wires data, a `ModSource` and the engine.
//!
//! Contains no domain logic.

// The parser edge ADR-0005 §1 allows; this crate wires `RustModParser` as a `ModSource`.
use tc_modparser as _;

pub mod eval;
pub mod selftest;

use tc_core::ModSource;
use tc_data::GameData;

/// The [`ModSource`] the `tc` commands hand the engine: PoB's own answers from the data's oracle
/// parse table, until `RustModParser` arrives (ADR-0001 §8).
#[must_use]
pub fn mod_source(data: &GameData) -> &dyn ModSource {
    data.oracle()
}
