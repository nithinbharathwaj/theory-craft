//! The crate's error type.

/// Why a store operation failed.
///
/// Every variant is a case where PoB raises a Lua error, or where this crate cannot give PoB's
/// value: the operation returns no value rather than a wrong one. No variant carries input text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The id names no store of this world.
    #[error("unknown store")]
    UnknownStore,
    /// The id names no actor of this world.
    #[error("unknown actor")]
    UnknownActor,
    /// An operation needed a number, or a numeral string where PoB coerces one, and got
    /// another value.
    #[error("{operation} needs a number")]
    NotANumber {
        /// What needed the number.
        operation: Operation,
    },
    /// `AddDB` needs ModDB stores on both sides; PoB's ModList has no such method.
    #[error("AddDB needs two ModDB stores")]
    NotAModDb,
    /// A scaled value table names its scaled key by something other than a string.
    #[error("keyOfScaledMod is not a string")]
    ScaledKey,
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
    /// Scaling a value in `ScaleAddMod`.
    #[error("ScaleAddMod")]
    Scale,
}
