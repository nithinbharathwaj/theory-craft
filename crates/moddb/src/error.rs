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
    /// `AddDB` needs ModDB stores on both sides; PoB's ModList has no such method.
    #[error("AddDB needs two ModDB stores")]
    NotAModDb,
}
