//! Problems a calculation reports without stopping.

use crate::InvocationId;

/// A problem one stage invocation reported; the calculation went on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// The invocation that reported it.
    pub invocation: InvocationId,
    /// What it reported.
    pub kind: DiagnosticKind,
}

/// What a [`Diagnostic`] reports.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DiagnosticKind {
    /// The build uses a mechanic the engine does not calculate, named as the stage's design note
    /// names it. Results that depend on it are not PoB's.
    Unsupported {
        /// The mechanic.
        mechanic: &'static str,
    },
    /// A mod line the engine could not turn into PoB's mods. PoB drops a line it cannot parse
    /// too; a line the mod source has no answer for makes the results not PoB's.
    ModLine {
        /// Where the line comes from.
        origin: LineOrigin,
        /// The line, as parsed.
        line: Box<str>,
        /// What went wrong.
        problem: LineProblem,
    },
    /// Saved tree nodes the load deallocates because no allocated path connects them to a start
    /// node, because they depend on such a node, or because the variant they require is not
    /// chosen. They are PoB's when no `tree.*` prune rule is also reported
    /// [`Unsupported`](Self::Unsupported) (`tree.allocate_from_radius`,
    /// `tree.alternate_class_start`, `tree.unlock_constraint`); PoB's tree shows them
    /// unallocated.
    PrunedNodes {
        /// The node ids, in deallocation order. PoB's own order between nodes is not fixed where
        /// an ascendancy node links to the main tree.
        nodes: Box<[u32]>,
    },
    /// A part of the calculation failed, and its results were dropped: they are missing, not
    /// PoB's.
    Failed {
        /// The part, as `<part>.error`.
        mechanic: &'static str,
        /// The error, with its sources.
        message: Box<str>,
    },
}

impl DiagnosticKind {
    /// The heap bytes the kind holds, which reporting it reserves.
    pub(crate) fn heap_bytes(&self) -> usize {
        match self {
            Self::Unsupported { .. } => 0,
            Self::ModLine { line, .. } => line.len(),
            Self::PrunedNodes { nodes } => size_of_val::<[u32]>(nodes),
            Self::Failed { message, .. } => message.len(),
        }
    }
}

/// Where a [`DiagnosticKind::ModLine`] line comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LineOrigin {
    /// A custom modifier block, by its index in the config set.
    Custom {
        /// The block's index.
        block: u32,
    },
    /// An allocated passive tree node's stat lines.
    TreeNode {
        /// The node's id.
        node: u32,
    },
    /// An equipped item's mod lines.
    Item {
        /// The slot the item is equipped in, such as `Ring 2`.
        slot: &'static str,
    },
}

/// Why a [`DiagnosticKind::ModLine`] line gave no mods.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LineProblem {
    /// The mod source has no answer for the line, so the engine cannot know PoB's.
    NotInSource,
    /// PoB parses no mod list from the line.
    NotParsed,
    /// PoB parses only part of the line, and drops it.
    PartlyParsed,
}
