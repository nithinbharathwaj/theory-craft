use tc_core::budget::BudgetExceeded;
use tc_luapat::PatError;

/// Why the rules could not be compiled or a line could not be scanned.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A table pattern is malformed or nests too deep, so matching it could raise.
    #[error("pattern {pattern:?} is rejected")]
    Pattern {
        /// The rejected pattern.
        pattern: Box<str>,
        /// What matching it would raise.
        #[source]
        source: PatError,
    },
    /// A table's literals could not be built into its prefilter automaton.
    #[error("build prefilter automaton")]
    Prefilter(#[source] aho_corasick::BuildError),
    /// The prefilter automaton could not search a line.
    #[error("search prefilter automaton")]
    PrefilterSearch(#[source] aho_corasick::MatchError),
    /// Two handlers bind the same function of the parser tables.
    #[error("two handlers bind {key}")]
    DuplicateBinding {
        /// The function's key.
        key: Box<str>,
    },
    /// The request budget ran out.
    #[error(transparent)]
    Budget(#[from] BudgetExceeded),
    /// The parser tables, skills or gems of the game data did not load.
    #[error("load parser data")]
    Data(#[source] Box<tc_data::Error>),
    /// A mod name could not be interned: its namespace is full.
    #[error("intern mod name")]
    Intern(#[source] tc_core::Error),
}

impl From<tc_core::Error> for Error {
    fn from(error: tc_core::Error) -> Self {
        match error {
            tc_core::Error::BudgetExceeded(exceeded) => Self::Budget(exceeded),
            error => Self::Intern(error),
        }
    }
}

impl From<tc_data::Error> for Error {
    fn from(error: tc_data::Error) -> Self {
        Self::Data(Box::new(error))
    }
}

impl Error {
    /// What `pattern` raised: the budget it ran out of, or the pattern rejected.
    pub(crate) fn pattern(pattern: &str, source: PatError) -> Self {
        match source {
            PatError::Budget(exceeded) => Self::Budget(exceeded),
            source => Self::Pattern {
                pattern: pattern.into(),
                source,
            },
        }
    }
}
