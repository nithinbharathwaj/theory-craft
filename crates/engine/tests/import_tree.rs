//! `setup::import_tree` against the committed game data: one rebuild pass over the table PoB's
//! import leaves, and what it shares with `setup::resolve`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_build::Build;
use tc_core::RequestBudget;
use tc_engine::setup::{ImportedTree, import_tree, resolve};
use tc_engine::{CalcError, InvalidBuild};

use common::{DATA, WITCH, Xml};

/// A build whose spec has the class and ascendancy attributes `class`, the nodes `nodes` and
/// the spec children `children`.
fn build(class: &str, nodes: &str, children: &str) -> Build {
    Xml {
        spec: &format!(r#"{class} nodes="{nodes}""#),
        spec_children: children,
        ..Xml::default()
    }
    .build()
}

fn imported(build: &Build) -> ImportedTree<'static> {
    import_tree(&DATA, &build.passive_spec, &mut RequestBudget::default()).unwrap()
}

fn ids(tree: &ImportedTree<'_>) -> Vec<u32> {
    tree.allocated()
        .iter()
        .map(|allocated| allocated.node.id.get())
        .collect()
}

fn sorted(ids: &[u32]) -> Vec<u32> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids
}

const RANGER1: &str = r#"classInternalId="2" ascendancyInternalId="Ranger1""#;

#[test]
fn import_tree_connected_path_leaves_the_loads_allocation_in_its_order() {
    let path = "44871,56216,9485,60685,42736,4203,30555,53960,8975,61196,56045,11604,17088,16387,24958,41877,33463,58593,26556,59657";
    let build = build(WITCH, path, "");
    let tree = imported(&build);
    let setup = resolve(&build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap();
    let loaded: Vec<u32> = setup
        .allocated()
        .iter()
        .map(|allocated| allocated.node.id.get())
        .collect();
    assert_eq!(ids(&tree), loaded);
    assert_eq!(tree.allocated().len(), 21);
    assert_eq!(tree.pruned(), [] as [u32; 0]);
    assert_eq!(tree.unsupported(), [] as [&str; 0]);
}

#[test]
fn import_tree_disconnected_island_is_pruned_and_the_path_kept() {
    let tree = imported(&build(WITCH, "44871,56216,9485,53960,8975", ""));
    assert_eq!(sorted(tree.pruned()), [8975, 53960]);
    assert_eq!(sorted(&ids(&tree)), [9485, 44871, 54447, 56216]);
}

#[test]
fn import_tree_runs_one_pass_so_a_weapon_set_node_before_its_pruned_link_stays() {
    // 2254 (set 1) reaches the set 1 path 44871-56216-9485 through 60685 (both sets), which
    // cannot path through set 1 nodes. The table visits 2254 first, so the one pass keeps it
    // and drops 60685; the load's second pass drops 2254 too.
    let build = build(
        WITCH,
        "2254,9485,44871,56216,60685",
        r#"<WeaponSet1 nodes="2254,9485,44871,56216"/>"#,
    );
    let tree = imported(&build);
    assert_eq!(tree.pruned(), [60685]);
    assert!(ids(&tree).contains(&2254));
    let setup = resolve(&build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap();
    assert_eq!(setup.pruned(), [60685, 2254]);
}

#[test]
fn import_tree_ascendancy_node_before_its_pruned_link_stays() {
    // Deadeye: 35801 (set 1) reaches the start through 37336 (both sets) and 24295 (set 1);
    // 37336 cannot path through 24295. The table visits 35801 first.
    let tree = imported(&build(
        RANGER1,
        "24295,37336,35801",
        r#"<WeaponSet1 nodes="24295,35801"/>"#,
    ));
    assert_eq!(tree.pruned(), [37336]);
    assert_eq!(sorted(&ids(&tree)), [24295, 35801, 46990, 50459]);
}

#[test]
fn import_tree_ascendancy_node_after_its_pruned_link_goes_with_it() {
    // Abyssal Lich: the same shape as 24295-37336-35801, with 33141, 33570 and 36696, but the
    // table visits 33570 before 36696, so the one pass drops both.
    let tree = imported(&build(
        r#"classInternalId="1" ascendancyInternalId="Witch3b""#,
        "33141,33570,36696",
        r#"<WeaponSet1 nodes="33141,36696"/>"#,
    ));
    assert_eq!(tree.pruned(), [33570, 36696]);
}

#[test]
fn import_tree_file_order_leaves_the_same_pruned_set() {
    let sets = r#"<WeaponSet1 nodes="24295,35801"/>"#;
    let forward = imported(&build(RANGER1, "24295,37336,35801", sets));
    for order in ["35801,24295,37336", "35801,37336,24295,35801"] {
        let other = imported(&build(RANGER1, order, sets));
        assert_eq!(sorted(other.pruned()), sorted(forward.pruned()), "{order}");
        assert_eq!(sorted(&ids(&other)), sorted(&ids(&forward)), "{order}");
    }
}

#[test]
fn import_tree_allocation_order_follows_the_file_order() {
    let sets = r#"<WeaponSet1 nodes="24295,35801"/>"#;
    let forward = imported(&build(RANGER1, "24295,37336,35801", sets));
    let rotated = imported(&build(RANGER1, "35801,24295,37336", sets));
    assert_eq!(ids(&forward), [24295, 35801, 50459, 46990]);
    assert_eq!(ids(&rotated), [46990, 35801, 50459, 24295]);
}

#[test]
fn import_tree_infers_the_variant_its_requirement_nodes_agree_on() {
    // Master at Arms: 9029 and 5252 both require Brinerot (20051) of Lessons in War (635).
    let tree = imported(&build(
        r#"classInternalId="3" ascendancyInternalId="Duelist1""#,
        "42459,635,9029,5252",
        "",
    ));
    let variants: Vec<(u32, u32)> = tree
        .variants()
        .iter()
        .map(|(node, effect)| (node.get(), effect.get()))
        .collect();
    assert_eq!(variants, [(635, 20051)]);
    assert_eq!(tree.pruned(), [] as [u32; 0]);
}

#[test]
fn import_tree_with_an_allocate_from_radius_node_reports_the_prune_unsupported() {
    let tree = imported(&build(
        r#"classInternalId="11" ascendancyInternalId="Druid1""#,
        "11335,5571,47190,32905",
        "",
    ));
    assert_eq!(tree.unsupported(), ["tree.allocate_from_radius"]);
}

#[test]
fn import_tree_ascendancy_of_another_class_is_rejected() {
    let build = build(
        r#"classInternalId="1" ascendancyInternalId="Monk1""#,
        "",
        "",
    );
    let err = import_tree(&DATA, &build.passive_spec, &mut RequestBudget::default()).unwrap_err();
    assert!(
        matches!(
            err,
            CalcError::InvalidBuild(InvalidBuild::UnknownAscendancy)
        ),
        "{err:?}"
    );
}
