use crate::budget::BudgetExceeded;
use crate::canon::{NonCanonicalKind, TypedPath};
use crate::stats::ValueKind;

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
    /// A typed output was given a value of another Lua type than its stat declares.
    #[error("output {stat} holds a {expected:?}, not the value given")]
    OutputKind {
        /// PoB's key of the stat.
        stat: &'static str,
        /// The Lua type the stat declares.
        expected: ValueKind,
    },
    /// A canon table does not describe a PoB mod (design note 0001 §3).
    #[error("invalid mod at path \"{path}\": {problem}")]
    InvalidMod {
        /// Where in the mod table the problem is, for example `/#2/value/mod/flags`.
        path: TypedPath,
        /// What is wrong there.
        problem: ModProblem,
    },
    /// A Lua table model would need a hash part larger than LuaJIT allows (2^26 nodes), where
    /// LuaJIT raises "table overflow".
    #[error("lua table overflow")]
    TableOverflow,
    /// A Lua table model's layout broke an invariant: a chain has a cycle or loses a node, or a
    /// key found no node after a rehash. A sound table never reports it.
    #[error("lua table layout is corrupt")]
    TableInvariant,
    /// The request ran out of budget.
    #[error(transparent)]
    BudgetExceeded(#[from] BudgetExceeded),
}

/// What makes a canon table an invalid mod. The decoder fails closed on each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ModProblem {
    /// A mod field that must be present is absent.
    #[error("missing field")]
    MissingField,
    /// A key that a mod table does not have.
    #[error("unexpected field")]
    UnexpectedField,
    /// A field holds the wrong kind of Lua value.
    #[error("wrong value type")]
    WrongType,
    /// A `type` outside PoB's mod types.
    #[error("unknown mod type")]
    UnknownModKind,
    /// Flags that are not an integer in `[0, 2^53]`.
    #[error("flags are not an integer in [0, 2^53]")]
    InvalidFlags,
    /// Tags whose integer keys are not exactly `1..n`.
    #[error("tags are not numbered 1..n")]
    GappedTags,
    /// A table key outside `[-2^53, 2^53]`.
    #[error("table key is outside ±2^53")]
    KeyOutOfRange,
}
