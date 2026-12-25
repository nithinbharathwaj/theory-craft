use crate::budget::BudgetExceeded;
use crate::canon::TypedPath;
use crate::stats::ValueKind;

/// Why a `tc-core` operation failed.
///
/// No variant carries input text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Canon input or a canon value is rejected by the codec.
    #[error(transparent)]
    Canon(#[from] crate::canon::Error),
    /// An integer table key is outside `[-2^53, 2^53]`.
    #[error("integer table key is outside ±2^53")]
    IntKeyOutOfRange,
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
    /// A new name was interned into a namespace that already holds its cap of 2^20 names.
    ///
    /// This is the one error whose outcome depends on earlier requests: interned names live as
    /// long as the process, so the cap is reached only after a million distinct names across its
    /// life, each charged to some request's budget. A root that sees it recreates its worker.
    #[error("intern table is full")]
    InternFull,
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
    /// A tag key below 1, or tags leaving more than 8 slots empty, more than PoB ever does.
    #[error("tags are not numbered from 1 with at most 8 empty slots")]
    GappedTags,
    /// A table key outside `[-2^53, 2^53]`.
    #[error("table key is outside ±2^53")]
    KeyOutOfRange,
}
