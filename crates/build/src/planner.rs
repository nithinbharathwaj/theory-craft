//! GGG BuildPlanner `.build` files (design note 0037).

mod import;
mod json;
mod read;

pub use import::{
    AscendancyWarning, Draft, ImportedGem, ImportedGroup, PlannerImport, Warnings, draft,
};
pub use read::{File, Passive, Skill, Value, WeaponSetChoice, read};

/// Why a BuildPlanner file was rejected. Carries no input text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PlannerFault {
    /// The file is larger than [`Limits::max_planner_bytes`](crate::Limits::max_planner_bytes).
    #[error("planner file is over the {max}-byte limit")]
    TooLarge {
        /// The limit.
        max: usize,
    },
    /// The file does not decode as JSON in dkjson's grammar.
    #[error("planner file is not valid JSON")]
    NotJson,
    /// The file's first value is not an array or object.
    #[error("planner file does not hold a build")]
    NotABuild,
    /// Arrays and objects nest deeper than [`Limits::max_depth`](crate::Limits::max_depth).
    #[error("planner file nests deeper than {max}")]
    TooDeep {
        /// The limit.
        max: usize,
    },
    /// The arrays and objects set more than
    /// [`Limits::max_planner_entries`](crate::Limits::max_planner_entries) members.
    #[error("planner file has more than {max} entries")]
    TooManyEntries {
        /// The limit.
        max: usize,
    },
    /// A decoded string is larger than [`Limits::max_text_bytes`](crate::Limits::max_text_bytes).
    #[error("planner file has a string over the {max}-byte limit")]
    TextTooLarge {
        /// The limit.
        max: usize,
    },
    /// A passive's weapon set is a number other than 0 to 3.
    #[error("planner file has an unsupported weapon set")]
    WeaponSet,
}
