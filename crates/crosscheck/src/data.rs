//! The game data this root reads from disk, and the [`ModSource`] it hands the engine.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use tc_core::ModSource;
use tc_data::{GameData, Manifest};

use crate::Error;

/// Loads the data directory `dir`, such as the repository's `data/pob-0ed218c5/`: its
/// `manifest.json` and every file the manifest lists, through [`GameData::load`]. The manifest
/// admits only content-addressed paths, so no file outside `dir` is read.
///
/// # Errors
///
/// [`Error::Io`] when a file cannot be read; [`Error::Data`] when the data does not load.
pub fn load_dir(dir: &Path) -> Result<GameData, Error> {
    let read = |name: &str| {
        let path = dir.join(name);
        fs::read(&path).map_err(|source| Error::io(format!("reading {}", path.display()), source))
    };
    let manifest = read("manifest.json")?;
    let files = Manifest::parse(&manifest)
        .map_err(|err| Error::Data(Box::new(err)))?
        .files
        .into_iter()
        .map(|entry| {
            let bytes = read(&entry.path)?;
            Ok((entry.path, bytes))
        })
        .collect::<Result<BTreeMap<_, _>, Error>>()?;
    GameData::load(&manifest, |path| files.get(path).map(Vec::as_slice))
        .map_err(|err| Error::Data(Box::new(err)))
}

/// The [`ModSource`] of oracle mode: PoB's own answers from the data's oracle parse table.
#[must_use]
pub fn mod_source(data: &GameData) -> &dyn ModSource {
    data.oracle()
}
