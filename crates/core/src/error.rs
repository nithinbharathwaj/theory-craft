/// Why a `tc-core` operation failed.
///
/// No variant carries input text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// An integer table key is outside `[-2^53, 2^53]`.
    #[error("integer table key is outside ±2^53")]
    IntKeyOutOfRange,
}
