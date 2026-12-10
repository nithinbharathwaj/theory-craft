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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiagnosticKind {
    /// The build uses a mechanic the engine does not calculate, named as the stage's design note
    /// names it. Results that depend on it are not PoB's.
    Unsupported {
        /// The mechanic.
        mechanic: &'static str,
    },
}
