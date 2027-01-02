//! Item text to `Item` to mods, through `&dyn ModSource`.
//!
//! [`parse`] reads an item's text, as a build or a paste holds it, into an [`Item`]: its header,
//! rarity, base, quality, sockets and runes, variants, crafted affixes and mod lines with their
//! roll ranges, each line's text parsed into mods through a [`ModSource`] at its rolls, as PoB's
//! `ParseRaw` parses it. The text is untrusted: [`Limits`] bound it, the request's [`RequestBudget`] meters the work and memory,
//! and a bad input fails with a typed [`ItemError`], never a panic.
//!
//! Must not depend on `tc-modparser`.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]

mod affixes;
mod catalog;
mod display;
mod local;
mod model;
mod modline;
mod order;
mod parse;
mod range;
mod runes;
mod slots;
mod text;

use tc_core::budget::BudgetExceeded;
use tc_core::{ModSource, RequestBudget};
use tc_data::{GameData, ModScalability, SkillDisplay};

pub use affixes::AffixCatalog;
pub use catalog::BaseCatalog;
pub use local::{ArmourData, DamageType, Defence, WeaponDamage, WeaponData};
pub use model::{
    Affix, AffixRange, Catalyst, IdSet, Item, ItemDiagnostic, ItemState, LineFlag, LineSelection,
    ModLine, Rarity, Section, Variants,
};
pub use order::StatOrder;
pub use range::{HighPrecision, has_range};
pub use runes::RuneCatalog;
pub use slots::SlotMods;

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
    /// The mod source failed, such as on an exhausted budget.
    #[error("parsing an item's mod line")]
    Parse(#[source] tc_core::Error),
    /// Two lines of socketed runes that PoB combines hold different numbers of values, which
    /// PoB fails on.
    #[error("socketed rune lines of one stat hold different numbers of values")]
    UnevenRuneValues,
    /// A socketed rune line's mod holds a value table PoB fails to scale by the item's rune
    /// effect.
    #[error("a socketed rune line's mod cannot be scaled by the rune effect")]
    UnscalableRuneMod,
}

/// The game data reading an item needs: the bases, their affixes, and the value rules of mod
/// lines.
#[derive(Clone, Debug)]
pub struct ItemData<'a> {
    /// The item bases.
    pub bases: BaseCatalog<'a>,
    /// PoB's `modScalability`.
    pub scalability: &'a ModScalability,
    /// PoB's `highPrecisionMods`.
    pub precision: HighPrecision,
    /// The stat order of the unique mods' lines.
    pub stat_order: StatOrder,
    /// The affixes the bases roll.
    pub affixes: AffixCatalog<'a>,
    /// The runes and soul cores.
    pub runes: RuneCatalog<'a>,
    /// The skills implicit lines show, PoB's `characterSkillDisplayMods`.
    pub displays: &'a [SkillDisplay],
}

impl<'a> ItemData<'a> {
    /// The item data of `data`.
    #[must_use]
    pub fn new(data: &'a GameData) -> Self {
        Self {
            bases: BaseCatalog::new(data.item_bases()),
            scalability: data.mod_scalability(),
            precision: HighPrecision::from_table(data.high_precision_mods()),
            stat_order: StatOrder::new(data.item_mods()),
            affixes: AffixCatalog::new(data.item_mods()),
            runes: RuneCatalog::new(data.runes()),
            displays: data.skill_displays(),
        }
    }
}

/// Reads an item's text, finding its base in `data`'s bases and parsing its mod lines with
/// `mods`. A line `mods` has no answer for is read as one PoB cannot parse, and listed in
/// [`Item::unanswered`].
///
/// # Errors
///
/// [`ItemError::TooLarge`] and [`ItemError::TooManyLines`] for text over `limits`,
/// [`ItemError::NoBase`] when no line names a known base, [`ItemError::Budget`] when `budget`
/// runs out and [`ItemError::Parse`] when `mods` fails.
pub fn parse(
    text: &str,
    data: &ItemData<'_>,
    mods: &dyn ModSource,
    limits: &Limits,
    budget: &mut RequestBudget,
) -> Result<Item, ItemError> {
    parse::parse(text, data, mods, limits, budget)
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
