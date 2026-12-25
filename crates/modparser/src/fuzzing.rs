//! The committed rules, cold and through a [`ParseCache`], for the fuzz target.

use tc_core::{ParseResult, RequestBudget};
use tc_data::{GameData, ParserTables};

use crate::driver::parse_line;
use crate::handlers::GemData;
use crate::{Error, ParseCache, Rules};

/// Why the rules could not be built.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    /// The game data handlers read did not load.
    #[error("load gem data")]
    Data(#[source] tc_data::Error),
    /// The tables did not compile.
    #[error("compile rules")]
    Rules(#[source] Error),
}

/// Compiled rules and a cache over them.
#[derive(Debug)]
pub struct Parser {
    rules: Rules,
    cache: ParseCache,
}

impl Parser {
    /// Compiles `tables` with the gems of `data`.
    ///
    /// # Errors
    ///
    /// [`SetupError`] when either fails.
    pub fn new(data: &GameData, tables: ParserTables) -> Result<Self, SetupError> {
        let gems = GemData::new(data).map_err(SetupError::Data)?;
        let (rules, _) = Rules::compile(tables, gems).map_err(SetupError::Rules)?;
        Ok(Self {
            rules,
            cache: ParseCache::new(),
        })
    }

    /// The answer for `line`, parsed from the tables.
    ///
    /// # Errors
    ///
    /// [`Error::Budget`] when the budget runs out.
    pub fn parse_cold(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, Error> {
        parse_line(&self.rules, line, budget)
    }

    /// The answer for `line`, through the cache.
    ///
    /// # Errors
    ///
    /// [`Error::Budget`] when the budget runs out.
    pub fn parse_cached(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, Error> {
        self.cache.parse(&self.rules, line, budget)
    }
}
