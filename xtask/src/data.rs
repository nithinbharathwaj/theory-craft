//! `cargo xtask data regen | check`: generates the committed game data directory
//! `data/pob-<sha8>/` from the data and parser dumps and the L1 parse corpus with `tc-datagen`,
//! or checks that the committed one is exactly what they generate (ADR-0002 §1–§3, PLAN M1-10,
//! M1-13).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use tc_datagen::{DataDir, Pin};

use crate::model_roundtrip::DEFAULT_DIR as DUMP_DIR;
use crate::pob::PobLock;

/// The committed data root, relative to the repository root.
const DATA_ROOT: &str = "data";

/// Where `cargo xtask harness run dump_parser` writes the parser dump, relative to the
/// repository root.
const PARSER_DUMP_DIR: &str = ".cache/harness/dump_parser";

/// The L1 parse corpus `gen_l1` writes, relative to the repository root.
const PARSE_CORPUS: &str = ".cache/harness/gen_l1/parse.jsonl";

/// Generated directories in [`DATA_ROOT`] start with this; other entries there are kept.
const GENERATED_PREFIX: &str = "pob-";

/// Runs `cargo xtask data regen`: replaces every generated directory under `data/` with the one
/// the dumps in `.cache/harness/dump_data/` and [`PARSER_DUMP_DIR`] and [`PARSE_CORPUS`] generate
/// at the pin of `harness/pob.lock.toml`.
pub fn regen(root: &Path) -> Result<()> {
    let generated = generate(root)?;
    let paths = generated
        .files
        .iter()
        .map(|(name, bytes)| Ok((file_path(name)?, bytes)))
        .collect::<Result<Vec<_>>>()?;
    let data = root.join(DATA_ROOT);
    for name in generated_dirs(&data)? {
        let dir = data.join(&name);
        fs::remove_dir_all(&dir).with_context(|| format!("removing {}", dir.display()))?;
    }
    let dir = data.join(&generated.name);
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    for (path, bytes) in paths {
        let path = dir.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        fs::write(&path, bytes).with_context(|| format!("writing {}", path.display()))?;
    }
    println!("{}", summary(&generated));
    Ok(())
}

/// Runs `cargo xtask data check`, the `data-drift` check: generates the data directory in
/// memory and fails unless `data/` holds exactly it, byte for byte.
pub fn check(root: &Path) -> Result<()> {
    let generated = generate(root)?;
    let data = root.join(DATA_ROOT);
    let committed = generated_dirs(&data)?;
    ensure!(
        committed == [generated.name.clone()],
        "{DATA_ROOT}/ holds {committed:?}; the pin generates {:?}; run `cargo xtask data regen`",
        generated.name
    );
    let drift = drift(&read_dir(&data.join(&generated.name))?, &generated.files);
    if !drift.is_empty() {
        for line in &drift {
            eprintln!("data check: {line}");
        }
        bail!(
            "{DATA_ROOT}/{} differs from what the dump generates; run `cargo xtask data regen`",
            generated.name
        );
    }
    println!("{}; the committed copy is identical", summary(&generated));
    Ok(())
}

fn generate(root: &Path) -> Result<DataDir> {
    let lock = PobLock::load(root)?;
    let pin = Pin {
        commit: &lock.commit,
        image: &lock.image,
        tree_version: &lock.tree_version,
    };
    let corpus = fs::read(root.join(PARSE_CORPUS)).with_context(|| {
        format!("reading {PARSE_CORPUS} (run `cargo xtask harness run gen_l1 L4` first)")
    })?;
    let dump = root.join(DUMP_DIR);
    let parser_dump = root.join(PARSER_DUMP_DIR);
    tc_datagen::generate(
        pin,
        |path| fs::read(dump.join(path)),
        |path| fs::read(parser_dump.join(path)),
        &corpus,
    )
    .with_context(|| {
        format!(
            "generating data from {DUMP_DIR}, {PARSER_DUMP_DIR} and {PARSE_CORPUS} \
             (run `cargo xtask harness run dump_data` and `dump_parser` first)"
        )
    })
}

/// A generated file's name as a path inside its data directory: a file name, optionally below
/// one subdirectory, with no `.`, `..` or root component.
fn file_path(name: &str) -> Result<PathBuf> {
    let path = Path::new(name);
    let normal = path.components().all(|c| matches!(c, Component::Normal(_)));
    let depth = path.components().count();
    ensure!(
        normal && (1..=2).contains(&depth) && !name.ends_with('/'),
        "generated file name {name:?} is not a file in the data directory or one subdirectory"
    );
    Ok(path.to_path_buf())
}

fn summary(generated: &DataDir) -> String {
    let bytes: usize = generated.files.values().map(Vec::len).sum();
    format!(
        "data: {DATA_ROOT}/{}: {} files, {bytes} bytes, {} mods round-tripped, {} oracle lines",
        generated.name,
        generated.files.len(),
        generated.mods,
        generated.oracle_lines
    )
}

/// The generated directories in `data`, by name.
pub(crate) fn generated_dirs(data: &Path) -> Result<Vec<String>> {
    if !data.exists() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(data).with_context(|| format!("listing {}", data.display()))? {
        let entry = entry?;
        let name = entry.file_name().into_string();
        if let Ok(name) = name
            && name.starts_with(GENERATED_PREFIX)
        {
            ensure!(
                entry.file_type()?.is_dir(),
                "{DATA_ROOT}/{name} is not a directory"
            );
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// The regular files of `dir` and of its subdirectories, by name relative to `dir`, such as
/// `oracle/parse.<hash>.jsonl`; anything else there, a deeper directory or a symlink included,
/// is an error.
pub(crate) fn read_dir(dir: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::new();
    read_files(dir, "", &mut files)?;
    Ok(files)
}

fn read_files(dir: &Path, prefix: &str, files: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("listing {}", dir.display()))? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            bail!("a file name in {} is not UTF-8", dir.display());
        };
        let name = format!("{prefix}{name}");
        let kind = entry.file_type()?;
        if kind.is_dir() && prefix.is_empty() {
            let before = files.len();
            read_files(&entry.path(), &format!("{name}/"), files)?;
            ensure!(files.len() > before, "{name} is an empty directory");
            continue;
        }
        ensure!(kind.is_file(), "{name} is not a regular file");
        let bytes = fs::read(entry.path()).with_context(|| format!("reading {name}"))?;
        files.insert(name, bytes);
    }
    Ok(())
}

/// One line per file that is missing, extra or different in `committed`, by name.
pub(crate) fn drift(
    committed: &BTreeMap<String, Vec<u8>>,
    generated: &BTreeMap<String, Vec<u8>>,
) -> Vec<String> {
    let names: std::collections::BTreeSet<&String> =
        committed.keys().chain(generated.keys()).collect();
    names
        .into_iter()
        .filter_map(|name| match (committed.get(name), generated.get(name)) {
            (Some(_), None) => Some(format!("{name} is on disk but not generated")),
            (None, Some(_)) => Some(format!("{name} is generated but not on disk")),
            (Some(a), Some(b)) if a != b => Some(format!("{name} differs")),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pin at the commit and tree version of the dump fixture of `tc-datagen`.
    const FIXTURE_LOCK: &str = r#"schema = "pob-lock.v1"
repo = "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2"
commit = "0ed218c5477844352ee8b1465ae895a64245a6e1"
image = "ghcr.io/pathofbuildingcommunity/pathofbuilding-tests@sha256:171dc3da232b8c874882e4ae3b3aa4a6e130a6c9450a31904b312435a6bf5daf"
harness_version = 1
tree_version = "0_5"
"#;

    /// A repository root holding [`FIXTURE_LOCK`] and the dump fixture of `tc-datagen`.
    fn repo() -> tempfile::TempDir {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let fixture = manifest_dir.join("../crates/datagen/tests/fixtures/dump");
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("harness")).unwrap();
        fs::write(root.path().join("harness/pob.lock.toml"), FIXTURE_LOCK).unwrap();
        let dump = root.path().join(DUMP_DIR);
        fs::create_dir_all(dump.join("nodes")).unwrap();
        let corpus = root.path().join(PARSE_CORPUS);
        fs::create_dir_all(corpus.parent().unwrap()).unwrap();
        fs::copy(fixture.join("../gen_l1/parse.jsonl"), corpus).unwrap();
        for entry in [
            "manifest.json",
            "constants.json",
            "enums.json",
            "classes.json",
        ]
        .into_iter()
        .chain([
            "high_precision_mods.json",
            "tree.json",
            "config_defaults.json",
        ])
        .chain(["nodes/part-000.jsonl", "nodes/part-001.jsonl"])
        .chain([
            "bases.jsonl",
            "uniques.jsonl",
            "rares.jsonl",
            "item_mods.jsonl",
            "runes.jsonl",
            "skills.jsonl",
            "gems.jsonl",
            "skill_stat_map.jsonl",
            "minions.jsonl",
            "config_options.jsonl",
        ]) {
            fs::copy(fixture.join(entry), dump.join(entry)).unwrap();
        }
        let parser_dump = root.path().join(PARSER_DUMP_DIR);
        fs::create_dir_all(&parser_dump).unwrap();
        for entry in [
            "manifest.json",
            "patterns.jsonl",
            "locals.json",
            "globals.json",
            "functions.jsonl",
        ] {
            let from = fixture.join("../dump_parser").join(entry);
            fs::copy(from, parser_dump.join(entry)).unwrap();
        }
        root
    }

    fn generated_dir(root: &Path) -> std::path::PathBuf {
        let name = generated_dirs(&root.join(DATA_ROOT)).unwrap();
        assert_eq!(name.len(), 1, "{name:?}");
        root.join(DATA_ROOT).join(&name[0])
    }

    #[test]
    fn regen_replaces_generated_dirs_only_and_check_then_passes() {
        let repo = repo();
        let data = repo.path().join(DATA_ROOT);
        fs::create_dir_all(data.join("pob-00000000")).unwrap();
        fs::write(data.join("README.md"), "kept").unwrap();
        regen(repo.path()).unwrap();
        let dir = generated_dir(repo.path());
        assert!(dir.ends_with("pob-0ed218c5"), "{}", dir.display());
        assert_eq!(fs::read_to_string(data.join("README.md")).unwrap(), "kept");
        let files = read_dir(&dir).unwrap();
        assert_eq!(files.len(), 23);
        for (dir, want) in [("oracle/", 1), ("parser/", 3)] {
            let count = files.keys().filter(|name| name.starts_with(dir)).count();
            assert_eq!(count, want, "{dir}");
        }
        check(repo.path()).unwrap();
    }

    #[test]
    fn check_committed_data_unlike_the_dump_fails() {
        type Edit = fn(&Path);
        let edits: [(&str, Edit); 8] = [
            ("changed file", |dir| {
                fs::write(dir.join("manifest.json"), "{}").unwrap()
            }),
            ("extra file", |dir| {
                fs::write(dir.join("x.json"), "{}").unwrap()
            }),
            ("missing file", |dir| {
                fs::remove_file(dir.join("manifest.json")).unwrap()
            }),
            ("extra file in a subdirectory", |dir| {
                fs::write(dir.join("oracle/x.json"), "{}").unwrap()
            }),
            ("empty subdirectory", |dir| {
                fs::create_dir(dir.join("stray")).unwrap()
            }),
            ("nested subdirectory", |dir| {
                fs::create_dir_all(dir.join("oracle/x")).unwrap()
            }),
            ("symlink", |dir| {
                std::os::unix::fs::symlink(dir.join("manifest.json"), dir.join("link")).unwrap()
            }),
            ("second dir", |dir| {
                fs::create_dir(dir.with_file_name("pob-1")).unwrap()
            }),
        ];
        for (case, edit) in edits {
            let repo = repo();
            regen(repo.path()).unwrap();
            edit(&generated_dir(repo.path()));
            assert!(check(repo.path()).is_err(), "{case}");
        }
        let repo = repo();
        assert!(check(repo.path()).is_err(), "nothing committed");
    }

    #[test]
    fn file_path_accepts_names_at_most_one_directory_deep_only() {
        for name in ["manifest.json", "oracle/parse.0.jsonl"] {
            assert_eq!(file_path(name).unwrap(), Path::new(name), "{name}");
        }
        for name in ["", "a/b/c", "../x", "oracle/../x", "/x", "./x", "oracle/"] {
            assert!(file_path(name).is_err(), "{name:?}");
        }
    }
}
