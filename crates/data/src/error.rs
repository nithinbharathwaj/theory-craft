//! The crate's error type.

use std::fmt;

use tc_core::canon::TypedPath;

use crate::manifest::FileName;
use crate::parser::PatternList;

/// Why game data did not load.
///
/// No variant carries data text: a problem is named by file, record and typed path.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The manifest is over [`MAX_MANIFEST_BYTES`](crate::MAX_MANIFEST_BYTES).
    #[error("manifest is over the size cap")]
    ManifestTooLarge,
    /// The manifest is not JSON of the manifest's shape.
    #[error("manifest does not parse (line {line}, column {column})")]
    ManifestSyntax {
        /// One-based line of the problem.
        line: usize,
        /// One-based column of the problem.
        column: usize,
    },
    /// The manifest parses but breaks a rule of its schema.
    #[error("manifest is invalid: {0}")]
    Manifest(ManifestProblem),
    /// No bytes were given for a file the manifest lists.
    #[error("{file} file is missing")]
    MissingFile {
        /// The missing file.
        file: FileName,
    },
    /// A file's bytes do not have the sha256 the manifest lists.
    #[error("{file} file does not match its sha256")]
    Digest {
        /// The file whose bytes differ.
        file: FileName,
    },
    /// A file holds another number of records than the manifest lists.
    #[error("{file} file has {found} records; the manifest lists {listed}")]
    Records {
        /// The file.
        file: FileName,
        /// Records in the file.
        found: usize,
        /// Records in the manifest.
        listed: usize,
    },
    /// A record does not hold what its file must.
    #[error("{file} record {record} at \"{path}\": {problem}")]
    Record {
        /// The file.
        file: FileName,
        /// The one-based record (line) number.
        record: usize,
        /// Where in the record the problem is; empty for the whole record.
        path: TypedPath,
        /// What is wrong there.
        problem: RecordProblem,
    },
    /// The tree file's `treeVersion` is not the manifest's `tree_version`.
    #[error("tree file is not of the manifest's tree version")]
    TreeVersion,
    /// The data holds another number of items than the manifest counts.
    #[error("data has {found} {counted}; the manifest counts {listed}")]
    Count {
        /// What was counted.
        counted: Counted,
        /// Items in the data.
        found: usize,
        /// Items in the manifest.
        listed: usize,
    },
}

/// The schema rule a manifest breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ManifestProblem {
    /// The schema is not [`SCHEMA`](crate::SCHEMA).
    #[error("unknown schema")]
    Schema,
    /// The files are not exactly every [`FileName`], once each, in order.
    #[error("the file list is not every data file once, in order")]
    FileList,
    /// A file's sha256 is not 64 lowercase hex digits, or its path is not the content address
    /// of that sha256.
    #[error("{file} is not listed under its content address")]
    ContentAddress {
        /// The file.
        file: FileName,
    },
}

/// What is wrong in a record.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RecordProblem {
    /// The record is not a canon document (crosscheck.md §3).
    #[error("not canon")]
    Canon(#[source] tc_core::Error),
    /// A required field is absent.
    #[error("missing field")]
    MissingField,
    /// A field the record does not have.
    #[error("unexpected field")]
    UnexpectedField,
    /// A field holds the wrong kind of value.
    #[error("wrong value type")]
    WrongType,
    /// A node type this crate does not know.
    #[error("unknown node type")]
    UnknownNodeKind,
    /// A node id that is not above the previous record's.
    #[error("node ids are not ascending")]
    NodeOrder,
    /// An oracle parse line that is not above the previous record's, by bytes.
    #[error("oracle lines are not ascending")]
    LineOrder,
    /// A record whose key (a skill or gem id, or a stat) is not above the previous record's, by
    /// bytes.
    #[error("keys are not ascending")]
    KeyOrder,
    /// A node's computed options and its tree options differ in number.
    #[error("option count differs from the tree's")]
    OptionCount,
    /// A multiple-choice variant node with two options of one effect id.
    #[error("repeated effect id")]
    RepeatedEffect,
    /// A gem whose game id another gem has.
    #[error("repeated game id")]
    RepeatedGameId,
    /// A class id that no class has.
    #[error("unknown class")]
    UnknownClass,
    /// A node placed on an orbit, or at an index of it, that the tree does not have.
    #[error("orbit or orbit index is not in the tree")]
    UnknownOrbit,
    /// A mod table that is not a valid mod.
    #[error("invalid mod")]
    Mod(#[source] tc_core::Error),
    /// A form name that is not one of PoB's mod forms.
    #[error("unknown form")]
    UnknownForm,
    /// An oracle line origin that is not `tree`, `fixture`, `forms` or `bindings`.
    #[error("unknown oracle origin")]
    UnknownOrigin,
    /// A pattern that is not above the previous one of its table, by bytes.
    #[error("patterns are not ascending")]
    PatternOrder,
    /// A function marker with no record in the functions file.
    #[error("function has no record")]
    NoFunctionRecord,
    /// A record that lacks a field its file's type reads, or holds it with the wrong type.
    #[error("record does not have the shape of its file")]
    Shape(#[source] serde_json::Error),
}

/// An item count of [`Counts`](crate::Counts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Counted {
    /// Character classes.
    Classes,
    /// Passive tree nodes.
    Nodes,
    /// Item bases.
    Bases,
    /// Unique item texts.
    Uniques,
    /// Rare item templates.
    Rares,
    /// Item mods.
    ItemMods,
    /// Runes and soul cores.
    Runes,
    /// Skills.
    Skills,
    /// Gems.
    Gems,
    /// Stats of the skill stat map.
    SkillStatMap,
    /// Minions.
    Minions,
    /// Functions embedded in the data.
    Functions,
    /// Entries of the config tab's option list.
    ConfigOptions,
    /// Entries of a parser pattern table.
    ParserEntries(PatternList),
}

impl fmt::Display for Counted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Classes => "classes",
            Self::Nodes => "nodes",
            Self::Bases => "item bases",
            Self::Uniques => "uniques",
            Self::Rares => "rare templates",
            Self::ItemMods => "item mods",
            Self::Runes => "runes",
            Self::Skills => "skills",
            Self::Gems => "gems",
            Self::SkillStatMap => "skill stat map stats",
            Self::Minions => "minions",
            Self::Functions => "embedded functions",
            Self::ConfigOptions => "config option entries",
            Self::ParserEntries(list) => return write!(f, "{} entries", list.pob_name()),
        })
    }
}
