//! Composition root for the differential suite against PoB: corpus helpers, records and
//! comparison (docs/design/crosscheck.md).
//!
//! Contains no domain logic.

#![forbid(unsafe_code)]

pub mod attribution;
pub mod data;
pub mod injected;
pub mod l0_luapat;
pub mod l0_moddb;
pub mod l1_parser;
pub mod l3_items;
pub mod numerics;
pub mod parser_coverage;
pub mod pin_divergences;
pub mod report;
pub mod setup_mods;
pub mod todo;

pub use tc_judge::{
    Error, Mismatch, baseline, compare, driver, inventory, l4, records, score, tolerance,
};
