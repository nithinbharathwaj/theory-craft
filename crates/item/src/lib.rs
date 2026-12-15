//! Item text to `Item` to mods, through `&dyn ModSource`.
//!
//! An [`Item`] is an item as its text describes it: its header, rarity, base, quality, sockets
//! and runes, variants, crafted affixes and mod lines with their roll ranges. Mod lines stay
//! text; turning them into mods is a later step. Item text is untrusted: [`Limits`] bound it, the
//! request's budget meters the work and memory, and a bad input fails with a typed
//! [`ItemError`], never a panic.
//!
//! Must not depend on `tc-modparser`.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]

#[allow(
    dead_code,
    reason = "the item reader, which lands with `parse`, calls the crate-internal helpers"
)]
mod catalog;
mod model;
#[allow(
    dead_code,
    reason = "the item reader, which lands with `parse`, reads lines with these"
)]
mod modline;
#[allow(
    dead_code,
    reason = "the reader's line handling and `parse`, which land next, use the reader state"
)]
mod parse;
#[allow(
    dead_code,
    reason = "the item reader, which lands with `parse`, reads lines with these"
)]
mod text;

use tc_core::budget::BudgetExceeded;

pub use catalog::BaseCatalog;
pub use model::{
    Affix, AffixRange, IdSet, Item, ItemState, LineFlag, LineSelection, ModLine, Rarity, Section,
    Variants,
};

/// Bounds on one item's text, each checked before the work it guards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes of text. Default 256 KiB.
    pub max_text_bytes: usize,
    /// The most non-blank lines. Default 4,096.
    pub max_lines: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_text_bytes: 256 * 1024,
            max_lines: 4096,
        }
    }
}

/// Why item text was rejected. Neither `Display` nor `Debug` includes the text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ItemError {
    /// The text is longer than [`Limits::max_text_bytes`].
    #[error("item text is over the {max}-byte limit")]
    TooLarge {
        /// The limit.
        max: usize,
    },
    /// The text has more lines than [`Limits::max_lines`].
    #[error("item text has more than {max} lines")]
    TooManyLines {
        /// The limit.
        max: usize,
    },
    /// No line of the text names a base the catalog knows.
    #[error("item text names no known base")]
    NoBase,
    /// The request's budget ran out.
    #[error("reading item text")]
    Budget(#[from] BudgetExceeded),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_default_allows_256_kib_and_4096_lines() {
        assert_eq!(
            Limits::default(),
            Limits {
                max_text_bytes: 262_144,
                max_lines: 4096
            }
        );
    }
}
