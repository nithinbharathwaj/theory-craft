//! The game data this root reads from disk, and the [`ModSource`] it hands the engine.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tc_core::ModSource;
use tc_data::{FileEntry, GameData, Manifest};
use tc_modparser::Rules;

use crate::Error;

/// The committed data directory of the repository at `repo`: the one its PoB pin
/// (`harness/pob.lock.toml`) names.
///
/// # Errors
///
/// [`Error::Io`] when the pin cannot be read; [`Error::Invalid`] when it names no commit.
pub fn committed_dir(repo: &Path) -> Result<PathBuf, Error> {
    let lock = fs::read_to_string(repo.join(tc_data::POB_LOCK))
        .map_err(|source| Error::io(format!("read {}", tc_data::POB_LOCK), source))?;
    let path =
        tc_data::locked_data_path(&lock).ok_or_else(|| Error::invalid("pob lock commit", &lock))?;
    Ok(repo.join(path))
}

/// Loads the data directory `dir`, such as the repository's `data/pob-0ed218c5/`: its
/// `manifest.json` and every file the manifest lists, through [`GameData::load`]. The manifest
/// admits only content-addressed paths, so no file outside `dir` is read.
///
/// # Errors
///
/// [`Error::Io`] when a file cannot be read; [`Error::Data`] when the data does not load.
pub fn load_dir(dir: &Path) -> Result<GameData, Error> {
    let manifest = read(dir, "manifest.json")?;
    let listed = Manifest::parse(&manifest).map_err(|err| Error::Data(Box::new(err)))?;
    let files = read_all(dir, &listed.files)?;
    GameData::load(&manifest, |path| files.get(path).map(Vec::as_slice))
        .map_err(|err| Error::Data(Box::new(err)))
}

/// Loads the parser tables of `data` from its data directory `dir`, which read the parser files
/// and some of the data files the manifest lists, and compiles them into the rules of parser
/// mode: a cold parser, with no cache and no oracle fallback.
///
/// # Errors
///
/// [`Error::Io`] when a file cannot be read; [`Error::Data`] when the tables do not load or
/// compile.
pub fn load_rules(dir: &Path, data: &GameData) -> Result<Rules, Error> {
    let manifest = data.manifest();
    let files = read_all(dir, manifest.files.iter().chain(&manifest.parser.files))?;
    Rules::load(data, |path| files.get(path).map(Vec::as_slice))
        .map_err(|err| Error::Data(Box::new(err)))
}

/// The [`ModSource`] of oracle mode: PoB's own answers from the data's oracle parse table.
#[must_use]
pub fn mod_source(data: &GameData) -> &dyn ModSource {
    data.oracle()
}

fn read(dir: &Path, name: &str) -> Result<Vec<u8>, Error> {
    let path = dir.join(name);
    fs::read(&path).map_err(|source| Error::io(format!("reading {}", path.display()), source))
}

/// The bytes of each file of `entries` in `dir`, by path.
fn read_all<'e>(
    dir: &Path,
    entries: impl IntoIterator<Item = &'e FileEntry>,
) -> Result<BTreeMap<String, Vec<u8>>, Error> {
    (entries.into_iter())
        .map(|entry| Ok((entry.path.clone(), read(dir, &entry.path)?)))
        .collect()
}
