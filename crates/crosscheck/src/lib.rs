//! Composition root for the differential suite against PoB: corpus helpers, records and
//! comparison (docs/design/crosscheck.md).
//!
//! Contains no domain logic.

#![forbid(unsafe_code)]

// The parser edge ADR-0005 §1 allows; this crate wires `RustModParser` as a `ModSource`.
use tc_modparser as _;

pub mod attribution;
pub mod data;
pub mod injected;
pub mod l0_luapat;
pub mod l0_moddb;
pub mod l3_items;
pub mod numerics;
pub mod report;
pub mod setup_mods;
pub mod supports;
pub mod todo;

pub use tc_judge::{
    Error, Mismatch, baseline, compare, driver, inventory, l4, records, score, tolerance,
};
