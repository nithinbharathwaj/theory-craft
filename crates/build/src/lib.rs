//! Build codes, build XML, the `Build` model, the publication allowlist, build operations and
//! passive tree pathing.
//!
//! Calculates nothing. Every input is untrusted: decoding and parsing are bounded by [`Limits`]
//! and by the request's [`RequestBudget`](tc_core::RequestBudget), and fail with a typed
//! [`BuildError`], never a panic.

#![deny(clippy::indexing_slicing)]

mod code;
mod limits;
mod model;
mod ops;
pub mod pathing;
pub mod planner;
#[cfg(feature = "publish")]
mod publish;
mod xml;

pub use code::{decode, encode};
pub use limits::Limits;
pub use model::{
    AscendancyId, Attribute, Build, ClassId, ConfigSet, ConfigValue, CustomModBlock, EffectId,
    InactiveSpecClass, LegacyId, Level, NodeId, PassiveSpec, RemovedKey, SavedGem, Skills,
    SocketGroup, TreeVersion, VariantOverride, WeaponSet,
};
pub use ops::{Op, OpFault, Tree};
pub use planner::PlannerFault;
#[cfg(feature = "publish")]
pub use publish::{Allowlist, PublishFault};
pub use xml::{Element, Node, parse};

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
    /// The XML is larger than [`Limits::max_xml_bytes`], whether inflated or given directly.
    #[error("build XML is over the {max}-byte limit")]
    XmlTooLarge {
        /// The limit.
        max: usize,
    },
    /// Memory for the inflated XML or the tree could not be reserved.
    #[error("out of memory while reading the build")]
    OutOfMemory,
    /// An attribute value or text node that the tree keeps is not valid UTF-8. Invalid
    /// bytes in parts PoB2 discards are accepted.
    #[error("build XML keeps a value or text that is not valid UTF-8")]
    InvalidUtf8,
    /// The XML does not form a document PoB2 can read.
    #[error("build XML is malformed")]
    Xml(#[source] XmlFault),
    /// Elements are nested deeper than [`Limits::max_depth`].
    #[error("build XML nests elements deeper than {max}")]
    TooDeep {
        /// The limit.
        max: usize,
    },
    /// The document has more than [`Limits::max_elements`] elements.
    #[error("build XML has more than {max} elements")]
    TooManyElements {
        /// The limit.
        max: usize,
    },
    /// An element has more than [`Limits::max_attributes`] attributes.
    #[error("build XML element has more than {max} attributes")]
    TooManyAttributes {
        /// The limit.
        max: usize,
    },
    /// A name or attribute value is larger than [`Limits::max_field_bytes`].
    #[error("build XML name or attribute value is over the {max}-byte limit")]
    FieldTooLarge {
        /// The limit.
        max: usize,
    },
    /// A text node is larger than [`Limits::max_text_bytes`].
    #[error("build XML text node is over the {max}-byte limit")]
    TextTooLarge {
        /// The limit.
        max: usize,
    },
    /// The parsed tree would need more than [`Limits::max_tree_bytes`].
    #[error("build XML tree is over the {max}-byte limit")]
    TreeTooLarge {
        /// The limit.
        max: usize,
    },
    /// The root element is not `PathOfBuilding2`.
    #[error("build XML root is not a PathOfBuilding2 element")]
    NotABuild,
    /// A section or element the model needs is missing.
    #[error("build has no {element} element")]
    MissingElement {
        /// The element name.
        element: &'static str,
    },
    /// An element lacks an attribute (or value) that PoB2 always writes.
    #[error("build {element} element has no {field}")]
    MissingField {
        /// The element name.
        element: &'static str,
        /// The attribute, or `value` for a config entry with none of its value attributes.
        field: &'static str,
    },
    /// An attribute or text cannot be read as the value it holds.
    #[error("build {element} element has an invalid {field}")]
    InvalidField {
        /// The element name.
        element: &'static str,
        /// The attribute, or `text` for element content.
        field: &'static str,
    },
    /// The passive spec uses a tree version the model does not support.
    #[error("build uses an unsupported passive tree version")]
    UnsupportedTreeVersion,
    /// The build uses a feature the model does not read yet.
    #[error("build uses {feature}, which is not supported yet")]
    Unsupported {
        /// The feature.
        feature: &'static str,
    },
    /// A BuildPlanner file cannot be read.
    #[error("planner file is invalid")]
    InvalidPlanner(#[source] PlannerFault),
    /// An op cannot be applied to the build.
    #[error("build op cannot be applied")]
    InvalidOp(#[source] OpFault),
    /// The request ran out of budget while reading the build, in stage `import.code`,
    /// `import.xml` or `import.model`, or while applying an op, in stage `build.ops`.
    #[error(transparent)]
    BudgetExceeded(#[from] tc_core::budget::BudgetExceeded),
    /// The publication allowlist file is malformed.
    #[cfg(feature = "publish")]
    #[error("publication allowlist is invalid: {reason}")]
    InvalidAllowlist {
        /// What is wrong with it.
        reason: String,
    },
    /// The build holds content the publication allowlist does not allow.
    #[cfg(feature = "publish")]
    #[error("build XML is not publishable")]
    NotPublishable(#[from] PublishFault),
}

/// Why build XML is malformed, in PoB2's XML grammar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum XmlFault {
    /// An end tag appears with no element open.
    #[error("an end tag has no open element")]
    CloseWithoutOpen,
    /// An end tag names a different element than the one open.
    #[error("an end tag does not match the open element")]
    MismatchedClose,
    /// The document ends with elements still open.
    #[error("an element is not closed")]
    Unclosed,
    /// The document's first top-level node is not an element.
    #[error("the document has no root element")]
    MissingRoot,
}
