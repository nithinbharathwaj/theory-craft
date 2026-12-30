//! Local resource limits for build-code decoding and XML parsing.
//!
//! These are per-input caps (ADR-0004 §2). The request-wide `RequestBudget` (ADR-0001 §6) is
//! charged as well; these limits stay and are tighter.

/// One mebibyte.
const MIB: usize = 1024 * 1024;

/// Caps applied while decoding a build code and parsing build XML.
///
/// Every cap is checked before the work or allocation it guards, so an input over a cap is
/// rejected without allocating beyond it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Maximum length of a build code, in bytes of text. Default 2 MiB.
    pub max_code_bytes: usize,
    /// Maximum size of build XML: the inflated output of a code, or XML parsed directly.
    /// Default 16 MiB.
    pub max_xml_bytes: usize,
    /// Maximum element nesting depth; the root element is depth 1. Default 64.
    pub max_depth: usize,
    /// Maximum number of elements in a document. Default 200,000.
    pub max_elements: usize,
    /// Maximum number of distinct attributes on one element. Default 64.
    pub max_attributes: usize,
    /// Maximum size of one element name, attribute name or attribute value, in bytes before
    /// entity decoding. Default 64 KiB.
    pub max_field_bytes: usize,
    /// Maximum size of one text node, in bytes before entity decoding. Default 1 MiB.
    pub max_text_bytes: usize,
    /// Maximum memory for the parsed tree: names, attributes, text and child slots, each charged
    /// before it is allocated. Default 32 MiB.
    pub max_tree_bytes: usize,
    /// Maximum size of a BuildPlanner file. Default 16 MiB.
    pub max_planner_bytes: usize,
    /// Maximum number of members the arrays and objects of a BuildPlanner file set, all
    /// together. Default 100,000.
    pub max_planner_entries: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_code_bytes: 2 * MIB,
            max_xml_bytes: 16 * MIB,
            max_depth: 64,
            max_elements: 200_000,
            max_attributes: 64,
            max_field_bytes: 64 * 1024,
            max_text_bytes: MIB,
            max_tree_bytes: 32 * MIB,
            max_planner_bytes: 16 * MIB,
            max_planner_entries: 100_000,
        }
    }
}
