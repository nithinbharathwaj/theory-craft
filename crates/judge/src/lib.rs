//! The comparator side of the differential suite: the driver protocol, plan and results, the
//! record comparison under a tolerance, the protected inventory, records and the baseline rules
//! (docs/design/crosscheck.md). The gate judges with this crate alone, so it depends only on
//! `tc-canon`.

#![forbid(unsafe_code)]

pub mod baseline;
pub mod compare;
pub mod driver;
pub mod inventory;
pub mod l4;
pub mod live;
pub mod records;
pub mod score;
pub mod tolerance;

/// Errors of the comparator side of the crosscheck. Values taken from untrusted input appear only as
/// [`driver::excerpt`]s.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A document does not parse as its schema.
    #[error("{what} does not match its schema: {source}")]
    Schema {
        /// The document, for example `plan.json`.
        what: &'static str,
        /// The parser error.
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    /// A document, file or frame is larger than its cap.
    #[error("{what} is {len} bytes, over the cap of {cap}")]
    TooLarge {
        /// What was too large.
        what: &'static str,
        /// Its size in bytes, or the cap plus one if it was not read to the end.
        len: u64,
        /// The cap in bytes.
        cap: u64,
    },
    /// A stream ended in the middle of `what`.
    #[error("truncated {what}")]
    Truncated {
        /// The part that was cut short.
        what: &'static str,
    },
    /// A field holds a value outside its allowed form.
    #[error("invalid {field}: {value:?}")]
    Invalid {
        /// The field.
        field: &'static str,
        /// An excerpt of the rejected value.
        value: String,
    },
    /// Two things that must agree do not.
    #[error("mismatch: {0}")]
    Mismatch(Mismatch),
    /// The PR's head or base moved since the plan; no status may be published.
    #[error("stale run: {field} was {planned}, is now {current}")]
    Stale {
        /// `head_sha` or `base_sha`.
        field: &'static str,
        /// An excerpt of the value recorded in the plan.
        planned: String,
        /// An excerpt of the value observed now.
        current: String,
    },
    /// A tolerance document, or a comparison under it, is rejected.
    #[error(transparent)]
    Config(#[from] tolerance::ConfigError),
    /// The game data does not load.
    #[error("game data does not load: {0}")]
    Data(Box<dyn std::error::Error + Send + Sync>),
    /// A file system operation failed.
    #[error("{context}: {source}")]
    Io {
        /// What was being done.
        context: String,
        /// The I/O error.
        source: std::io::Error,
    },
}

/// The ways a plan, its results, its run and its candidate can disagree. Ids are excerpts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Mismatch {
    /// The results answer a different `plan.json`.
    #[error("results answer a different plan")]
    PlanHash,
    /// The results carry a different run identity than the plan.
    #[error("results carry a different identity")]
    Identity,
    /// The results hold an item the plan did not select.
    #[error("extra item {0:?}")]
    ExtraItem(String),
    /// The results hold an item twice.
    #[error("duplicate item {0:?}")]
    DuplicateItem(String),
    /// The results lack a planned item.
    #[error("missing item {0:?}")]
    MissingItem(String),
    /// The plan belongs to another repository or workflow run.
    #[error("the plan belongs to another repository or run")]
    OtherRun,
    /// The plan comes from a later attempt than the one evaluating it.
    #[error("plan attempt {planned} is later than the current attempt {current}")]
    LaterAttempt {
        /// The plan's attempt.
        planned: u32,
        /// The current attempt.
        current: u32,
    },
    /// A staged file's content does not match its planned sha256.
    #[error("staged file {0:?} does not match its sha256")]
    StagedFileDigest(String),
    /// A response echoes another id than the one requested.
    #[error("response for {0:?}")]
    ResponseId(String),
}

impl Error {
    /// Whether this error means "stale, publish nothing" rather than "rejected".
    #[must_use]
    pub fn is_stale(&self) -> bool {
        matches!(self, Self::Stale { .. })
    }

    /// [`Error::Invalid`] for `field`, holding an excerpt of `value`.
    #[must_use]
    pub fn invalid(field: &'static str, value: &str) -> Self {
        Self::Invalid {
            field,
            value: driver::excerpt(value),
        }
    }

    /// [`Error::Io`] while doing `context`.
    #[must_use]
    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }
}
