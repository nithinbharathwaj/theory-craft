//! The explicit `Schedule`, stages, state stores, `StatStore`, projection and checkpoint
//! instances.
//!
//! Does no I/O, uses no time or randomness, and must not depend on `tc-modparser`.

#![deny(clippy::indexing_slicing)]
