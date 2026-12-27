//! The repository's files, read through `std::fs` natively and through Node's `fs` on `wasm32`,
//! and the committed game data loaded from them.

#![allow(dead_code, reason = "each test crate uses a different part")]
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::LazyLock;

use tc_data::{FileEntry, GameData, Manifest};
use tc_wasm::Rules;

/// The repository root.
pub const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

#[cfg(not(target_arch = "wasm32"))]
pub fn read(path: &str) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|err| panic!("{path}: {err}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn list(dir: &str) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[cfg(target_arch = "wasm32")]
pub use node::{list, read};

#[cfg(target_arch = "wasm32")]
mod node {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(module = "fs")]
    extern "C" {
        #[wasm_bindgen(js_name = readFileSync)]
        pub fn read(path: &str) -> Vec<u8>;
        #[wasm_bindgen(js_name = readdirSync)]
        pub fn list(dir: &str) -> Vec<String>;
    }
}

/// `path`, relative to the repository root, as text.
pub fn text(path: &str) -> String {
    String::from_utf8(read(&format!("{REPO}/{path}"))).unwrap()
}

/// The committed data directory, `data/pob-<sha8>/`.
pub fn data_dir() -> String {
    let data = format!("{REPO}/data");
    let mut dirs: Vec<String> = list(&data)
        .into_iter()
        .filter(|name| name.starts_with("pob-"))
        .collect();
    assert_eq!(dirs.len(), 1, "{dirs:?}");
    format!("{data}/{}", dirs.remove(0))
}

/// The bytes of each file of `entries` in the committed data directory, by path.
fn files<'e>(entries: impl IntoIterator<Item = &'e FileEntry>) -> BTreeMap<String, Vec<u8>> {
    let dir = data_dir();
    (entries.into_iter())
        .map(|entry| (entry.path.clone(), read(&format!("{dir}/{}", entry.path))))
        .collect()
}

/// The committed game data, loaded once.
pub static DATA: LazyLock<GameData> = LazyLock::new(|| {
    let manifest = read(&format!("{}/manifest.json", data_dir()));
    let files = files(&Manifest::parse(&manifest).unwrap().files);
    GameData::load(&manifest, |path| files.get(path).map(Vec::as_slice)).unwrap()
});

/// The committed parser tables, compiled once.
pub static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let manifest = DATA.manifest();
    let files = files(manifest.files.iter().chain(&manifest.parser.files));
    Rules::load(&DATA, |path| files.get(path).map(Vec::as_slice)).unwrap()
});

/// The committed `build.xml` of L4 fixture `id`.
pub fn build_xml(id: &str) -> String {
    text(&format!("tests/crosscheck/golden/L4/{id}/build.xml"))
}
