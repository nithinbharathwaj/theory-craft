//! Typed domain model (`StatId`, `ModName`, `Modifier`, `Tag`, flags, `OutStat`, collections),
//! the canon codec ([`canon`]), the `ModSource` trait, `RequestBudget` and the pure calculation
//! blocks (`pob_math`, `Scaler`, `ConversionMatrix`, `DamageTypeMap`, pools).
//!
//! Depends on no other `tc-` crate and never queries a `ModDb`.

#![deny(clippy::indexing_slicing)]

pub mod canon;
mod error;
pub mod model;

pub use error::{Error, ModProblem};
