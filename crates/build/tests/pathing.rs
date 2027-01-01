//! Pathing on the committed L4 fixtures with the committed game data.

#![allow(clippy::unwrap_used, clippy::panic)]
#![cfg(not(target_arch = "wasm32"))]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use tc_build::pathing::{Paths, dealloc, set_variant};
use tc_build::{Build, BuildError, EffectId, Limits, NodeId, Op, OpFault, Tree};
use tc_core::RequestBudget;
use tc_data::{GameData, Manifest, NodeOptions};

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

fn fixtures() -> Vec<(String, Build)> {
    let dir = repo().join("tests/crosscheck/golden/L4");
    let mut out: Vec<(String, Build)> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let xml = fs::read(path.join("build.xml")).unwrap();
            let build =
                Build::from_xml(&xml, &Limits::default(), &mut RequestBudget::default()).unwrap();
            (
                path.file_name().unwrap().to_str().unwrap().to_owned(),
                build,
            )
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn applied(build: &Build, ops: &[Op], tree: &Tree) -> Build {
    let mut build = build.clone();
    for op in ops {
        build
            .apply(op, tree, &mut RequestBudget::default())
            .unwrap_or_else(|err| panic!("{op:?}: {err:?}"));
    }
    build
}

const NO_JEWELS: &BTreeSet<NodeId> = &BTreeSet::new();

const SAMPLE: usize = 100;

#[test]
fn alloc_of_each_reachable_node_applies_and_adds_its_distance_in_nodes() {
    let data = game_data();
    let tree = Tree::new(&data);
    let mut allocated = 0;
    for (id, build) in fixtures() {
        let Ok(paths) = Paths::new(&build, &tree, NO_JEWELS, &mut RequestBudget::default()) else {
            continue;
        };
        let nodes = data.nodes().iter().map(|node| NodeId(node.id.get()));
        for (at, node) in nodes.enumerate() {
            match paths.alloc(node) {
                Ok(ops) => {
                    let distance = paths.distance(node).unwrap();
                    let allocs = ops.iter().filter(|op| matches!(op, Op::Alloc(_)));
                    assert_eq!(
                        allocs.count(),
                        usize::try_from(distance).unwrap(),
                        "{id}: {node:?}"
                    );
                    if at % SAMPLE == 0 {
                        let grown = applied(&build, &ops, &tree);
                        assert!(grown.passive_spec.nodes.contains(&node), "{id}: {node:?}");
                        allocated += 1;
                    }
                }
                Err(BuildError::InvalidOp(
                    OpFault::NoPath
                    | OpFault::AlreadyAllocated
                    | OpFault::NotAllocatable
                    | OpFault::Locked
                    | OpFault::WeaponSetBranch
                    | OpFault::OnlyWeaponSet,
                )) => {}
                Err(err) => panic!("{id}: {node:?}: {err:?}"),
            }
        }
    }
    assert!(allocated > 200, "{allocated}");
}

#[test]
fn dealloc_of_each_allocated_node_applies() {
    let data = game_data();
    let tree = Tree::new(&data);
    let mut removed = 0;
    for (id, build) in fixtures() {
        for &node in &build.passive_spec.nodes {
            match dealloc(
                &build,
                &tree,
                node,
                NO_JEWELS,
                &mut RequestBudget::default(),
            ) {
                Ok(ops) => {
                    let shrunk = applied(&build, &ops, &tree);
                    assert!(!shrunk.passive_spec.nodes.contains(&node), "{id}: {node:?}");
                    removed += ops.len();
                }
                Err(BuildError::InvalidOp(
                    OpFault::NotAllocatable | OpFault::Unmodelled | OpFault::NotAllocated,
                )) => {}
                Err(err) => panic!("{id}: {node:?}: {err:?}"),
            }
        }
    }
    assert!(removed > 100, "{removed}");
}

#[test]
fn variant_switch_on_master_at_arms_drops_the_old_variants_requirement_nodes() {
    let data = game_data();
    let tree = Tree::new(&data);
    let dir = repo().join("tests/crosscheck/golden/L4/tree-variant-inferred-duelist-l50");
    let xml = fs::read_to_string(dir.join("build.xml")).unwrap().replace(
        "</Spec>",
        r#"<Overrides><VariantOverride nodeId="635" effectId="20051"/></Overrides></Spec>"#,
    );
    let build = Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap();
    let NodeOptions::Variants(variants) = &data.node(tc_data::NodeId::new(635)).unwrap().options
    else {
        panic!("635 is not a variant node");
    };
    let other = variants
        .iter()
        .map(|(effect, _)| EffectId(effect.get()))
        .find(|&effect| effect != EffectId(20051))
        .unwrap();
    let budget = &mut RequestBudget::default();
    let ops = set_variant(&build, &tree, NodeId(635), other, NO_JEWELS, budget).unwrap();
    let switched = applied(&build, &ops, &tree);
    let nodes = &switched.passive_spec.nodes;
    assert!(nodes.contains(&NodeId(635)));
    assert!(!nodes.contains(&NodeId(9029)) && !nodes.contains(&NodeId(5252)));
    assert_eq!(
        ops.last(),
        Some(&Op::SetVariant {
            node: NodeId(635),
            effect: other
        })
    );
    let ops = dealloc(&build, &tree, NodeId(635), NO_JEWELS, budget).unwrap();
    let shrunk = applied(&build, &ops, &tree);
    assert!(
        !shrunk
            .passive_spec
            .nodes
            .iter()
            .any(|n| [635, 9029, 5252].contains(&n.0))
    );
}

#[test]
fn alloc_prunes_the_nodes_pob_drops_on_load_before_pathing() {
    let data = game_data();
    let tree = Tree::new(&data);
    let (_, build) = fixtures()
        .into_iter()
        .find(|(id, _)| id == "tree-orphan-notable-warrior-l50")
        .unwrap();
    let paths = Paths::new(&build, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
    let ops = paths.alloc(NodeId(9988)).unwrap();
    let mut nodes: Vec<u32> = applied(&build, &ops, &tree)
        .passive_spec
        .nodes
        .iter()
        .map(|node| node.0)
        .collect();
    nodes.sort_unstable();
    assert_eq!(nodes, [5852, 9988, 38646, 47175]);
}

#[test]
fn alloc_of_each_detached_quest_reward_node_is_the_node_alone() {
    let data = game_data();
    let tree = Tree::new(&data);
    let detached: Vec<NodeId> = (data.nodes().iter())
        .filter(|node| node.free_allocate && node.linked.is_empty())
        .map(|node| NodeId(node.id.get()))
        .collect();
    assert_eq!(detached.len(), 19);
    for (id, build) in fixtures() {
        let Ok(paths) = Paths::new(&build, &tree, NO_JEWELS, &mut RequestBudget::default()) else {
            continue;
        };
        for &node in &detached {
            assert_eq!(paths.distance(node), Some(1), "{id}: {node:?}");
            let ops = paths.alloc(node).unwrap();
            let (last, load) = ops.split_last().unwrap();
            assert_eq!(last, &Op::Alloc(node), "{id}: {node:?}");
            assert!(
                !load.iter().any(|op| matches!(op, Op::Alloc(_))),
                "{id}: {node:?}: {ops:?}"
            );
            let loaded = applied(&build, load, &tree);
            let settled = Paths::new(&loaded, &tree, NO_JEWELS, &mut RequestBudget::default());
            assert_eq!(
                settled.unwrap().alloc(node).unwrap(),
                [Op::Alloc(node)],
                "{id}: {node:?}"
            );
            let grown = applied(&build, &ops, &tree);
            assert!(grown.passive_spec.nodes.contains(&node), "{id}: {node:?}");
        }
    }
}

fn path_seeker(nodes: &str, overrides: &str) -> Build {
    let dir = repo().join("tests/crosscheck/golden/L4/empty-ranger-pathfinder-l1");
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

#[test]
fn paths_step_from_an_imported_path_of_the_sorceress() {
    let data = game_data();
    let tree = Tree::new(&data);
    let imported = path_seeker(
        "1583,50459,12183,16433",
        r#"<VariantOverride nodeId="16433" effectId="12795"/>"#,
    );
    let explicit = path_seeker("1583,50459,12183,16433,12795", "");
    let mut grown = Vec::new();
    for build in [&imported, &explicit] {
        let budget = &mut RequestBudget::default();
        let paths = Paths::new(build, &tree, NO_JEWELS, budget).unwrap();
        for node in [4739, 44871] {
            assert_eq!(paths.distance(NodeId(node)), Some(1), "{node}");
        }
        let ops = paths.alloc(NodeId(4739)).unwrap();
        assert_eq!(ops, [Op::Alloc(NodeId(4739))]);
        let refused = dealloc(build, &tree, NodeId(16433), NO_JEWELS, budget);
        assert!(
            matches!(refused, Err(BuildError::InvalidOp(OpFault::NotAllocatable))),
            "{refused:?}"
        );
        grown.push(applied(build, &ops, &tree));
    }
    let nodes = [1583, 50459, 12183, 16433, 12795, 4739].map(NodeId);
    assert_eq!(grown[0].passive_spec.nodes, nodes);
    assert!(grown[0].passive_spec.variant_overrides.is_empty());
    assert_eq!(grown[0], grown[1]);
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
fn paths_from_the_witch_start_path_of_the_sorceress_grants_win_over_its_weapon_set() {
    let data = game_data();
    let tree = Tree::new(&data);
    let build = sorceress_path_in_weapon_set_one(",12795");
    let paths = Paths::new(&build, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
    for node in [4739, 44871] {
        assert_eq!(paths.distance(NodeId(node)), Some(1), "{node}");
        assert_eq!(paths.path(NodeId(node)), Some(vec![NodeId(node)]), "{node}");
        assert_eq!(
            paths.alloc(NodeId(node)).unwrap(),
            [Op::Alloc(NodeId(node))],
            "{node}"
        );
    }
    let grown = applied(&build, &[Op::Alloc(NodeId(4739))], &tree);
    assert!(grown.passive_spec.nodes.contains(&NodeId(4739)));
    let unchosen = sorceress_path_in_weapon_set_one("");
    let paths = Paths::new(&unchosen, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
    for node in [4739, 44871] {
        let distance = paths.distance(NodeId(node)).unwrap();
        assert!(distance > 1, "{node}: {distance}");
        assert_ne!(
            paths.alloc(NodeId(node)).unwrap(),
            [Op::Alloc(NodeId(node))]
        );
    }
}
