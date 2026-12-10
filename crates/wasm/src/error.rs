//! The crate's error type.

use tc_build::BuildError;
use tc_engine::CalcError;

/// Why a request failed.
///
/// No variant carries input text; [`to_json`](Self::to_json) writes it for JavaScript.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The game data did not load.
    #[error("game data")]
    Data(#[source] tc_data::Error),
    /// The build code or build XML was rejected.
    #[error("build")]
    Build(#[source] BuildError),
    /// The calculation stopped.
    #[error("calculation")]
    Calc(#[source] CalcError),
}
