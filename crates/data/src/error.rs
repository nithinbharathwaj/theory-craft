//! The crate's error type.

use crate::manifest::FileName;

/// Why game data did not load.
///
/// No variant carries data text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The manifest is over [`MAX_MANIFEST_BYTES`](crate::MAX_MANIFEST_BYTES).
    #[error("manifest is over the size cap")]
    ManifestTooLarge,
    /// The manifest is not JSON of the manifest's shape.
    #[error("manifest does not parse (line {line}, column {column})")]
    ManifestSyntax {
        /// One-based line of the problem.
        line: usize,
        /// One-based column of the problem.
        column: usize,
    },
    /// The manifest parses but breaks a rule of its schema.
    #[error("manifest is invalid: {0}")]
    Manifest(ManifestProblem),
}

/// The schema rule a manifest breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ManifestProblem {
    /// The schema is not [`SCHEMA`](crate::SCHEMA).
    #[error("unknown schema")]
    Schema,
    /// The files are not exactly every [`FileName`], once each, in order.
    #[error("the file list is not every data file once, in order")]
    FileList,
    /// A file's sha256 is not 64 lowercase hex digits, or its path is not the content address
    /// of that sha256.
    #[error("{file} is not listed under its content address")]
    ContentAddress {
        /// The file.
        file: FileName,
    },
}
