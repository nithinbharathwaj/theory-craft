//! `cargo xtask data regen | check`: generates the committed game data directory
//! `data/pob-<sha8>/` from the data dump with `tc-datagen`, or checks that the committed one is
//! exactly what the dump generates (ADR-0002 §1–§3, PLAN M1-10).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use tc_datagen::{DataDir, Pin};

use crate::model_roundtrip::DEFAULT_DIR as DUMP_DIR;
use crate::pob::PobLock;

/// The committed data root, relative to the repository root.
const DATA_ROOT: &str = "data";

/// Generated directories in [`DATA_ROOT`] start with this; other entries there are kept.
const GENERATED_PREFIX: &str = "pob-";

/// Runs `cargo xtask data regen`: replaces every generated directory under `data/` with the one
/// the dump in `.cache/harness/dump_data/` generates at the pin of `harness/pob.lock.toml`.
pub fn regen(root: &Path) -> Result<()> {
    let generated = generate(root)?;
    let data = root.join(DATA_ROOT);
    for name in generated_dirs(&data)? {
        let dir = data.join(&name);
        fs::remove_dir_all(&dir).with_context(|| format!("removing {}", dir.display()))?;
    }
    let dir = data.join(&generated.name);
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    for (name, bytes) in &generated.files {
        let path = dir.join(name);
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
    let dump = root.join(DUMP_DIR);
    tc_datagen::generate(pin, |path| fs::read(dump.join(path))).with_context(|| {
        format!("generating data from {DUMP_DIR} (run `cargo xtask harness run dump_data` first)")
    })
}

fn summary(generated: &DataDir) -> String {
    let bytes: usize = generated.files.values().map(Vec::len).sum();
    format!(
        "data: {DATA_ROOT}/{}: {} files, {bytes} bytes, {} mods round-tripped",
        generated.name,
        generated.files.len(),
        generated.mods
    )
}

/// The generated directories in `data`, by name.
fn generated_dirs(data: &Path) -> Result<Vec<String>> {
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

/// The regular files of `dir`, by name; anything else there is an error.
fn read_dir(dir: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(dir).with_context(|| format!("listing {}", dir.display()))? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            bail!("a file name in {} is not UTF-8", dir.display());
        };
        ensure!(entry.file_type()?.is_file(), "{name} is not a regular file");
        let bytes = fs::read(entry.path()).with_context(|| format!("reading {name}"))?;
        files.insert(name, bytes);
    }
    Ok(files)
}

/// One line per file that is missing, extra or different in `committed`, by name.
fn drift(
    committed: &BTreeMap<String, Vec<u8>>,
    generated: &BTreeMap<String, Vec<u8>>,
) -> Vec<String> {
    let names: std::collections::BTreeSet<&String> =
        committed.keys().chain(generated.keys()).collect();
    names
        .into_iter()
        .filter_map(|name| match (committed.get(name), generated.get(name)) {
            (Some(_), None) => Some(format!("{name} is committed but not generated")),
            (None, Some(_)) => Some(format!("{name} is generated but not committed")),
            (Some(a), Some(b)) if a != b => Some(format!("{name} differs")),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repository root holding the pin and the dump fixture of `tc-datagen`.
    fn repo() -> tempfile::TempDir {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let fixture = manifest_dir.join("../crates/datagen/tests/fixtures/dump");
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("harness")).unwrap();
        let lock = "harness/pob.lock.toml";
        fs::copy(manifest_dir.join("..").join(lock), root.path().join(lock)).unwrap();
        let dump = root.path().join(DUMP_DIR);
        fs::create_dir_all(dump.join("nodes")).unwrap();
        for entry in [
            "manifest.json",
            "constants.json",
            "enums.json",
            "classes.json",
        ]
        .into_iter()
        .chain(["high_precision_mods.json", "tree.json"])
        .chain(["nodes/part-000.jsonl", "nodes/part-001.jsonl"])
        {
            fs::copy(fixture.join(entry), dump.join(entry)).unwrap();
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
        assert_eq!(read_dir(&dir).unwrap().len(), 7);
        check(repo.path()).unwrap();
    }

    #[test]
    fn check_committed_data_unlike_the_dump_fails() {
        type Edit = fn(&Path);
        let edits: [(&str, Edit); 4] = [
            ("changed file", |dir| {
                fs::write(dir.join("manifest.json"), "{}").unwrap()
            }),
            ("extra file", |dir| {
                fs::write(dir.join("x.json"), "{}").unwrap()
            }),
            ("missing file", |dir| {
                fs::remove_file(dir.join("manifest.json")).unwrap()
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
}
