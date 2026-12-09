//! Local resource limits for build-code decoding.
//!
//! These are per-input caps (ADR-0004 §2). The request-wide `RequestBudget` (ADR-0001 §6) is
//! threaded through `tc-build` in M1-28; these limits stay and are tighter.

/// One mebibyte.
const MIB: usize = 1024 * 1024;

/// Caps applied while decoding a build code.
///
/// Every cap is checked before the work or allocation it guards, so an input over a cap is
/// rejected without allocating beyond it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Maximum length of a build code, in bytes of text. Default 2 MiB.
    pub max_code_bytes: usize,
    /// Maximum size of the inflated build XML. Default 16 MiB.
    pub max_xml_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_code_bytes: 2 * MIB,
            max_xml_bytes: 16 * MIB,
        }
    }
}
