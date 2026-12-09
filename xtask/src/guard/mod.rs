//! `cargo xtask guard`: the path and size rules the `plan` job enforces on a PR
//! (ADR-0005 §3; docs/design/crosscheck.md §14.2).

mod diff;

pub use diff::{Change, Lines, changes};
