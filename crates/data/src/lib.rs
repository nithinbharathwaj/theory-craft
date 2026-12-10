//! Typed game data loaded from bytes, and `OracleModSource`.
//!
//! Calculates nothing, and does no I/O. A data directory such as `data/pob-0ed218c5/` lists its
//! files in a [`Manifest`], each under a content-addressed name with its sha256 and record count
//! (ADR-0002 §2, §5).

#![deny(clippy::indexing_slicing)]

mod error;
mod manifest;

pub use error::{Error, ManifestProblem};
pub use manifest::{Counts, FileEntry, FileName, MAX_MANIFEST_BYTES, Manifest, SCHEMA};
