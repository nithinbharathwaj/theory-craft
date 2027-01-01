//! The committed game data, and builds written as XML, for the setup tests.

#![allow(dead_code, reason = "each test crate uses a different part")]
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{self, CanonValue};
use tc_data::{FileEntry, FileName, GameData, Manifest};

/// The committed data directory, loaded once.
pub static DATA: LazyLock<GameData> = LazyLock::new(|| {
    let dir = data_dir();
    let manifest = fs::read(dir.join("manifest.json")).unwrap();
    let files: BTreeMap<String, Vec<u8>> = Manifest::parse(&manifest)
        .unwrap()
        .files
        .into_iter()
        .map(|entry| (entry.path.clone(), fs::read(dir.join(&entry.path)).unwrap()))
        .collect();
    GameData::load(&manifest, |path| files.get(path).map(Vec::as_slice)).unwrap()
});

/// The committed data directory.
pub fn data_dir() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("pob-")
        })
        .unwrap()
}

/// The committed data, with the one record of the file `name` changed by `edit`.
pub fn data_with(name: FileName, edit: impl FnOnce(&mut CanonValue)) -> GameData {
    let mut edit = Some(edit);
    data_with_each(name, |record| {
        if let Some(edit) = edit.take() {
            edit(record);
        }
    })
}

/// The committed data, with every record of the file `name`, one per line, changed by `edit`.
pub fn data_with_each(name: FileName, mut edit: impl FnMut(&mut CanonValue)) -> GameData {
    let dir = data_dir();
    let manifest = fs::read_to_string(dir.join("manifest.json")).unwrap();
    let entries = Manifest::parse(manifest.as_bytes()).unwrap().files;
    let old = entries.iter().find(|entry| entry.name == name).unwrap();
    let text = fs::read_to_string(dir.join(&old.path)).unwrap();
    let mut bytes = Vec::with_capacity(text.len());
    for line in text.lines() {
        let mut record = canon::decode(line.as_bytes()).unwrap();
        edit(&mut record);
        bytes.extend_from_slice(canon::encode(&record).as_bytes());
        bytes.push(b'\n');
    }
    let new = FileEntry::new(name, &bytes, old.records);
    let manifest = manifest
        .replacen(&old.path, &new.path, 1)
        .replacen(&old.sha256, &new.sha256, 1);
    let mut files: BTreeMap<String, Vec<u8>> = entries
        .iter()
        .filter(|entry| entry.name != name)
        .map(|entry| (entry.path.clone(), fs::read(dir.join(&entry.path)).unwrap()))
        .collect();
    files.insert(new.path, bytes);
    GameData::load(manifest.as_bytes(), |path| {
        files.get(path).map(Vec::as_slice)
    })
    .unwrap()
}

/// The spec attributes of a level-1 Witch with no ascendancy.
pub const WITCH: &str = r#"classInternalId="1" ascendancyInternalId="""#;

/// A build parts of which are written out: the active spec's attributes and children, the
/// inactive specs' attributes, and other top-level elements such as `Config` or `Items`.
#[derive(Default)]
pub struct Xml<'a> {
    pub spec: &'a str,
    pub spec_children: &'a str,
    pub inactive: &'a [&'a str],
    pub rest: &'a str,
}

impl Xml<'_> {
    pub fn build(&self) -> Build {
        let mut specs: Vec<String> = self
            .inactive
            .iter()
            .map(|attrs| format!(r#"<Spec {attrs} nodes=""/>"#))
            .collect();
        specs.push(format!(
            r#"<Spec treeVersion="1_0" {}>{}</Spec>"#,
            self.spec, self.spec_children
        ));
        let xml = format!(
            r#"<PathOfBuilding2><Build level="1" targetVersion="0_1"/><Tree activeSpec="{}">{}</Tree>{}</PathOfBuilding2>"#,
            specs.len(),
            specs.concat(),
            self.rest
        );
        Build::from_xml(
            xml.as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default(),
        )
        .unwrap()
    }
}

pub mod pass_slice;
pub mod stage;
pub mod traced;
