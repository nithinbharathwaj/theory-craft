//! Turns the raw PoB data dump into the committed `data/` tree and the assets package.
//!
//! [`generate`] reads the dump that `harness/lua/dump_data.lua` writes
//! (`docs/design/crosscheck.md` §15) through a caller-supplied reader, checks it, and returns
//! the files of `data/pob-<sha8>/` (ADR-0002 §1, §2):
//!
//! - every dump line must be canonical, and is kept byte for byte;
//! - every mod at the dump's mod paths must convert to a [`Modifier`](tc_core::model::Modifier)
//!   and back to the same bytes (design note 0001 §6);
//! - the node parts are joined into one file, and every file is named by its sha256;
//! - the result must load with [`tc_data::GameData::load`], whose counts must equal the dump's.

mod dump;
mod error;
mod mods;

use std::collections::BTreeMap;
use std::io;

use tc_data::{FileEntry, FileName, GameData, Manifest};

pub use error::Error;
pub use mods::values_at;

use crate::dump::{DumpManifest, MANIFEST};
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
    /// How many mods were round-tripped.
    pub mods: usize,
}

/// Generates the data directory from the dump at `pin`. `read` gives the bytes of a dump file
/// by its path relative to the dump directory.
///
/// # Errors
///
/// [`Error::Read`] when `read` fails; any other [`Error`] when the dump breaks a check listed in
/// the crate documentation.
pub fn generate(
    pin: Pin<'_>,
    mut read: impl FnMut(&str) -> io::Result<Vec<u8>>,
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
    let mut check = ModCheck::new(&dump.mod_paths);
    let mut parts: BTreeMap<FileName, Vec<Vec<u8>>> = BTreeMap::new();
    for file in &dump.files {
        let Some(target) = file.data_file() else {
            return Err(Error::UnknownFile {
                path: file.path.clone(),
            });
        };
        let bytes = read(&file.path)?;
        let records = file.records(&bytes)?;
        check.check(file.group(), &file.path, &records)?;
        let lines = parts.entry(target).or_default();
        lines.extend(records.into_iter().map(|(line, _)| line.to_vec()));
    }
    let mods = check.finish()?;
    let mut files = BTreeMap::new();
    let mut entries = Vec::new();
    for name in FileName::ALL {
        let lines = parts.remove(&name).unwrap_or_default();
        let found = dump
            .files
            .iter()
            .filter(|f| f.data_file() == Some(name))
            .count();
        if found == 0 || (found > 1 && name != FileName::Nodes) {
            return Err(Error::FileCount { file: name, found });
        }
        let bytes: Vec<u8> = lines
            .iter()
            .flat_map(|line| line.iter().chain(b"\n"))
            .copied()
            .collect();
        let entry = FileEntry::new(name, &bytes, lines.len());
        files.insert(entry.path.clone(), bytes);
        entries.push(entry);
    }
    let manifest = Manifest {
        schema: tc_data::SCHEMA.to_owned(),
        pob_commit: pin.commit.to_owned(),
        pob_image: pin.image.to_owned(),
        tree_version: dump.tree_version,
        counts: dump.counts,
        files: entries,
    }
    .to_json();
    GameData::load(manifest.as_bytes(), |path| {
        files.get(path).map(Vec::as_slice)
    })
    .map_err(Error::Load)?;
    files.insert(MANIFEST.to_owned(), manifest.into_bytes());
    Ok(DataDir { name, files, mods })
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
    use super::*;

    const COMMIT: &str = "0ed218c5477844352ee8b1465ae895a64245a6e1";
    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/dump");
    const PARTS: [&str; 2] = ["nodes/part-000.jsonl", "nodes/part-001.jsonl"];

    /// The fixture dump's files, by path.
    fn dump() -> BTreeMap<String, String> {
        let names = [
            "constants",
            "enums",
            "classes",
            "high_precision_mods",
            "tree",
        ];
        let paths = names.map(|name| format!("{name}.json"));
        [MANIFEST.to_owned()]
            .into_iter()
            .chain(paths)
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

    fn generate_from(pin: Pin<'_>, dump: &BTreeMap<String, String>) -> Result<DataDir, Error> {
        generate(pin, |path| {
            dump.get(path)
                .map(|text| text.clone().into_bytes())
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        })
    }

    fn edited(path: &str, from: &str, to: &str) -> Result<DataDir, Error> {
        let mut dump = dump();
        let text = dump.get_mut(path).unwrap();
        assert!(text.contains(from), "{from} not in {path}");
        *text = text.replacen(from, to, 1);
        generate_from(pin(), &dump)
    }

    #[test]
    fn generate_fixture_dump_keeps_its_bytes_under_content_addressed_names() {
        let dir = generate_from(pin(), &dump()).unwrap();
        assert_eq!((dir.name.as_str(), dir.mods), ("pob-0ed218c5", 9));
        let manifest = Manifest::parse(&dir.files[MANIFEST]).unwrap();
        assert_eq!(manifest.pob_commit, COMMIT);
        assert_eq!(manifest.pob_image, "image@sha256:00");
        assert_eq!((manifest.counts.classes, manifest.counts.nodes), (1, 2));
        let mut names: Vec<&str> = dir.files.keys().map(String::as_str).collect();
        names.retain(|name| *name != MANIFEST);
        let listed: Vec<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(names.len(), listed.len());
        assert!(listed.iter().all(|path| names.contains(path)), "{listed:?}");
        let nodes = manifest.file(FileName::Nodes).unwrap();
        assert_eq!(nodes.records, 2);
        let want = PARTS.map(|part| dump()[part].clone()).concat();
        assert_eq!(dir.files[&nodes.path], want.as_bytes());
        let classes = manifest.file(FileName::Classes).unwrap();
        assert_eq!(dir.files[&classes.path], dump()["classes.json"].as_bytes());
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
        let cases: [(&str, &str, &str, Expect); 12] = [
            (MANIFEST, "{", "[", |e| {
                matches!(e, Error::ManifestSyntax { .. })
            }),
            (MANIFEST, "data-manifest.v0", "data-manifest.v1", |e| {
                matches!(e, Error::Schema)
            }),
            (MANIFEST, r#""0_5""#, r#""0_4""#, |e| {
                matches!(e, Error::TreeVersion { .. })
            }),
            (
                MANIFEST,
                "tree.json",
                "trees.json",
                |e| matches!(e, Error::UnknownFile { path } if path == "trees.json"),
            ),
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
        let err = edited(MANIFEST, &format!(r#"{{"nodes":{paths}}}"#), "{}").unwrap_err();
        assert!(matches!(err, Error::NoMods), "{err:?}");
        let err = edited(MANIFEST, r#""/keystoneMod","#, "").unwrap_err();
        assert!(
            matches!(&err, Error::LoadedModPathMissing { glob } if glob == "/keystoneMod"),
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
