//! Composition root for the `tc` command line: wires data, a `ModSource` and the engine.
//!
//! Contains no domain logic.

// The parser edge ADR-0005 §1 allows; this crate wires `RustModParser` as a `ModSource`.
use tc_modparser as _;

pub mod eval;
