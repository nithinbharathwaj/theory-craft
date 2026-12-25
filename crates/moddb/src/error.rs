//! The crate's error type.

use tc_core::budget::BudgetExceeded;

/// Why a store operation failed.
///
/// Every variant is a case where PoB raises a Lua error, or where this crate cannot give PoB's
/// value: the operation returns no value rather than a wrong one. No variant carries input text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The request ran out of budget before the operation's work or growth.
    #[error(transparent)]
    BudgetExceeded(#[from] BudgetExceeded),
    /// The id names no store of this world.
    #[error("unknown store")]
    UnknownStore,
    /// The id names no actor of this world.
    #[error("unknown actor")]
    UnknownActor,
    /// A query filtered on a source met a mod without one, where PoB indexes the missing source.
    #[error("a mod without a source met a source filter")]
    SourcelessMod,
    /// A query named more mods than PoB's limit of 8.
    #[error("a query names {count} mods, over the limit of 8")]
    TooManyNames {
        /// How many names the query had.
        count: usize,
    },
    /// An operation needed a number, or a numeral string where PoB coerces one, and got
    /// another value.
    #[error("{operation} needs a number")]
    NotANumber {
        /// What needed the number.
        operation: Operation,
    },
    /// `AddDB` needs ModDB stores on both sides, and [`World::buckets`](crate::World::buckets) a
    /// ModDB store; PoB's ModList has neither.
    #[error("operation needs ModDB stores")]
    NotAModDb,
    /// `MergeMod` needs a ModList store; PoB's ModDB has no such method.
    #[error("MergeMod needs a ModList store")]
    NotAModList,
    /// A scaled value table names its scaled key by something other than a string.
    #[error("keyOfScaledMod is not a string")]
    ScaledKey,
    /// `MergeMod` would have to compare two mods' tags, which needs PoB's `formatTag`.
    #[error("comparing tagged mods is not supported")]
    TaggedMod,
    /// An operation needs Lua's length of a mod's tag slots, and the mod has an empty slot
    /// before a set one: LuaJIT's length then depends on how PoB built the table, and indexing
    /// the empty slot fails in PoB.
    #[error("the length of a gapped tag list is not determined")]
    GappedTags,
    /// A mod has a tag this crate does not evaluate.
    #[error("tag not evaluated: {problem}")]
    UnknownTag {
        /// Why the tag is not evaluated.
        problem: TagProblem,
    },
    /// A tag lacks a field that PoB reads whatever the state, and fails on.
    #[error("a tag lacks a field PoB reads")]
    MalformedTag,
    /// A tag reads through an actor that has no main store, which PoB fails on.
    #[error("a tag reads an actor without a main store")]
    StorelessActor,
    /// An `ItemCondition` tag reads every item of an actor without an item list, which PoB fails
    /// on.
    #[error("a tag reads every item of an actor without an item list")]
    NoItemList,
    /// Tag evaluation nested deeper than 32 levels, as a mod whose tags read its own name does.
    #[error("tag evaluation nests deeper than 32 levels")]
    TooDeep,
    /// A stat PoB derives from skill state, which this crate does not hold.
    #[error("stat needs skill state")]
    SkillStateStat,
    /// Keyword flags with bit 31 set, which PoB's signed 32-bit `bit.band` cannot match
    /// reliably.
    #[error("keyword flag bit 31 is set")]
    KeywordBit31,
    /// A precision table that is not `data.highPrecisionMods`' shape.
    #[error("precision table is malformed")]
    PrecisionTable,
    /// A rounding precision above 22 digits, where powers of ten stop being exact.
    #[error("precision of {digits} digits is over 22")]
    Precision {
        /// The rejected digit count.
        digits: u8,
    },
}

/// The arithmetic an [`Error::NotANumber`] comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Operation {
    /// Adding values in `Sum`.
    #[error("Sum")]
    Sum,
    /// Multiplying values in `More`.
    #[error("More")]
    More,
    /// Comparing values in `Max`.
    #[error("Max")]
    Max,
    /// Reading an `OVERRIDE` multiplier in `GetMultiplier`.
    #[error("GetMultiplier")]
    Multiplier,
    /// Scaling a value in `ScaleAddMod`.
    #[error("ScaleAddMod")]
    Scale,
    /// Adding two values in `MergeMod`.
    #[error("MergeMod")]
    Merge,
    /// Comparing values with 0 in `SumPositiveValues`.
    #[error("SumPositiveValues")]
    SumPositive,
    /// Comparing values with 0 in `SumNegativeValues`.
    #[error("SumNegativeValues")]
    SumNegative,
    /// Scaling a value by a tag in `EvalMod`.
    #[error("EvalMod")]
    Tag,
    /// Comparing a tag's threshold in `EvalMod`, which fails on a numeral string.
    #[error("a tag threshold")]
    Threshold,
    /// Adding a value to a global limit's running total in `EvalMod`.
    #[error("a global limit")]
    GlobalLimit,
}

/// Why [`Error::UnknownTag`] does not evaluate a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TagProblem {
    /// A field of the tag does not fit its kind.
    #[error("a field does not fit its kind")]
    UnexpectedShape,
}
