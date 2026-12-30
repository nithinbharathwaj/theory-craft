//! Turns the raw PoB data dump and the L1 parse corpus into the committed `data/` tree.
//!
//! [`generate`] reads the dump that `harness/lua/dump_data.lua` writes
//! (`docs/design/crosscheck.md` §15) and the parser dump that `harness/lua/dump_parser.lua`
//! writes, each through a caller-supplied reader, and the L1 parse corpus that
//! `harness/lua/gen_l1.lua` writes (§8.3), checks them, and returns the files of
//! `data/pob-<sha8>/` (ADR-0002 §1, §2, §5):
//!
//! - every dump line must be canonical, and is kept byte for byte;
//! - every mod at the dump's mod paths must convert to a [`Modifier`](tc_core::model::Modifier)
//!   and back to the same bytes (design note 0001 §6);
//! - the node parts are joined into one file, and every file is named by its sha256;
//! - PoB's answer for each corpus line, `mods` and `extra`, becomes one record of the oracle parse
//!   file `oracle/parse.<sha256-16>.jsonl`, ascending by line, each mod round-tripped as above;
//! - the parser dump's pattern, locals and globals files become the parser files of the manifest
//!   (`parser/patterns`, `parser/locals`, `parser/globals`) as they are, after the checks of
//!   design note 0007 §3.1: entries ascend without repeats, every function marker is keyed by its
//!   place and has the dump's record of it, a pattern's function is defined in ModParser.lua, and
//!   each table has the entries the parser dump counts;
//! - every function marker of the data dump becomes one record `{key, site}` of the functions
//!   file, and every one of the parser dump the dump's record, ascending by key, and no key may
//!   repeat (ADR-0002 §4);
//! - the result must load with [`tc_data::GameData::load`], whose counts must equal the dump's,
//!   and the parser tables must load with [`tc_data::ParserTables::load`].

#![forbid(unsafe_code)]

pub mod assets;
mod dump;
mod error;
mod functions;
mod mods;
mod oracle;
mod parser;

use std::collections::BTreeMap;
use std::io;

use tc_data::{
    CONFIG_DEFAULTS_MOD_PATHS, Counts, FileEntry, FileName, GameData, MINION_MOD_PATHS, Manifest,
    ParserFiles,
};

pub use error::{Error, ParserProblem};
pub use mods::values_at;

use crate::dump::{DumpManifest, MANIFEST};
use crate::functions::Functions;
use crate::mods::ModCheck;

/// The PoB pin a dump was made at, from `harness/pob.lock.toml`.
#[derive(Clone, Copy, Debug)]
pub struct Pin<'a> {
    /// The full commit id.
    pub commit: &'a str,
    /// The test image, by digest.
    pub image: &'a str,
    /// The passive tree version the engine targets.
    pub tree_version: &'a str,
}

/// A generated data directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataDir {
    /// The directory's name, `pob-` and the first 8 digits of the commit.
    pub name: String,
    /// Every file of the directory, `manifest.json` included, by name.
    pub files: BTreeMap<String, Vec<u8>>,
    /// How many mods of the dump were round-tripped.
    pub mods: usize,
    /// How many mod lines the oracle parse file answers.
    pub oracle_lines: usize,
}

/// Generates the data directory from the data and parser dumps at `pin` and the L1 parse corpus
/// `parse_corpus`, the bytes of `gen_l1`'s `parse.jsonl`. `read` gives the bytes of a data dump
/// file by its path relative to the data dump directory, and `read_parser` those of a parser
/// dump file relative to the parser dump directory.
///
/// # Errors
///
/// [`Error::Read`] when `read` or `read_parser` fails; any other [`Error`] when a dump or the
/// corpus breaks a check listed in the crate documentation.
pub fn generate(
    pin: Pin<'_>,
    mut read: impl FnMut(&str) -> io::Result<Vec<u8>>,
    read_parser: impl FnMut(&str) -> io::Result<Vec<u8>>,
    parse_corpus: &[u8],
) -> Result<DataDir, Error> {
    let name = dir_name(pin.commit)?;
    let mut read = |path: &str| {
        read(path).map_err(|source| Error::Read {
            path: path.to_owned(),
            source,
        })
    };
    let dump = DumpManifest::parse(&read(MANIFEST)?)?;
    if dump.tree_version != pin.tree_version {
        return Err(Error::TreeVersion {
            dump: dump.tree_version,
            pinned: pin.tree_version.to_owned(),
        });
    }
    let mut functions = Functions::default();
    let (mut parts, mods) = read_data_dump(&dump, &mut read, &mut functions)?;
    let parser = parser::read(read_parser, &mut functions)?;
    let (oracle, oracle_lines) = oracle::parse_file(parse_corpus)?;
    let mut generated = parser.files;
    generated.insert(FileName::OracleParse, (oracle, oracle_lines));
    generated.insert(FileName::Functions, functions.into_file());
    let mut files = BTreeMap::new();
    let mut entry = |name| -> Result<FileEntry, Error> {
        let (bytes, records) = match generated.remove(&name) {
            Some(file) => file,
            None => dumped_file(&dump, &mut parts, name)?,
        };
        let entry = FileEntry::new(name, &bytes, records);
        files.insert(entry.path.clone(), bytes);
        Ok(entry)
    };
    let entries = FileName::ALL
        .map(&mut entry)
        .into_iter()
        .collect::<Result<_, _>>()?;
    let parser_entries = FileName::PARSER
        .map(&mut entry)
        .into_iter()
        .collect::<Result<_, _>>()?;
    let manifest = Manifest {
        schema: tc_data::SCHEMA.to_owned(),
        pob_commit: pin.commit.to_owned(),
        pob_image: pin.image.to_owned(),
        tree_version: dump.tree_version,
        counts: Counts {
            functions: dump.counts.functions.saturating_add(parser.functions),
            ..dump.counts
        },
        files: entries,
        parser: ParserFiles {
            counts: parser.counts,
            files: parser_entries,
        },
    };
    let manifest = loaded(&manifest, &files)?;
    files.insert(MANIFEST.to_owned(), manifest.into_bytes());
    Ok(DataDir {
        name,
        files,
        mods,
        oracle_lines,
    })
}

/// The JSON of `manifest`, after the data it lists in `files` loads with
/// [`GameData::load`] and its parser tables with [`tc_data::ParserTables::load`].
fn loaded(manifest: &Manifest, files: &BTreeMap<String, Vec<u8>>) -> Result<String, Error> {
    let json = manifest.to_json();
    let file = |path: &str| files.get(path).map(Vec::as_slice);
    GameData::load(json.as_bytes(), file).map_err(Error::Load)?;
    tc_data::ParserTables::load(manifest, file).map_err(Error::Load)?;
    Ok(json)
}

/// The lines of each data file of the data dump.
type Parts = BTreeMap<FileName, Vec<Vec<u8>>>;

/// The lines of each data file in the data dump, read through `read` and checked, and how many
/// mods were round-tripped; adds the dump's function markers to `functions`.
fn read_data_dump(
    dump: &DumpManifest,
    read: &mut impl FnMut(&str) -> Result<Vec<u8>, Error>,
    functions: &mut Functions,
) -> Result<(Parts, usize), Error> {
    let mod_paths = mod_paths(dump)?;
    let mut check = ModCheck::new(&mod_paths);
    let mut parts = Parts::new();
    for file in &dump.files {
        let Some(target) = file.data_file() else {
            return Err(Error::UnknownFile {
                path: file.path.clone(),
            });
        };
        let bytes = read(&file.path)?;
        let records = file.records(&bytes)?;
        check.check(file.group(), &file.path, &records)?;
        functions.collect(&file.path, &records)?;
        let lines = parts.entry(target).or_default();
        lines.extend(records.into_iter().map(|(line, _)| line.to_vec()));
    }
    Ok((parts, check.finish()?))
}

/// The mod paths of each group of dump files: the dump manifest's, whose schema names only the
/// node mod paths, and the config defaults' and the minions', which are tc-data's.
fn mod_paths(dump: &DumpManifest) -> Result<BTreeMap<String, Vec<String>>, Error> {
    let mut mod_paths = dump.mod_paths.clone();
    let reserved: [(FileName, &[&str]); 2] = [
        (FileName::ConfigDefaults, &CONFIG_DEFAULTS_MOD_PATHS),
        (FileName::Minions, &MINION_MOD_PATHS),
    ];
    for (file, paths) in reserved {
        let group = file.stem();
        if mod_paths.contains_key(group) {
            return Err(Error::ModPathGroupReserved {
                group: group.to_owned(),
            });
        }
        let paths = paths.iter().map(|&path| path.to_owned()).collect();
        mod_paths.insert(group.to_owned(), paths);
    }
    Ok(mod_paths)
}

/// The bytes and line count of the data file `name`, joined from its parts in the data dump,
/// which has one file for it, or one or more for the nodes.
fn dumped_file(
    dump: &DumpManifest,
    parts: &mut Parts,
    name: FileName,
) -> Result<(Vec<u8>, usize), Error> {
    let lines = parts.remove(&name).unwrap_or_default();
    let found = dump
        .files
        .iter()
        .filter(|f| f.data_file() == Some(name))
        .count();
    if found == 0 || (found > 1 && name != FileName::Nodes) {
        return Err(Error::FileCount { file: name, found });
    }
    let bytes = lines
        .iter()
        .flat_map(|line| line.iter().chain(b"\n"))
        .copied()
        .collect();
    Ok((bytes, lines.len()))
}

/// `pob-` and the first 8 digits of `commit`.
fn dir_name(commit: &str) -> Result<String, Error> {
    let hex = commit
        .bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    match commit.get(..8) {
        Some(short) if hex => Ok(format!("pob-{short}")),
        _ => Err(Error::Commit),
    }
}

#[cfg(test)]
mod tests {
    use tc_data::PatternList;

    use super::*;

    const COMMIT: &str = "0ed218c5477844352ee8b1465ae895a64245a6e1";
    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/dump");
    const PARSER_FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/dump_parser");
    const CORPUS: &[u8] = include_bytes!("../tests/fixtures/gen_l1/parse.jsonl");
    const PARTS: [&str; 2] = ["nodes/part-000.jsonl", "nodes/part-001.jsonl"];

    /// The fixture dump's files, by path.
    fn dump() -> BTreeMap<String, String> {
        let names = [
            "constants",
            "enums",
            "classes",
            "high_precision_mods",
            "tree",
            "config_defaults",
        ];
        let paths = names.map(|name| format!("{name}.json"));
        let lines = [
            "bases",
            "uniques",
            "rares",
            "item_mods",
            "runes",
            "skills",
            "gems",
            "skill_stat_map",
            "minions",
            "config_options",
        ];
        let line_paths = lines.map(|name| format!("{name}.jsonl"));
        [MANIFEST.to_owned()]
            .into_iter()
            .chain(paths)
            .chain(line_paths)
            .chain(PARTS.map(str::to_owned))
            .map(|path| {
                let text = std::fs::read_to_string(format!("{FIXTURE}/{path}")).unwrap();
                (path, text)
            })
            .collect()
    }

    fn pin() -> Pin<'static> {
        Pin {
            commit: COMMIT,
            image: "image@sha256:00",
            tree_version: "0_5",
        }
    }

    /// The fixture parser dump's files, by path.
    fn parser_dump() -> BTreeMap<String, String> {
        [
            MANIFEST,
            "patterns.jsonl",
            "locals.json",
            "globals.json",
            "functions.jsonl",
        ]
        .map(|path| {
            let text = std::fs::read_to_string(format!("{PARSER_FIXTURE}/{path}")).unwrap();
            (path.to_owned(), text)
        })
        .into()
    }

    fn reader(files: &BTreeMap<String, String>) -> impl FnMut(&str) -> io::Result<Vec<u8>> {
        |path| {
            files
                .get(path)
                .map(|text| text.clone().into_bytes())
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }
    }

    fn generate_from(pin: Pin<'_>, dump: &BTreeMap<String, String>) -> Result<DataDir, Error> {
        generate(pin, reader(dump), reader(&parser_dump()), CORPUS)
    }

    fn edited(path: &str, from: &str, to: &str) -> Result<DataDir, Error> {
        let mut dump = dump();
        let text = dump.get_mut(path).unwrap();
        assert!(text.contains(from), "{from} not in {path}");
        *text = text.replacen(from, to, 1);
        generate_from(pin(), &dump)
    }

    fn edited_parser(path: &str, from: &str, to: &str) -> Result<DataDir, Error> {
        let mut parser = parser_dump();
        let text = parser.get_mut(path).unwrap();
        assert!(text.contains(from), "{from} not in {path}");
        *text = text.replacen(from, to, 1);
        generate(pin(), reader(&dump()), reader(&parser), CORPUS)
    }

    #[test]
    fn generate_keeps_the_config_options_as_dumped() {
        let dir = generate_from(pin(), &dump()).unwrap();
        let manifest = Manifest::parse(&dir.files[MANIFEST]).unwrap();
        let options = manifest.file(FileName::ConfigOptions).unwrap();
        assert_eq!((options.records, manifest.counts.config_options), (2, 2));
        let want = dump()["config_options.jsonl"].clone();
        assert_eq!(dir.files[&options.path], want.as_bytes());
    }

    #[test]
    fn generate_fixture_dump_keeps_its_bytes_under_content_addressed_names() {
        let dir = generate_from(pin(), &dump()).unwrap();
        assert_eq!((dir.name.as_str(), dir.mods), ("pob-0ed218c5", 12));
        let manifest = Manifest::parse(&dir.files[MANIFEST]).unwrap();
        assert_eq!(manifest.pob_commit, COMMIT);
        assert_eq!(manifest.pob_image, "image@sha256:00");
        assert_eq!((manifest.counts.classes, manifest.counts.nodes), (1, 2));
        let mut names: Vec<&str> = dir.files.keys().map(String::as_str).collect();
        names.retain(|name| *name != MANIFEST);
        let listed: Vec<&str> = (manifest.files.iter())
            .chain(&manifest.parser.files)
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(names.len(), listed.len());
        assert!(listed.iter().all(|path| names.contains(path)), "{listed:?}");
        let nodes = manifest.file(FileName::Nodes).unwrap();
        assert_eq!(nodes.records, 2);
        let want = PARTS.map(|part| dump()[part].clone()).concat();
        assert_eq!(dir.files[&nodes.path], want.as_bytes());
        let classes = manifest.file(FileName::Classes).unwrap();
        assert_eq!(dir.files[&classes.path], dump()["classes.json"].as_bytes());
        assert_eq!((manifest.counts.uniques, manifest.counts.runes), (2, 1));
        let uniques = manifest.file(FileName::Uniques).unwrap();
        assert!(uniques.path.starts_with("uniques."), "{}", uniques.path);
        assert!(uniques.path.ends_with(".jsonl"), "{}", uniques.path);
        assert_eq!(uniques.records, 2);
        assert_eq!(dir.files[&uniques.path], dump()["uniques.jsonl"].as_bytes());
        let functions = manifest.file(FileName::Functions).unwrap();
        assert_eq!((functions.records, manifest.counts.functions), (7, 7));
        let parser_functions = parser_dump()["functions.jsonl"].clone();
        let want = [
            r#"{"key":"configOption:conditionMoving/apply","site":"Modules/ConfigOptions.lua:118"}"#,
            "\n",
            parser_functions.as_str(),
            r#"{"key":"skill:ArcPlayer/preDamageFunc","site":"Data/Skills/act_int.lua:1873"}"#,
            "\n",
            r#"{"key":"skill:FireballPlayer/statSets/1/preDamageFunc","#,
            r#""site":"Data/Skills/act_int.lua:9060"}"#,
            "\n",
        ]
        .concat();
        assert_eq!(dir.files[&functions.path], want.as_bytes());
        let parser: Vec<(&str, usize)> = manifest
            .parser
            .files
            .iter()
            .map(|entry| (entry.path.as_str(), entry.records))
            .collect();
        assert!(parser[0].0.starts_with("parser/patterns."), "{parser:?}");
        assert_eq!((parser[0].1, parser[1].1, parser[2].1), (3, 1, 1));
        for (entry, name) in parser
            .iter()
            .zip(["patterns.jsonl", "locals.json", "globals.json"])
        {
            assert_eq!(dir.files[entry.0], parser_dump()[name].as_bytes(), "{name}");
        }
        assert!(
            !manifest
                .files
                .iter()
                .any(|entry| entry.path.starts_with("parser/"))
        );
        let tables = BTreeMap::from([
            (PatternList::Form, 1),
            (PatternList::JewelFunc, 1),
            (PatternList::Special, 1),
        ]);
        assert_eq!(manifest.parser.counts, tables);
        let oracle = manifest.file(FileName::OracleParse).unwrap();
        assert!(oracle.path.starts_with("oracle/parse."), "{}", oracle.path);
        assert_eq!((oracle.records, dir.oracle_lines), (2, 2));
        let want = concat!(
            r#"{"line":"+5 to Strength","mods":[{"flags":0,"keywordFlags":0,"name":"Str","#,
            r#""type":"BASE","value":5}],"origin":"tree"}"#,
            "\n",
            r#"{"extra":"Gain Rage ","line":"Gain Rage","origin":"fixture"}"#,
            "\n",
        );
        assert_eq!(dir.files[&oracle.path], want.as_bytes());
    }

    #[test]
    fn generate_round_trips_the_config_default_mods() {
        let name = r#""name":"Multiplier:CurrentManaPercentage","#;
        let err = edited("config_defaults.json", name, "");
        assert!(
            matches!(&err, Err(Error::InvalidMod { path, .. }) if path == "config_defaults.json"),
            "{err:?}"
        );
        let dir = generate_from(pin(), &dump()).unwrap();
        let manifest = Manifest::parse(&dir.files[MANIFEST]).unwrap();
        let config = manifest.file(FileName::ConfigDefaults).unwrap();
        assert_eq!(
            dir.files[&config.path],
            dump()["config_defaults.json"].as_bytes()
        );
    }

    #[test]
    fn generate_round_trips_the_minion_mods() {
        let err = edited("minions.jsonl", r#""name":"Speed","#, "");
        assert!(
            matches!(&err, Err(Error::InvalidMod { path, at, .. })
                if path == "minions.jsonl" && at.as_str() == "/modList/#1"),
            "{err:?}"
        );
        let nodes = r#"{"nodes":["#;
        let reserved = r#"{"minions":["/modList/*"],"nodes":["#;
        let err = edited(MANIFEST, nodes, reserved);
        assert!(
            matches!(&err, Err(Error::ModPathGroupReserved { group }) if group == "minions"),
            "{err:?}"
        );
    }

    #[test]
    fn generate_with_the_same_dump_gives_the_same_bytes() {
        assert_eq!(
            generate_from(pin(), &dump()).unwrap(),
            generate_from(pin(), &dump()).unwrap()
        );
    }

    #[test]
    fn generate_dump_that_fails_a_check_is_an_error() {
        let tree = r#"{"path":"tree.json","records":1},"#;
        let tree_twice = format!("{tree}{tree}");
        type Expect = fn(&Error) -> bool;
        let cases: [(&str, &str, &str, Expect); 16] = [
            (
                MANIFEST,
                "{",
                "[",
                |e| matches!(e, Error::ManifestSyntax { path, .. } if path == MANIFEST),
            ),
            (
                MANIFEST,
                "data-manifest.v0",
                "data-manifest.v1",
                |e| matches!(e, Error::Schema { path } if path == MANIFEST),
            ),
            (MANIFEST, r#""0_5""#, r#""0_4""#, |e| {
                matches!(e, Error::TreeVersion { .. })
            }),
            (
                MANIFEST,
                "tree.json",
                "trees.json",
                |e| matches!(e, Error::UnknownFile { path } if path == "trees.json"),
            ),
            (
                MANIFEST,
                "tree.json",
                "parse.json",
                |e| matches!(e, Error::UnknownFile { path } if path == "parse.json"),
            ),
            (
                MANIFEST,
                "tree.json",
                "patterns.jsonl",
                |e| matches!(e, Error::UnknownFile { path } if path == "patterns.jsonl"),
            ),
            (
                MANIFEST,
                "bases.jsonl",
                "bases.json",
                |e| matches!(e, Error::UnknownFile { path } if path == "bases.json"),
            ),
            (MANIFEST, r#""uniques":2"#, r#""uniques":3"#, |e| {
                matches!(
                    e,
                    Error::Load(tc_data::Error::Count {
                        counted: tc_data::Counted::Uniques,
                        ..
                    })
                )
            }),
            (MANIFEST, "part-001", "part-x", |e| {
                matches!(e, Error::UnknownFile { .. })
            }),
            (MANIFEST, r#"{"path":"tree.json","records":1},"#, "", |e| {
                matches!(
                    e,
                    Error::FileCount {
                        file: FileName::Tree,
                        found: 0
                    }
                )
            }),
            (MANIFEST, tree, &tree_twice, |e| {
                matches!(
                    e,
                    Error::FileCount {
                        file: FileName::Tree,
                        found: 2
                    }
                )
            }),
            (MANIFEST, r#""nodes":2"#, r#""nodes":3"#, |e| {
                matches!(e, Error::Load(tc_data::Error::Count { .. }))
            }),
            (
                MANIFEST,
                "/mods/*/list/*",
                "/x/*",
                |e| matches!(e, Error::UnusedModPath { glob, .. } if glob == "/x/*"),
            ),
            ("tree.json", "}", "}\n{\"a\":1}", |e| {
                matches!(
                    e,
                    Error::Records {
                        found: 2,
                        listed: 1,
                        ..
                    }
                )
            }),
            ("constants.json", "1", "[]", |e| {
                matches!(e, Error::NotCanon { line: 1, .. })
            }),
            ("constants.json", ":1", ": 1", |e| {
                matches!(e, Error::NotCanonical { line: 1, .. })
            }),
        ];
        for (path, from, to, want) in cases {
            let err = edited(path, from, to).unwrap_err();
            assert!(want(&err), "{to}: {err:?}");
        }
    }

    #[test]
    fn generate_dump_whose_functions_break_a_check_is_an_error() {
        type Expect = fn(&Error) -> bool;
        let cases: [(&str, &str, &str, Expect); 3] = [
            (
                "skills.jsonl",
                "skill:FireballPlayer/statSets/1/preDamageFunc",
                "skill:ArcPlayer/preDamageFunc",
                |e| matches!(e, Error::DuplicateFunction { path, line: 2 } if path == "skills.jsonl"),
            ),
            (MANIFEST, r#""functions":3"#, r#""functions":2"#, |e| {
                matches!(
                    e,
                    Error::Load(tc_data::Error::Count {
                        counted: tc_data::Counted::Functions,
                        ..
                    })
                )
            }),
            (
                MANIFEST,
                "skills.jsonl",
                "functions.jsonl",
                |e| matches!(e, Error::UnknownFile { path } if path == "functions.jsonl"),
            ),
        ];
        for (path, from, to, want) in cases {
            let err = edited(path, from, to).unwrap_err();
            assert!(want(&err), "{to}: {err:?}");
        }
    }

    const AT_MANIFEST: &str = "dump_parser/manifest.json";
    const AT_PATTERNS: &str = "dump_parser/patterns.jsonl";

    #[test]
    fn generate_parser_dump_manifest_that_fails_a_check_is_an_error() {
        type Expect = fn(&Error) -> bool;
        let cases: [(&str, &str, Expect); 7] = [
            (
                "{",
                "[",
                |e| matches!(e, Error::ManifestSyntax { path, .. } if path == AT_MANIFEST),
            ),
            ("formList", "fooList", |e| {
                matches!(e, Error::ManifestSyntax { .. })
            }),
            (
                "parser-manifest.v0",
                "parser-manifest.v1",
                |e| matches!(e, Error::Schema { path } if path == AT_MANIFEST),
            ),
            (r#""path":"locals.json""#, r#""path":"local.json""#, |e| {
                matches!(e, Error::ParserFiles)
            }),
            (
                r#""records":3"#,
                r#""records":4"#,
                |e| matches!(e, Error::Records { path, found: 3, listed: 4 } if path == AT_PATTERNS),
            ),
            (r#""specialModList":1"#, r#""specialModList":2"#, |e| {
                matches!(
                    e,
                    Error::ParserCount {
                        list: PatternList::Special,
                        found: 1,
                        listed: 2
                    }
                )
            }),
            (r#""formList":1,"#, "", |e| {
                matches!(
                    e,
                    Error::ParserCount {
                        list: PatternList::Form,
                        found: 1,
                        listed: 0
                    }
                )
            }),
        ];
        for (from, to, want) in cases {
            let err = edited_parser(MANIFEST, from, to).unwrap_err();
            assert!(want(&err), "{to}: {err:?}");
        }
        let mut parser = parser_dump();
        parser.remove(MANIFEST);
        let err = generate(pin(), reader(&dump()), reader(&parser), CORPUS).unwrap_err();
        assert!(
            matches!(&err, Error::Read { path, .. } if path == AT_MANIFEST),
            "{err:?}"
        );
    }

    /// Edits of the parser fixture that break a check: the file, the text replaced, its
    /// replacement, and the line and problem of the error.
    fn parser_record_cases() -> Vec<(&'static str, &'static str, String, usize, ParserProblem)> {
        use ParserProblem::{FunctionKey, FunctionSite, NoFunctionRecord, Order, Reads, Shape};
        const LOCAL: &str = r#"{"arc":"ArcPlayer"}"#;
        let local_fn =
            |key: &str| format!(r#"{{"arc":{{"$fn":"Modules/A.lua:1","key":"{key}"}}}}"#);
        vec![
            ("patterns.jsonl", "formList", "fooList".to_owned(), 1, Shape),
            (
                "patterns.jsonl",
                "specialModList",
                "baseCostTypes".to_owned(),
                3,
                Order,
            ),
            (
                "patterns.jsonl",
                "1~12 of",
                "1/2 of".to_owned(),
                2,
                FunctionKey,
            ),
            (
                "patterns.jsonl",
                "ModParser.lua:6617",
                "Other.lua:6617".to_owned(),
                3,
                FunctionSite,
            ),
            (
                "locals.json",
                LOCAL,
                local_fn("local:gemIdLookup/arc"),
                1,
                NoFunctionRecord,
            ),
            (
                "locals.json",
                LOCAL,
                local_fn("local:gemIdLookup/arcs"),
                1,
                FunctionKey,
            ),
            (
                "globals.json",
                r#""dumped""#,
                r#""absent""#.to_owned(),
                1,
                Reads,
            ),
            (
                "globals.json",
                r#""modList""#,
                r#""modLists""#.to_owned(),
                1,
                Reads,
            ),
            (
                "globals.json",
                r#""skills""#,
                r#""uniques""#.to_owned(),
                1,
                Reads,
            ),
        ]
        .into_iter()
        .chain(parser_function_cases())
        .collect()
    }

    /// [`parser_record_cases`] of `functions.jsonl`.
    fn parser_function_cases() -> Vec<(&'static str, &'static str, String, usize, ParserProblem)> {
        use ParserProblem::{FunctionKey, NoMarker};
        const JEWEL_KEY: &str = "parser:jewelFuncList/1~12 of (%d+)/func";
        vec![
            (
                "functions.jsonl",
                JEWEL_KEY,
                "parser:jewelFuncList/x/func".to_owned(),
                2,
                FunctionKey,
            ),
            (
                "functions.jsonl",
                "ModParser.lua:6617",
                "ModParser.lua:1".to_owned(),
                4,
                NoMarker,
            ),
            (
                "functions.jsonl",
                r#"{"key":"local:mod""#,
                r#"{"key":"local:mo""#.to_owned(),
                1,
                NoMarker,
            ),
            (
                "functions.jsonl",
                r#""key":"local:mod"}"#,
                r#""key":"local:mods"}"#.to_owned(),
                4,
                FunctionKey,
            ),
            (
                "functions.jsonl",
                r#"Modules/ModParser.lua:100","key":"local:mod"}"#,
                r#"Modules/ModParser.lua:101","key":"local:mod"}"#.to_owned(),
                1,
                NoMarker,
            ),
        ]
    }

    #[test]
    fn generate_parser_dump_records_that_fail_a_check_are_errors_at_their_line() {
        for (file, from, to, want_line, want) in parser_record_cases() {
            let err = edited_parser(file, from, &to).unwrap_err();
            assert!(
                matches!(&err, Error::Parser { path, line, problem }
                    if *path == format!("dump_parser/{file}") && *line == want_line && *problem == want),
                "{to}: {err:?}"
            );
        }
        let err = edited_parser("patterns.jsonl", r#""INC""#, r#""Inc""#).unwrap_err();
        assert!(
            matches!(
                &err,
                Error::Load(tc_data::Error::Record {
                    file: FileName::ParserPatterns,
                    record: 1,
                    problem: tc_data::RecordProblem::UnknownForm,
                    ..
                })
            ),
            "{err:?}"
        );
        let err = edited_parser("patterns.jsonl", r#":"INC""#, r#": "INC""#).unwrap_err();
        assert!(
            matches!(&err, Error::NotCanonical { path, line: 1 } if path == AT_PATTERNS),
            "{err:?}"
        );
    }

    #[test]
    fn generate_mods_against_design_note_0001_are_errors_at_their_path() {
        const NEG: &str = r##""#1":{"neg":false,"type":"Condition","var":"FullLife"},"##;
        const LIFE: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life""#;
        let tagged = format!(r#"{{{NEG}"flags":0,"keywordFlags":0,"name":"Life""#);
        let cases = [
            (
                "nodes/part-000.jsonl",
                r#""BASE""#,
                r#""Base""#,
                "/modList/#1",
                "invalid",
            ),
            (
                "nodes/part-000.jsonl",
                LIFE,
                &tagged,
                "/modList/#1/#1",
                "neg",
            ),
            (
                "nodes/part-001.jsonl",
                LIFE,
                &tagged,
                "/modList/#1/value/mod/#1",
                "neg",
            ),
        ];
        for (path, from, to, want_at, want) in cases {
            let err = edited(path, from, to).unwrap_err();
            let (at, what) = match &err {
                Error::InvalidMod { at, .. } => (at, "invalid"),
                Error::UnexpectedShape { at, field, .. } => (at, &**field),
                _ => panic!("{to}: {err:?}"),
            };
            assert_eq!((at.as_str(), what), (want_at, want), "{to}");
        }
    }

    #[test]
    fn generate_with_mod_paths_that_check_nothing_or_miss_a_loaded_path_is_an_error() {
        let paths = r#"["/keystoneMod","/modList/*","/mods/*/list/*","/options/*/modList/*","/options/*/mods/*/list/*"]"#;
        let mut dump = dump();
        let manifest = dump.get_mut(MANIFEST).unwrap();
        *manifest = manifest.replacen(&format!(r#"{{"nodes":{paths}}}"#), "{}", 1);
        let config = dump.get_mut("config_defaults.json").unwrap();
        *config = concat!(
            r#"{"enemy":{"$t":"empty"},"enemyLevel":82,"inputs":{"$t":"empty"},"#,
            r#""placeholders":{"$t":"empty"},"player":{"$t":"empty"}}"#,
            "\n"
        )
        .to_owned();
        let minions = dump.get_mut("minions.jsonl").unwrap();
        let mods =
            &minions[minions.find(r#""modList":["#).unwrap()..minions.find("],").unwrap() + 2];
        *minions = minions.replacen(mods, r#""modList":{"$t":"empty"},"#, 1);
        let err = generate_from(pin(), &dump).unwrap_err();
        assert!(matches!(err, Error::NoMods), "{err:?}");
        let err = edited(MANIFEST, r#""/keystoneMod","#, "").unwrap_err();
        assert!(
            matches!(&err, Error::LoadedModPathMissing { glob } if glob == "/keystoneMod"),
            "{err:?}"
        );
        let nodes = format!(r#"{{"nodes":{paths}}}"#);
        let both = format!(r#"{{"config_defaults":["/player/*"],"nodes":{paths}}}"#);
        let err = edited(MANIFEST, &nodes, &both).unwrap_err();
        assert!(
            matches!(&err, Error::ModPathGroupReserved { group } if group == "config_defaults"),
            "{err:?}"
        );
    }

    #[test]
    fn generate_without_a_dump_file_or_a_hex_commit_is_an_error() {
        let mut dump = dump();
        dump.remove("enums.json");
        let err = generate_from(pin(), &dump).unwrap_err();
        assert!(
            matches!(&err, Error::Read { path, .. } if path == "enums.json"),
            "{err:?}"
        );
        for commit in ["0ed218c", "0ED218C5477", "../../x/y"] {
            let err = generate_from(Pin { commit, ..pin() }, &self::dump()).unwrap_err();
            assert!(matches!(err, Error::Commit), "{commit}: {err:?}");
        }
    }
}
