//! Pathing on the committed L4 fixtures with the committed game data.

#![allow(clippy::unwrap_used, clippy::panic)]
#![cfg(not(target_arch = "wasm32"))]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use tc_build::pathing::{Paths, dealloc, set_ascendancy, set_variant};
use tc_build::{AscendancyId, Build, BuildError, EffectId, Limits, NodeId, Op, OpFault, Tree};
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
                    | OpFault::WeaponSetBranch,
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
fn ascendancy_change_on_master_at_arms_prunes_its_warband_passives_in_the_main_tree() {
    let data = game_data();
    let tree = Tree::new(&data);
    let dir = repo().join("tests/crosscheck/golden/L4/tree-variant-inferred-duelist-l50");
    let xml = fs::read_to_string(dir.join("build.xml")).unwrap();
    let build = Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap();
    let duelist = data
        .classes()
        .iter()
        .find(|c| &*c.name == "Duelist")
        .unwrap();
    let start = |id: &str| {
        let found = (duelist.ascendancies.iter())
            .find(|a| a.internal_id.as_deref() == Some(id))
            .unwrap();
        NodeId(found.start_node.unwrap().get())
    };
    let other = AscendancyId("Duelist2".to_owned());
    let budget = &mut RequestBudget::default();
    let ops = set_ascendancy(&build, &tree, Some(&other), NO_JEWELS, budget).unwrap();
    assert_eq!(ops.last(), Some(&Op::SetAscendancy(Some(other.clone()))));
    let changed = applied(&build, &ops, &tree);
    let nodes = &changed.passive_spec.nodes;
    for gone in [635, 9029, 5252] {
        assert!(!nodes.contains(&NodeId(gone)), "{gone} is still allocated");
    }
    assert!(!nodes.contains(&start("Duelist1")));
    assert!(nodes.contains(&start("Duelist2")));
    assert_eq!(changed.passive_spec.ascendancy, Some(other));
    let unknown = set_ascendancy(
        &build,
        &tree,
        Some(&AscendancyId("Witch1".to_owned())),
        NO_JEWELS,
        budget,
    );
    assert!(matches!(
        unknown,
        Err(BuildError::InvalidOp(OpFault::UnknownAscendancy))
    ));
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
