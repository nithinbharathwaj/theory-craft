//! Build ops on the committed L4 fixtures with the committed game data.

// Tests may unwrap and panic (docs/standards/rust.md).
#![allow(clippy::unwrap_used, clippy::panic)]
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tc_build::{Build, BuildError, Limits, NodeId, Op, OpFault, Tree};
use tc_core::RequestBudget;
use tc_data::{GameData, Manifest};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn game_data() -> GameData {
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

fn fixtures(data: &GameData) -> Vec<(String, Build)> {
    let dir = repo().join("tests/crosscheck/golden/L4");
    let mut out: Vec<(String, Build)> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let xml = fs::read(path.join("build.xml")).unwrap();
            let mut build =
                Build::from_xml(&xml, &Limits::default(), &mut RequestBudget::default()).unwrap();
            build
                .read_items(data, data.oracle(), &mut RequestBudget::default())
                .unwrap();
            (
                path.file_name().unwrap().to_str().unwrap().to_owned(),
                build,
            )
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn apply(build: &Build, op: &Op, tree: &Tree) -> Result<Build, BuildError> {
    let mut build = build.clone();
    build.apply(op, tree, &mut RequestBudget::default())?;
    Ok(build)
}

#[test]
fn alloc_then_dealloc_of_each_node_next_to_a_fixture_tree_restores_it() {
    let data = game_data();
    let tree = Tree::new(&data);
    let mut round_trips = 0;
    for (id, build) in fixtures(&data) {
        let allocated = &build.passive_spec.nodes;
        let mut candidates: Vec<NodeId> = allocated
            .iter()
            .filter_map(|node| data.node(tc_data::NodeId::new(node.0)))
            .flat_map(|node| node.linked.iter())
            // A free node can reconnect a pruned one, so PoB2 refuses to dealloc it again: node
            // 9988 does in `tree-orphan-notable-warrior-l50`.
            .filter(|link| data.node(**link).is_some_and(|node| !node.free_allocate))
            .map(|link| NodeId(link.get()))
            .filter(|node| !allocated.contains(node))
            .collect();
        candidates.sort_unstable();
        candidates.dedup();
        for node in candidates {
            let Ok(grown) = apply(&build, &Op::Alloc(node), &tree) else {
                continue;
            };
            let restored = apply(&grown, &Op::Dealloc(node), &tree).unwrap();
            assert_eq!(restored, build, "{id}: node {}", node.0);
            round_trips += 1;
        }
    }
    assert!(round_trips > 100, "{round_trips}");
}

#[test]
fn dealloc_of_a_fixture_node_succeeds_or_finds_dependents() {
    let data = game_data();
    let tree = Tree::new(&data);
    let (mut removed, mut kept) = (0, 0);
    for (id, build) in fixtures(&data) {
        for &node in &build.passive_spec.nodes {
            match apply(&build, &Op::Dealloc(node), &tree) {
                Ok(_) => removed += 1,
                Err(BuildError::InvalidOp(OpFault::HasDependents)) => kept += 1,
                Err(BuildError::InvalidOp(OpFault::NotAllocatable)) => {}
                Err(err) => panic!("{id}: node {}: {err:?}", node.0),
            }
        }
    }
    assert!(removed > 0 && kept > 0, "{removed} removed, {kept} kept");
}

#[test]
fn alloc_of_a_master_at_arms_weapon_mastery_is_refused_outside_weapon_sets() {
    let data = game_data();
    let tree = Tree::new(&data);
    let (_, mut build) = fixtures(&data)
        .into_iter()
        .find(|(id, _)| id == "tree-variant-inferred-duelist-l50")
        .unwrap();
    for node in [34463, 50042] {
        build
            .apply(
                &Op::Alloc(NodeId(node)),
                &tree,
                &mut RequestBudget::default(),
            )
            .unwrap();
    }
    let masteries: Vec<NodeId> = (data.nodes().iter())
        .filter(|node| node.only_weapon_set)
        .map(|node| NodeId(node.id.get()))
        .collect();
    assert_eq!(masteries.len(), 7);
    for node in masteries {
        let refused = apply(&build, &Op::Alloc(node), &tree);
        assert!(
            matches!(refused, Err(BuildError::InvalidOp(OpFault::OnlyWeaponSet))),
            "{node:?}: {refused:?}"
        );
    }
}

fn path_seeker(saved: Choice) -> Build {
    let dir = repo().join("tests/crosscheck/golden/L4/empty-ranger-pathfinder-l1");
    let (nodes, overrides) = match saved {
        Choice::Node => ("1583,50459,12183,16433,12795", ""),
        Choice::Override => (
            "1583,50459,12183,16433",
            r#"<VariantOverride nodeId="16433" effectId="12795"/>"#,
        ),
    };
    let xml = fs::read_to_string(dir.join("build.xml"))
        .unwrap()
        .replace(r#"nodes="1583,50459""#, &format!(r#"nodes="{nodes}""#))
        .replace(
            "<AttributeOverride",
            &format!("{overrides}<AttributeOverride"),
        );
    Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap()
}

#[derive(Clone, Copy)]
enum Choice {
    Node,
    Override,
}

#[test]
fn alloc_next_to_path_of_the_sorceress_saves_an_imported_choice_as_a_node() {
    let data = game_data();
    let tree = Tree::new(&data);
    let imported = path_seeker(Choice::Override);
    assert_eq!(imported.passive_spec.variant_overrides.len(), 1);
    let grown = apply(&imported, &Op::Alloc(NodeId(4739)), &tree).unwrap();
    let nodes = [1583, 50459, 12183, 16433, 12795, 4739].map(NodeId);
    assert_eq!(grown.passive_spec.nodes, nodes);
    assert!(grown.passive_spec.variant_overrides.is_empty());
    let explicit = apply(&path_seeker(Choice::Node), &Op::Alloc(NodeId(4739)), &tree).unwrap();
    assert_eq!(grown, explicit);
    for build in [&imported, &grown] {
        let refused = apply(build, &Op::Dealloc(NodeId(16433)), &tree);
        assert!(
            matches!(refused, Err(BuildError::InvalidOp(OpFault::HasDependents))),
            "{refused:?}"
        );
    }
}

fn sorceress_path_in_weapon_set_one(choice: &str) -> Build {
    let dir = repo().join("tests/crosscheck/golden/L4/empty-ranger-pathfinder-l1");
    let xml = fs::read_to_string(dir.join("build.xml"))
        .unwrap()
        .replace(
            r#"nodes="1583,50459""#,
            &format!(r#"nodes="1583,50459,12183,16433{choice}""#),
        )
        .replace("<Sockets/>", r#"<WeaponSet1 nodes="12795"/><Sockets/>"#);
    Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap()
}

#[test]
fn alloc_next_to_the_witch_start_is_accepted_while_path_of_the_sorceress_is_in_a_weapon_set() {
    let data = game_data();
    let tree = Tree::new(&data);
    let build = sorceress_path_in_weapon_set_one(",12795");
    for node in [4739, 44871] {
        let grown = apply(&build, &Op::Alloc(NodeId(node)), &tree).unwrap();
        let mut expected = build.passive_spec.nodes.clone();
        expected.push(NodeId(node));
        assert_eq!(grown.passive_spec.nodes, expected, "{node}");
        assert!(
            !grown.passive_spec.weapon_sets.contains_key(&NodeId(node)),
            "{node}"
        );
    }
    let unchosen = sorceress_path_in_weapon_set_one("");
    let refused = apply(&unchosen, &Op::Alloc(NodeId(4739)), &tree);
    assert!(
        matches!(refused, Err(BuildError::InvalidOp(OpFault::NotAdjacent))),
        "{refused:?}"
    );
}
