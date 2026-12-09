//! Build codes, build XML, the `Build` model, the publication allowlist and build operations.
//!
//! Calculates nothing. Every input is untrusted: decoding is bounded by [`Limits`] and fails with
//! a typed [`BuildError`], never a panic.

#![deny(clippy::indexing_slicing)]

mod code;
mod limits;

pub use code::{decode, encode};
pub use limits::Limits;

/// Why a build code or build XML was rejected.
///
/// Neither `Display`, `Debug` nor any error source includes input text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BuildError {
    /// The build code is longer than [`Limits::max_code_bytes`].
    #[error("build code is {len} bytes, over the {max}-byte limit")]
    CodeTooLarge {
        /// Length of the code.
        len: usize,
        /// The limit.
        max: usize,
    },
    /// The compressed data is not a valid zlib or gzip stream, or its checksum does not match.
    #[error("build code's compressed data is corrupt")]
    Corrupt,
    /// The compressed stream ends before its final block or checksum.
    #[error("build code is truncated")]
    Truncated,
    /// The inflated XML is larger than [`Limits::max_xml_bytes`].
    #[error("build XML is over the {max}-byte limit")]
    XmlTooLarge {
        /// The limit.
        max: usize,
    },
    /// Memory for the inflated XML could not be reserved.
    #[error("out of memory while inflating the build code")]
    OutOfMemory,
}
