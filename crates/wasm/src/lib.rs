//! Composition root for the web build: wires data, a `ModSource` and the engine for WASM.
//!
//! Contains no domain logic.

// The parser edge ADR-0005 §1 allows; this crate wires `RustModParser` as a `ModSource`.
use tc_modparser as _;
