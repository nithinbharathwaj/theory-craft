//! Rule engine over PoB's parser tables: the special-handler registry, its combinators and
//! [`RustModParser`].
//!
//! Only the composition roots (`tc-wasm`, `tc-cli`, `tc-crosscheck`) may depend on it.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]

mod assemble;
mod cache;
mod driver;
mod error;
#[cfg(feature = "oracle-fallback")]
mod fallback;
mod forms;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
mod handlers;
mod jewel;
mod line;
mod pipeline;
mod scan;
mod table;
mod tag;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod todo;

use std::collections::{BTreeMap, BTreeSet};

use tc_core::model::Modifier;
use tc_data::{Entry, FlagType, Form, Fragment, GameData, NameEntry, ParserTables, PatternTable};
use tc_luapat::Search;

pub use cache::ParseCache;
pub use driver::RustModParser;
pub use error::Error;
#[cfg(feature = "oracle-fallback")]
pub use fallback::OracleFallback;
pub use handlers::{
    BindingState, FRAGMENTS, FunctionCoverage, HandlerCoverage, handler_group, special_group,
};

use crate::handlers::{BindingReport, Bound, FragmentHandler, GemData, Registry, SpecialHandler};
use crate::jewel::Jewel;
use crate::table::CompiledTable;

/// Whether this build answers the lines the parser cannot from the oracle parse table: the
/// `oracle-fallback` feature, which parser-mode correctness runs never enable.
pub const ORACLE_FALLBACK: bool = cfg!(feature = "oracle-fallback");

/// The parser tables `parseMod` reads, compiled for scanning.
#[derive(Debug)]
pub struct Rules {
    pub(crate) jewel_funcs: CompiledTable<Jewel>,
    pub(crate) unsupported: BTreeSet<Box<[u8]>>,
    pub(crate) specials: CompiledTable<Bound<Box<[Modifier]>, dyn SpecialHandler>>,
    pub(crate) pre_flags: CompiledTable<Bound<Fragment, dyn FragmentHandler>>,
    pub(crate) pre_skill_names: CompiledTable<Fragment>,
    pub(crate) forms: CompiledTable<Form>,
    pub(crate) mod_tags: CompiledTable<Bound<Fragment, dyn FragmentHandler>>,
    pub(crate) skill_names: CompiledTable<Fragment>,
    pub(crate) penetrations: CompiledTable<NameEntry>,
    pub(crate) base_costs: CompiledTable<NameEntry>,
    pub(crate) costs: CompiledTable<NameEntry>,
    pub(crate) flag_types: CompiledTable<FlagType>,
    pub(crate) mod_names: CompiledTable<NameEntry>,
    pub(crate) mod_flags: CompiledTable<Fragment>,
    pub(crate) suffixes: CompiledTable<Box<str>>,
    pub(crate) regens: BTreeMap<Box<str>, NameEntry>,
    pub(crate) degens: BTreeMap<Box<str>, NameEntry>,
    pub(crate) damage_types: BTreeMap<Box<str>, Box<str>>,
    pub(crate) status_effects: BTreeMap<Box<str>, Box<str>>,
    /// The tables themselves, which handlers read.
    pub(crate) tables: ParserTables,
    /// The skills and gems handlers read.
    pub(crate) gems: GemData,
}

impl Rules {
    /// Loads the parser tables of `data`'s manifest through `file`, which maps a listed path to
    /// its bytes, and compiles them with the skills and gems of `data`.
    ///
    /// # Errors
    ///
    /// [`Error::Data`] when the tables or gems do not load; the errors of compiling them
    /// otherwise.
    pub fn load<'f>(
        data: &GameData,
        file: impl Fn(&str) -> Option<&'f [u8]>,
    ) -> Result<Self, Error> {
        let tables = ParserTables::load(data.manifest(), file)?;
        let gems = GemData::new(data)?;
        Ok(Self::compile(tables, gems)?.0)
    }

    /// The parser tables the rules were compiled from.
    #[must_use]
    pub fn tables(&self) -> &ParserTables {
        &self.tables
    }

    /// Which functions of the tables a current handler binds, by handler group; `sections` are
    /// the first and last lines of the `parser_sections.toml` sections.
    ///
    /// # Errors
    ///
    /// [`Error::DuplicateBinding`] when two handlers bind one function.
    pub fn handler_coverage(&self, sections: &[(u64, u64)]) -> Result<HandlerCoverage, Error> {
        handlers::coverage(&self.tables, sections)
    }

    /// Compiles every table `parseMod` scans, each the way PoB's `scan` reads it, and binds
    /// every function entry to its handler, which reads `gems`; reports the functions left
    /// without one.
    ///
    /// # Errors
    ///
    /// [`Error::Pattern`] for a pattern matching could raise; [`Error::Prefilter`] when a
    /// table's prefilter cannot be built; [`Error::DuplicateBinding`] when two handlers bind
    /// one function.
    pub(crate) fn compile(
        tables: ParserTables,
        gems: GemData,
    ) -> Result<(Self, BindingReport), Error> {
        let mut registry = Registry::all(&tables)?;
        let specials = bind(&tables.specials, |entry| registry.special(entry))?;
        let pre_flags = bind(&tables.pre_flags, |entry| registry.fragment(entry))?;
        let mod_tags = bind(&tables.mod_tags, |entry| registry.fragment(entry))?;
        let jewel_funcs = (tables.jewel_funcs.entries().iter())
            .map(|(key, jewel)| {
                let returns = registry.jewel(key, &jewel.func);
                (
                    key.clone(),
                    Jewel::new(&jewel.kind, &jewel.func.site, returns),
                )
            })
            .collect();
        let report = registry.finish();
        let rules = Self {
            jewel_funcs: CompiledTable::new(jewel_funcs, Search::Pattern)?,
            unsupported: (tables.unsupported.entries().iter())
                .filter(|(_, unsupported)| *unsupported)
                .map(|(key, _)| Box::from(key.as_bytes()))
                .collect(),
            specials,
            pre_flags,
            pre_skill_names: compile(&tables.pre_skill_names, Search::Pattern)?,
            forms: compile(&tables.forms, Search::Pattern)?,
            mod_tags,
            skill_names: compile(&tables.skill_names, Search::Pattern)?,
            penetrations: compile(&tables.penetrations, Search::Plain)?,
            base_costs: compile(&tables.base_costs, Search::Plain)?,
            costs: compile(&tables.costs, Search::Plain)?,
            flag_types: compile(&tables.flag_types, Search::Pattern)?,
            mod_names: compile(&tables.mod_names, Search::Plain)?,
            mod_flags: compile(&tables.mod_flags, Search::Plain)?,
            suffixes: compile(&tables.suffixes, Search::Plain)?,
            regens: lookup(&tables.regens),
            degens: lookup(&tables.degens),
            damage_types: lookup(&tables.damage_types),
            status_effects: lookup(&tables.status_effects),
            tables,
            gems,
        };
        Ok((rules, report))
    }
}

fn compile<V: Clone>(table: &PatternTable<V>, search: Search) -> Result<CompiledTable<V>, Error> {
    CompiledTable::new(lookup(table), search)
}

/// A table whose entries may be functions, compiled for pattern scans with each entry bound.
fn bind<V, B>(
    table: &PatternTable<Entry<V>>,
    mut bound: impl FnMut(&Entry<V>) -> B,
) -> Result<CompiledTable<B>, Error> {
    let entries = (table.entries().iter())
        .map(|(pattern, entry)| (pattern.clone(), bound(entry)))
        .collect();
    CompiledTable::new(entries, Search::Pattern)
}

/// A table PoB indexes by key rather than scans.
fn lookup<V: Clone>(table: &PatternTable<V>) -> BTreeMap<Box<str>, V> {
    table.entries().iter().cloned().collect()
}
