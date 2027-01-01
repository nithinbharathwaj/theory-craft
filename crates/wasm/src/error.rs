//! The crate's error type.

use tc_build::BuildError;
use tc_engine::CalcError;

/// Why a request failed.
///
/// No variant carries input text (a data path comes from the manifest); [`to_json`](Self::to_json) writes it for JavaScript.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The game data did not load.
    #[error("game data")]
    Data(#[source] tc_data::Error),
    /// A data file was handed over as something other than bytes (a `Uint8Array` in
    /// JavaScript).
    #[error("data file {path} is not bytes")]
    NotBytes {
        /// The file's path, as the manifest lists it.
        path: String,
    },
    /// The build code or build XML was rejected.
    #[error("build")]
    Build(#[source] BuildError),
    /// The calculation stopped.
    #[error("calculation")]
    Calc(#[source] CalcError),
}

impl From<BuildError> for Error {
    fn from(error: BuildError) -> Self {
        Self::Build(error)
    }
}
