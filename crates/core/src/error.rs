use crate::canon::{NonCanonicalKind, TypedPath};

/// Why a `tc-core` operation failed.
///
/// No variant carries input text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Canon input is not valid JSON. This includes invalid UTF-8, a number outside the `f64`
    /// range and trailing data.
    #[error("canon input is not valid JSON (line {line}, column {column})")]
    CanonSyntax {
        /// One-based line of the error.
        line: usize,
        /// One-based column of the error.
        column: usize,
    },
    /// Canon input is valid JSON but breaks a rule of the canonical form.
    #[error("canon input is not canonical at path \"{path}\": {problem}")]
    NonCanonical {
        /// Where the problem is: the value, or the table whose keys break the rule. It holds
        /// table keys only, never other input values.
        path: TypedPath,
        /// The rule that is broken.
        problem: NonCanonicalKind,
    },
    /// An integer table key is outside `[-2^53, 2^53]`.
    #[error("integer table key is outside ±2^53")]
    IntKeyOutOfRange,
    /// The flattened form was given a root that is not a non-empty table. Crosscheck §3.4
    /// requires a non-empty table at the root, so both directions fail closed.
    #[error("flattened form needs a non-empty table at the root")]
    FlatRoot,
}
