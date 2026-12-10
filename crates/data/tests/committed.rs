//! The committed data directory loads, and holds what PLAN M1-01 and the manifest count.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::canon::{self, CanonValue};
use tc_core::model::Modifier;
use tc_data::{GameData, NodeKind, NodeOptions};

fn load() -> GameData {
    let files = common::read_files(&common::committed_dir());
    GameData::load(&files["manifest.json"], |path| {
        files.get(path).map(Vec::as_slice)
    })
    .unwrap()
}

#[test]
fn committed_data_loads_with_the_counts_of_its_manifest() {
    let data = load();
    let counts = data.manifest().counts;
    assert_eq!((counts.classes, counts.nodes), (8, 4914));
    assert_eq!((data.classes().len(), data.nodes().len()), (8, 4914));
    let dir = common::committed_dir();
    let name = dir.file_name().unwrap().to_str().unwrap();
    assert_eq!(name, format!("pob-{}", &data.manifest().pob_commit[..8]));
}

#[test]
fn committed_nodes_keep_their_mods_byte_identical() {
    let data = load();
    let keystones = data
        .nodes()
        .iter()
        .filter(|node| node.kind == NodeKind::Keystone);
    assert_eq!(keystones.clone().count(), 33);
    assert!(keystones.clone().all(|node| node.keystone_mod.is_some()));
    let options = data
        .nodes()
        .iter()
        .filter(|node| node.options != NodeOptions::None);
    assert_eq!(options.count(), 371);
    let mods: Vec<&Modifier> = data.nodes().iter().flat_map(|node| &node.mods).collect();
    assert_eq!(mods.len(), 5688);
    for modifier in mods {
        let encoded = canon::encode(&CanonValue::from(modifier));
        let decoded = canon::decode(encoded.as_bytes()).unwrap();
        assert_eq!(&Modifier::try_from(&decoded).unwrap(), modifier);
    }
}
