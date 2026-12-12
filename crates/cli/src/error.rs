//! The errors of the `tc` commands that read a checkout.

use std::io;
use std::path::PathBuf;

use tc_build::BuildError;
use tc_engine::CalcError;

/// Why a `tc` command stopped. The `Display` of each variant says what the command was
/// doing; the source chain says why.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CliError {
    /// No directory at or above the start holds a theory-craft checkout.
    #[error("no theory-craft checkout at or above {}", start.display())]
    NoWorkspace {
        /// Where the search started.
        start: PathBuf,
    },
    /// The checkout does not hold exactly one game data directory.
    #[error("expected one game data directory data/pob-*, found {found}")]
    DataDir {
        /// How many were found.
        found: usize,
    },
    /// A file or directory could not be read.
    #[error("reading {}", path.display())]
    Io {
        /// The path.
        path: PathBuf,
        /// What the system reported.
        #[source]
        source: io::Error,
    },
    /// The argument names no committed L4 fixture.
    #[error("no L4 fixture {id}")]
    NoFixture {
        /// An excerpt of the argument.
        id: String,
    },
    /// A file of the checkout does not load.
    #[error("loading {what}")]
    Corpus {
        /// The file.
        what: String,
        /// Why it does not load.
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    /// The build code or XML is rejected.
    #[error("reading the build")]
    Build(#[source] BuildError),
    /// The calculation stopped.
    #[error("calculating the build")]
    Calc(#[source] CalcError),
}

impl CliError {
    /// The error and each of its sources, joined by `: `. A source whose message already ends
    /// the text is left out: some errors repeat their source in their own message.
    #[must_use]
    pub fn chain(&self) -> String {
        let mut message = self.to_string();
        let mut source = std::error::Error::source(self);
        while let Some(cause) = source {
            let cause_text = cause.to_string();
            if !message.ends_with(&cause_text) {
                message.push_str(": ");
                message.push_str(&cause_text);
            }
            source = cause.source();
        }
        message
    }

    /// A [`CliError::Corpus`] for `what`.
    pub(crate) fn corpus(
        what: impl Into<String>,
        source: impl Into<Box<dyn std::error::Error + Send + Sync>>,
    ) -> Self {
        Self::Corpus {
            what: what.into(),
            source: source.into(),
        }
    }
}
