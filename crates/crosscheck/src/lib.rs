//! Composition root for the differential suite against PoB: corpus helpers, records and
//! comparison (docs/design/crosscheck.md).
//!
//! Contains no domain logic.

// The parser edge ADR-0005 §1 allows; this crate wires `RustModParser` as a `ModSource`.
use tc_modparser as _;
