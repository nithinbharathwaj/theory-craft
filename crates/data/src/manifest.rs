//! `manifest.json`: the PoB pin, the counts and the content-addressed file list of a data
//! directory (ADR-0002 §2, §5).

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{Error, ManifestProblem};
use crate::parser::PatternList;

/// The manifest schema this crate reads and writes.
pub const SCHEMA: &str = "tc-data.v1";

/// How many hex digits of a file's sha256 its name carries.
const NAME_DIGITS: usize = 16;

/// The largest manifest [`Manifest::parse`] reads, in bytes. A manifest of schema [`SCHEMA`]
/// lists twenty-one files and is under 8 KiB.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;

/// The manifest of a data directory such as `data/pob-0ed218c5/`.
///
/// ```
/// use tc_data::{Counts, FileEntry, FileName, Manifest, ParserFiles};
///
/// let entries = |names: &[FileName]| names.iter().map(|&name| FileEntry::new(name, b"", 0)).collect();
/// let manifest = Manifest {
///     schema: tc_data::SCHEMA.to_owned(),
///     pob_commit: "0ed218c5".to_owned(),
///     pob_image: "image@sha256:00".to_owned(),
///     tree_version: "0_5".to_owned(),
///     counts: Counts::default(),
///     files: entries(&FileName::ALL),
///     parser: ParserFiles { counts: Default::default(), files: entries(&FileName::PARSER) },
/// };
/// let nodes = manifest.file(FileName::Nodes).map(|entry| entry.path.as_str());
/// assert_eq!(nodes, Some("nodes.e3b0c44298fc1c14.jsonl"));
/// assert_eq!(Manifest::parse(manifest.to_json().as_bytes())?, manifest);
/// # Ok::<(), tc_data::Error>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Always [`SCHEMA`].
    pub schema: String,
    /// The full PoB commit the data was dumped from (`harness/pob.lock.toml`).
    pub pob_commit: String,
    /// The pinned PoB test image, by digest.
    pub pob_image: String,
    /// The passive tree version of the nodes, such as `0_5`.
    pub tree_version: String,
    /// What the data holds, as the dump counted it.
    pub counts: Counts,
    /// Every data file every root loads, in [`FileName::ALL`] order.
    pub files: Vec<FileEntry>,
    /// The mod parser's tables, which only a root that parses mod lines loads.
    pub parser: ParserFiles,
}

/// The files and counts of the mod parser's tables (design note 0007 §3), listed apart from
/// [`Manifest::files`] so that a root that does not parse mod lines, such as the web app, does
/// not fetch them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParserFiles {
    /// The entries of each pattern table, as the parser dump counted them.
    pub counts: BTreeMap<PatternList, usize>,
    /// Every parser file, in [`FileName::PARSER`] order.
    pub files: Vec<FileEntry>,
}

/// The item counts a loader checks the data against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Counts {
    /// Character classes.
    pub classes: usize,
    /// Passive tree nodes.
    pub nodes: usize,
    /// Item bases.
    pub bases: usize,
    /// Unique item texts, over every list.
    pub uniques: usize,
    /// Rare item templates.
    pub rares: usize,
    /// Item mods, over every set but the runes.
    pub item_mods: usize,
    /// Runes and soul cores.
    pub runes: usize,
    /// Skills.
    pub skills: usize,
    /// Gems.
    pub gems: usize,
    /// Stats of the skill stat map.
    pub skill_stat_map: usize,
    /// Minions, the spectres included.
    pub minions: usize,
    /// Functions embedded in the data.
    pub functions: usize,
    /// Entries of the config tab's option list, sections included.
    pub config_options: usize,
}

/// One data file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileEntry {
    /// What the file holds.
    pub name: FileName,
    /// The file's path in the data directory:
    /// `[<dir>/]<stem>.<first 16 hex digits of sha256>.<ext>`.
    pub path: String,
    /// How many records (lines) the file holds.
    pub records: usize,
    /// The sha256 of the file, in lowercase hex.
    pub sha256: String,
}

/// The data files of schema [`SCHEMA`], in manifest order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileName {
    /// `data.misc` and the other tables of PoB's `Data/Misc.lua`; one record.
    Constants,
    /// PoB's `ModFlag`, `KeywordFlag` and `SkillType` tables; one record.
    Enums,
    /// The character classes and their ascendancies; one record.
    Classes,
    /// `highPrecisionMods` and `defaultHighPrecision`; one record.
    HighPrecisionMods,
    /// The passive tree's bounds, constants, groups and jewel slots; one record.
    Tree,
    /// The config tab of a new build; one record.
    ConfigDefaults,
    /// One entry of the config tab's option list per line, in PoB's order.
    ConfigOptions,
    /// One passive tree node per line, ascending by id.
    Nodes,
    /// The oracle parse table, `oracle/parse`: PoB's answer for one mod line per line, ascending
    /// by line (ADR-0002 §5).
    OracleParse,
    /// One item base per line, ascending by id.
    Bases,
    /// One unique item text per line, by list name, then in PoB's list order.
    Uniques,
    /// One rare item template text per line, in PoB's order.
    Rares,
    /// One item mod per line, by set, then id.
    ItemMods,
    /// One rune or soul core per line, ascending by name.
    Runes,
    /// One skill per line, ascending by id.
    Skills,
    /// One gem per line, ascending by id.
    Gems,
    /// One stat of the skill stat map per line, ascending by stat.
    SkillStatMap,
    /// One minion per line, the spectres included, ascending by id.
    Minions,
    /// `parser/patterns`: one entry of a parser pattern table per line, by table, then by
    /// pattern bytes.
    ParserPatterns,
    /// `parser/locals`: the module locals the parser's functions read, by name; one record.
    ParserLocals,
    /// `parser/globals`: the fields of PoB's `data` the parser's functions read that no other
    /// file holds; one record.
    ParserGlobals,
    /// One function embedded in the data per line, ascending by key (ADR-0002 §4).
    Functions,
}

impl FileName {
    /// Every file every root loads, in manifest order.
    pub const ALL: [Self; 19] = [
        Self::Constants,
        Self::Enums,
        Self::Classes,
        Self::HighPrecisionMods,
        Self::Tree,
        Self::ConfigDefaults,
        Self::ConfigOptions,
        Self::Nodes,
        Self::OracleParse,
        Self::Bases,
        Self::Uniques,
        Self::Rares,
        Self::ItemMods,
        Self::Runes,
        Self::Skills,
        Self::Gems,
        Self::SkillStatMap,
        Self::Minions,
        Self::Functions,
    ];

    /// The parser files, in manifest order.
    pub const PARSER: [Self; 3] = [
        Self::ParserPatterns,
        Self::ParserLocals,
        Self::ParserGlobals,
    ];

    /// The name the file has before its content address, such as `high_precision_mods`.
    #[must_use]
    pub fn stem(self) -> &'static str {
        match self {
            Self::Constants => "constants",
            Self::Enums => "enums",
            Self::Classes => "classes",
            Self::HighPrecisionMods => "high_precision_mods",
            Self::Tree => "tree",
            Self::ConfigDefaults => "config_defaults",
            Self::ConfigOptions => "config_options",
            Self::Nodes => "nodes",
            Self::OracleParse => "parse",
            Self::Bases => "bases",
            Self::Uniques => "uniques",
            Self::Rares => "rares",
            Self::ItemMods => "item_mods",
            Self::Runes => "runes",
            Self::Skills => "skills",
            Self::Gems => "gems",
            Self::SkillStatMap => "skill_stat_map",
            Self::Minions => "minions",
            Self::ParserPatterns => "patterns",
            Self::ParserLocals => "locals",
            Self::ParserGlobals => "globals",
            Self::Functions => "functions",
        }
    }

    /// The subdirectory of the data directory the file is in, if any, such as `oracle`.
    #[must_use]
    pub fn dir(self) -> Option<&'static str> {
        match self {
            Self::OracleParse => Some("oracle"),
            Self::ParserPatterns | Self::ParserLocals | Self::ParserGlobals => Some("parser"),
            Self::Constants
            | Self::Enums
            | Self::Classes
            | Self::HighPrecisionMods
            | Self::Tree
            | Self::ConfigDefaults
            | Self::ConfigOptions
            | Self::Nodes
            | Self::Bases
            | Self::Uniques
            | Self::Rares
            | Self::ItemMods
            | Self::Runes
            | Self::Skills
            | Self::Gems
            | Self::SkillStatMap
            | Self::Minions
            | Self::Functions => None,
        }
    }

    /// The file extension: `jsonl` for a file of many records, else `json`.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Nodes
            | Self::ConfigOptions
            | Self::OracleParse
            | Self::Bases
            | Self::Uniques
            | Self::Rares
            | Self::ItemMods
            | Self::Runes
            | Self::Skills
            | Self::Gems
            | Self::SkillStatMap
            | Self::Minions
            | Self::ParserPatterns
            | Self::Functions => "jsonl",
            Self::Constants
            | Self::Enums
            | Self::Classes
            | Self::HighPrecisionMods
            | Self::Tree
            | Self::ConfigDefaults
            | Self::ParserLocals
            | Self::ParserGlobals => "json",
        }
    }
}

impl fmt::Display for FileName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(dir) = self.dir() {
            write!(f, "{dir}/")?;
        }
        f.write_str(self.stem())
    }
}

impl FileEntry {
    /// The entry of file `name` with contents `bytes` and `records` lines.
    #[must_use]
    pub fn new(name: FileName, bytes: &[u8], records: usize) -> Self {
        let sha256 = sha256_hex(bytes);
        Self {
            path: content_path(name, &sha256),
            name,
            records,
            sha256,
        }
    }

    /// Whether `bytes` are the contents this entry describes.
    #[must_use]
    pub fn matches(&self, bytes: &[u8]) -> bool {
        sha256_hex(bytes) == self.sha256
    }
}

impl Manifest {
    /// Parses and checks a manifest: the schema is [`SCHEMA`], every [`FileName`] is listed once
    /// and in order, and each path is the content address of its sha256.
    ///
    /// # Errors
    ///
    /// [`Error::ManifestTooLarge`] if `bytes` are over [`MAX_MANIFEST_BYTES`];
    /// [`Error::ManifestSyntax`] if they are not a manifest in JSON;
    /// [`Error::Manifest`] if a check fails.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(Error::ManifestTooLarge);
        }
        let manifest: Self =
            serde_json::from_slice(bytes).map_err(|err| Error::ManifestSyntax {
                line: err.line(),
                column: err.column(),
            })?;
        manifest.check().map_err(Error::Manifest)?;
        Ok(manifest)
    }

    fn check(&self) -> Result<(), ManifestProblem> {
        if self.schema != SCHEMA {
            return Err(ManifestProblem::Schema);
        }
        let names = self.files.iter().map(|entry| entry.name);
        let parser = self.parser.files.iter().map(|entry| entry.name);
        if !names.eq(FileName::ALL) || !parser.eq(FileName::PARSER) {
            return Err(ManifestProblem::FileList);
        }
        for entry in self.files.iter().chain(&self.parser.files) {
            let hex = entry
                .sha256
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
            if entry.sha256.len() != 64
                || !hex
                || entry.path != content_path(entry.name, &entry.sha256)
            {
                return Err(ManifestProblem::ContentAddress { file: entry.name });
            }
        }
        Ok(())
    }

    /// The manifest as pretty-printed JSON with a final newline, the form a data directory
    /// commits.
    #[must_use]
    pub fn to_json(&self) -> String {
        // INVARIANT: the manifest holds only strings, integers and plain structs and lists, which
        // serde_json always serialises.
        #[expect(clippy::expect_used, reason = "serialising the manifest cannot fail")]
        let mut text = serde_json::to_string_pretty(self).expect("manifest serialises");
        text.push('\n');
        text
    }

    /// The entry of file `name`, among the files or the parser files. [`Manifest::parse`]
    /// guarantees one.
    #[must_use]
    pub fn file(&self, name: FileName) -> Option<&FileEntry> {
        self.files
            .iter()
            .chain(&self.parser.files)
            .find(|entry| entry.name == name)
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn content_path(name: FileName, sha256: &str) -> String {
    let digits = sha256.get(..NAME_DIGITS).unwrap_or(sha256);
    let file = format!("{}.{digits}.{}", name.stem(), name.extension());
    match name.dir() {
        Some(dir) => format!("{dir}/{file}"),
        None => file,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest {
            schema: SCHEMA.to_owned(),
            pob_commit: "0ed218c5".to_owned(),
            pob_image: "image@sha256:00".to_owned(),
            tree_version: "0_5".to_owned(),
            counts: Counts {
                classes: 1,
                nodes: 2,
                ..Counts::default()
            },
            files: FileName::ALL.map(entry).to_vec(),
            parser: ParserFiles {
                counts: BTreeMap::from([(PatternList::Form, 1)]),
                files: FileName::PARSER.map(entry).to_vec(),
            },
        }
    }

    fn entry(name: FileName) -> FileEntry {
        FileEntry::new(name, name.stem().as_bytes(), 1)
    }

    fn parse_edited(edit: impl FnOnce(&mut Manifest)) -> Result<Manifest, Error> {
        let mut edited = manifest();
        edit(&mut edited);
        Manifest::parse(edited.to_json().as_bytes())
    }

    #[test]
    fn file_entry_new_names_the_file_by_its_sha256() {
        let entry = FileEntry::new(FileName::HighPrecisionMods, b"abc", 1);
        let sha256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(entry.sha256, sha256);
        assert_eq!(entry.path, "high_precision_mods.ba7816bf8f01cfea.json");
        assert!(entry.matches(b"abc"));
        assert!(!entry.matches(b"abd"));
        let oracle = FileEntry::new(FileName::OracleParse, b"abc", 1);
        assert_eq!(oracle.path, "oracle/parse.ba7816bf8f01cfea.jsonl");
        assert_eq!(FileName::OracleParse.to_string(), "oracle/parse");
        let locals = FileEntry::new(FileName::ParserLocals, b"abc", 1);
        assert_eq!(locals.path, "parser/locals.ba7816bf8f01cfea.json");
    }

    #[test]
    fn parse_manifest_that_breaks_its_schema_is_an_error() {
        type Edit = fn(&mut Manifest);
        let cases: [(&str, Edit, ManifestProblem); 9] = [
            (
                "other schema",
                |m| m.schema = "tc-data.v0".to_owned(),
                ManifestProblem::Schema,
            ),
            (
                "a file missing",
                |m| drop(m.files.pop()),
                ManifestProblem::FileList,
            ),
            (
                "files out of order",
                |m| m.files.swap(0, 1),
                ManifestProblem::FileList,
            ),
            (
                "a file listed twice",
                |m| m.files.push(m.files[5].clone()),
                ManifestProblem::FileList,
            ),
            (
                "a parser file missing",
                |m| drop(m.parser.files.pop()),
                ManifestProblem::FileList,
            ),
            (
                "a parser file among the files",
                |m| {
                    let patterns = m.parser.files.remove(0);
                    m.files.push(patterns);
                },
                ManifestProblem::FileList,
            ),
            (
                "parser path not the content address",
                |m| m.parser.files[2].path = "parser/globals.json".to_owned(),
                ManifestProblem::ContentAddress {
                    file: FileName::ParserGlobals,
                },
            ),
            (
                "path not the content address",
                |m| m.files[1].path = "enums.json".to_owned(),
                ManifestProblem::ContentAddress {
                    file: FileName::Enums,
                },
            ),
            (
                "uppercase sha256",
                |m| {
                    let entry = &mut m.files[2];
                    entry.sha256 = entry.sha256.to_uppercase();
                    entry.path = content_path(entry.name, &entry.sha256);
                },
                ManifestProblem::ContentAddress {
                    file: FileName::Classes,
                },
            ),
        ];
        for (case, edit, want) in cases {
            let err = parse_edited(edit).unwrap_err();
            assert!(
                matches!(err, Error::Manifest(got) if got == want),
                "{case}: {err}"
            );
        }
    }

    #[test]
    fn parse_manifest_over_the_size_cap_is_an_error() {
        let json = manifest().to_json();
        let at_cap = format!("{json}{}", " ".repeat(MAX_MANIFEST_BYTES - json.len()));
        let over_cap = format!("{at_cap} ");
        let err = Manifest::parse(over_cap.as_bytes()).unwrap_err();
        assert!(matches!(err, Error::ManifestTooLarge), "{err}");
        assert!(Manifest::parse(at_cap.as_bytes()).is_ok());
    }

    #[test]
    fn parse_text_not_of_the_manifest_shape_is_a_syntax_error() {
        let extra_field = manifest().to_json().replacen('{', r#"{"extra":1,"#, 1);
        for text in ["", "{", extra_field.as_str()] {
            let err = Manifest::parse(text.as_bytes()).unwrap_err();
            assert!(matches!(err, Error::ManifestSyntax { .. }), "{text}: {err}");
        }
    }
}
