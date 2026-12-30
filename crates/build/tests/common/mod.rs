//! The committed game data, for the tests that need the real tree.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tc_data::{GameData, Manifest};

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn game_data() -> GameData {
    let data = repo().join("data");
    let dir = fs::read_dir(&data)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("pob-")
        })
        .unwrap();
    let manifest = fs::read(dir.join("manifest.json")).unwrap();
    let files: BTreeMap<String, Vec<u8>> = Manifest::parse(&manifest)
        .unwrap()
        .files
        .into_iter()
        .map(|entry| {
            let bytes = fs::read(dir.join(&entry.path)).unwrap();
            (entry.path, bytes)
        })
        .collect();
    GameData::load(&manifest, |path| files.get(path).map(Vec::as_slice)).unwrap()
}
