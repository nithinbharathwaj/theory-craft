//! The port through which mods enter the engine (ADR-0001 §8).

// Behaviour reference: ModParser.lua (the parseMod wrapper, lines 7376-7393) @ 0ed218c5

use crate::Error;
use crate::budget::RequestBudget;
use crate::model::Modifier;

/// Turns a mod line into mods, as PoB's `modLib.parseMod` does.
///
/// Implemented by `tc-data`'s oracle table and `tc-modparser`'s parser; only the composition
/// roots name an implementation.
pub trait ModSource: Send + Sync {
    /// Parses one mod line.
    ///
    /// `Ok(None)` means this source has no answer for the line, such as an oracle miss. A line
    /// PoB cannot parse is an answer: see [`ParseResult`].
    ///
    /// # Errors
    ///
    /// Only failures that end the request, such as an exhausted budget.
    fn parse(&self, line: &str, budget: &mut RequestBudget) -> Result<Option<ParseResult>, Error>;
}

/// PoB's answer for one mod line.
#[derive(Clone, Debug, PartialEq)]
pub struct ParseResult {
    /// The mods: `None` when PoB returns no list, otherwise a list that may be empty.
    pub mods: Option<Vec<Modifier>>,
    /// The part of the line PoB could not parse, if any.
    pub extra: Option<Box<str>>,
}
