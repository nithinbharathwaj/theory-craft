//! Rule engine over PoB's parser tables: the special-handler registry, its combinators and
//! `RustModParser`.
//!
//! Only the composition roots (`tc-wasm`, `tc-cli`, `tc-crosscheck`) may depend on it.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]

mod assemble;
mod driver;
mod error;
mod forms;
mod line;
mod pipeline;
mod scan;
mod table;
#[cfg(test)]
mod testing;

use std::collections::{BTreeMap, BTreeSet};

use tc_core::model::Modifier;
use tc_data::{Entry, FlagType, Form, Fragment, NameEntry, ParserTables, PatternTable};
use tc_luapat::Search;

pub use error::Error;

use crate::table::CompiledTable;

/// The parser tables `parseMod` reads, compiled for scanning.
#[derive(Debug)]
pub(crate) struct Rules {
    pub(crate) jewel_funcs: CompiledTable<()>,
    pub(crate) unsupported: BTreeSet<Box<[u8]>>,
    pub(crate) specials: CompiledTable<Entry<Box<[Modifier]>>>,
    pub(crate) pre_flags: CompiledTable<Entry<Fragment>>,
    pub(crate) pre_skill_names: CompiledTable<Fragment>,
    pub(crate) forms: CompiledTable<Form>,
    pub(crate) mod_tags: CompiledTable<Entry<Fragment>>,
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
}

impl Rules {
    /// Compiles every table `parseMod` scans, each the way PoB's `scan` reads it.
    ///
    /// # Errors
    ///
    /// [`Error::Pattern`] for a pattern matching could raise; [`Error::Prefilter`] when a
    /// table's prefilter cannot be built.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "RustModParser (design note 0007 §4.1) compiles the loaded tables"
        )
    )]
    pub(crate) fn compile(tables: &ParserTables) -> Result<Self, Error> {
        let jewel_funcs = tables.jewel_funcs.entries().iter();
        Ok(Self {
            jewel_funcs: CompiledTable::new(
                jewel_funcs.map(|(key, _)| (key.clone(), ())).collect(),
                Search::Pattern,
            )?,
            unsupported: (tables.unsupported.entries().iter())
                .filter(|(_, unsupported)| *unsupported)
                .map(|(key, _)| Box::from(key.as_bytes()))
                .collect(),
            specials: compile(&tables.specials, Search::Pattern)?,
            pre_flags: compile(&tables.pre_flags, Search::Pattern)?,
            pre_skill_names: compile(&tables.pre_skill_names, Search::Pattern)?,
            forms: compile(&tables.forms, Search::Pattern)?,
            mod_tags: compile(&tables.mod_tags, Search::Pattern)?,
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
        })
    }
}

fn compile<V: Clone>(table: &PatternTable<V>, search: Search) -> Result<CompiledTable<V>, Error> {
    CompiledTable::new(lookup(table), search)
}

/// A table PoB indexes by key rather than scans.
fn lookup<V: Clone>(table: &PatternTable<V>) -> BTreeMap<Box<str>, V> {
    table.entries().iter().cloned().collect()
}
