//! Rule engine over PoB's parser tables: the special-handler registry, its combinators and
//! `RustModParser`.
//!
//! Only the composition roots (`tc-wasm`, `tc-cli`, `tc-crosscheck`) may depend on it.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]

mod error;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the pipeline (design note 0007 §4.4) is the first caller"
    )
)]
mod line;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the pipeline (design note 0007 §4.4) is the first caller"
    )
)]
mod scan;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the pipeline (design note 0007 §4.4) is the first caller"
    )
)]
mod table;

pub use error::Error;
