//! Composition root for the web build: wires data, a `ModSource` and the engine for WASM.
//!
//! Contains no domain logic. [`calculate`] reads a build code or build XML and runs
//! [`tc_engine::calculate`] on it with the mod source it is given: the data's oracle parse table,
//! which the exported `Engine` uses, or a [`RustModParser`] over [`Rules`] (ADR-0001 §8).
//! Results and errors cross the boundary as JSON: [`calculation_json`] and [`Error::to_json`]
//! write it, and on `wasm32` the exported `Engine` class hands it to
//! JavaScript as plain objects (design note 0005). [`tree_geometry_json`] writes the passive
//! tree's node positions and edges for the tree renderer, [`tree_json`] the whole tree it draws,
//! and [`edit_json`] and [`path_json`] the tree screen's pathing.
//!
//! ```
//! use tc_build::BuildError;
//! use tc_wasm::Error;
//!
//! assert_eq!(
//!     Error::Build(BuildError::TooDeep { max: 64 }).to_json(),
//!     r#"{"source":"build","error":{"kind":"TooDeep","max":64}}"#,
//! );
//! ```

#![deny(clippy::indexing_slicing)]

mod error;
mod geometry;
#[cfg(target_arch = "wasm32")]
mod js;
mod json;
mod pathing;
mod tree;

pub use error::Error;
pub use geometry::tree_geometry_json;
#[cfg(target_arch = "wasm32")]
pub use js::Engine;
pub use json::{calculation_json, explanation_json, items_json};
pub use pathing::{TreeEdit, edit_json, path_json};
pub use tc_modparser::{Rules, RustModParser};
pub use tree::{TREE_VERSION, tree_json};

use tc_build::{Build, Limits, decode};
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;
use tc_engine::{Calculation, Contribution};
use tc_item::{
    AffixCatalog, BaseCatalog, HighPrecision, Item, ItemData, ItemError, RuneCatalog, StatOrder,
};

/// A build as the user gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildInput<'a> {
    /// Build XML, as PoB writes it.
    Xml(&'a str),
    /// A build code: build XML compressed and base64-encoded.
    Code(&'a str),
}

/// Calculates the build `input` on `data` within `budget`, parsing mod lines with `mods`: the
/// data's oracle parse table in oracle mode, a parser in parser mode. Decoding and parsing are bounded by [`Limits::default`], and the one
/// `budget` meters the whole request: import, setup, the schedule and the projection.
///
/// # Errors
///
/// [`Error::Build`] when the code or XML is rejected or exhausts the budget; [`Error::Calc`]
/// when the calculation stops.
pub fn calculate(
    data: &GameData,
    mods: &dyn ModSource,
    input: BuildInput<'_>,
    budget: &mut RequestBudget,
) -> Result<Calculation, Error> {
    let build = read_build(input, budget)?;
    tc_engine::calculate(&build, data, mods, budget).map_err(Error::Calc)
}

fn read_build(input: BuildInput<'_>, budget: &mut RequestBudget) -> Result<Build, Error> {
    let limits = Limits::default();
    match input {
        BuildInput::Xml(xml) => Build::from_xml(xml.as_bytes(), &limits, budget),
        BuildInput::Code(code) => {
            decode(code, &limits, budget).and_then(|xml| Build::from_xml(&xml, &limits, budget))
        }
    }
    .map_err(Error::Build)
}

/// Calculates the build `input` as [`calculate`] does, then explains the player's output stat
/// `stat` with [`Calculation::explain`]: `None` when the stat cannot be explained yet.
///
/// # Errors
///
/// As [`calculate`]; [`Error::Calc`] when the breakdown's query stops.
pub fn explain(
    data: &GameData,
    mods: &dyn ModSource,
    input: BuildInput<'_>,
    stat: &str,
    budget: &mut RequestBudget,
) -> Result<Option<Vec<Contribution>>, Error> {
    calculate(data, mods, input, budget)?
        .explain(stat, budget)
        .map_err(Error::Calc)
}

/// Reads each of `texts` as item text, as a build or a paste holds it, with [`tc_item::parse`]
/// on `data`'s bases and its oracle parse table, each within its own [`RequestBudget::default`]
/// and [`tc_item::Limits::default`].
#[must_use]
pub fn read_items<T: AsRef<str>>(data: &GameData, texts: &[T]) -> Vec<Result<Item, ItemError>> {
    let items = ItemData {
        bases: BaseCatalog::new(data.item_bases()),
        scalability: data.mod_scalability(),
        precision: HighPrecision::from_table(data.high_precision_mods()),
        stat_order: StatOrder::new(data.item_mods()),
        affixes: AffixCatalog::new(data.item_mods()),
        runes: RuneCatalog::new(data.runes()),
    };
    let limits = tc_item::Limits::default();
    texts
        .iter()
        .map(|text| {
            let budget = &mut RequestBudget::default();
            tc_item::parse(text.as_ref(), &items, data.oracle(), &limits, budget)
        })
        .collect()
}
