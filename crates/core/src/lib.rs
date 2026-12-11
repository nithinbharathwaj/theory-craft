//! Typed domain model (`StatId`, `ModName`, `Modifier`, `Tag`, flags, `OutStat`, collections),
//! the canon codec ([`canon`]), the `ModSource` trait, `RequestBudget` and the pure calculation
//! blocks (`pob_math`, `Scaler`, `ConversionMatrix`, `DamageTypeMap`, pools).
//!
//! Depends on no other `tc-` crate and never queries a `ModDb`.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]

pub mod budget;
pub mod calc;
mod error;
pub mod model;
mod modsource;
pub mod stats;

pub use budget::RequestBudget;
pub use error::{Error, ModProblem};
pub use modsource::{ModSource, ParseResult};
pub use tc_canon as canon;
