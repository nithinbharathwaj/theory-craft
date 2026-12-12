//! Rule engine over PoB's parser tables: the special-handler registry, its combinators and
//! `RustModParser`.
//!
//! Only the composition roots (`tc-wasm`, `tc-cli`, `tc-crosscheck`) may depend on it.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]
