//! Pathing on the committed L4 fixtures with the committed game data.

#![allow(clippy::unwrap_used, clippy::panic)]
#![cfg(not(target_arch = "wasm32"))]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use tc_build::pathing::{Paths, dealloc, set_variant};
use tc_build::{Build, BuildError, EffectId, Limits, NodeId, Op, OpFault, Tree};
use tc_core::model::Modifier;
use tc_core::{ModSource, ParseResult, RequestBudget, canon};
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

/// `build` with its items read through `mods`.
fn read(mut build: Build, data: &GameData, mods: &dyn ModSource) -> Build {
    build
        .read_items(data, mods, &mut RequestBudget::default())
        .unwrap();
    build
}

fn fixtures(data: &GameData) -> Vec<(String, Build)> {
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
                read(build, data, data.oracle()),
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
    for (id, build) in fixtures(&data) {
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
    for (id, build) in fixtures(&data) {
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
    let (_, build) = fixtures(&data)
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
    for (id, build) in fixtures(&data) {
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

/// `tree-life-witch-l90` holding the item `text`, unequipped.
fn witch_with_item(text: &str) -> Build {
    let path = repo().join("tests/crosscheck/golden/L4/tree-life-witch-l90/build.xml");
    let xml = fs::read_to_string(path).unwrap().replacen(
        "<ItemSet ",
        &format!(r#"<Item id="1">{text}</Item><ItemSet "#),
        1,
    );
    Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap()
}

const VOICES: &str = "Rarity: UNIQUE
Voices
Sapphire
Variant: 2 Sinister Sockets
Variant: 3 Sinister Sockets
Variant: 4 Sinister Sockets
Selected Variant: 3
League: Runes of Aldur
Limited to: 1
{variant:1}Allocates 2 Sinister Jewel sockets
{variant:2}Allocates 3 Sinister Jewel sockets
{variant:3}Allocates 4 Sinister Jewel sockets
Corrupted";

const SPLIT_PERSONALITY: &str = "Rarity: UNIQUE
Split Personality
Ruby
Variant: Mercenary
Variant: Ranger
Selected Variant: 2
League: Runes of Aldur
Limited to: 1
{variant:2}Can Allocate Passive Skills from the Ranger's starting point
{variant:1}Can Allocate Passive Skills from the Mercenary's starting point
Corrupted";

const CONTROLLED_METAMORPHOSIS: &str = "Rarity: UNIQUE
Controlled Metamorphosis
Diamond
Limited to: 1
Radius: Variable
Only affects Passives in Medium Ring
Passives in Radius can be Allocated without being connected to your tree";

const FROM_NOTHING: &str = "Rarity: UNIQUE
From Nothing
Diamond
Limited to: 1
Radius: Small
Passives in radius of Oasis can be Allocated without being connected to your tree
Corrupted";

/// A Gold Amulet anointed with `{variant:1}` "Allocates Zarokh's Gift", a jewel socket, and
/// `{variant:2}` "Allocates Lust for Power", a notable, with variant `selected`.
fn anointed_amulet(selected: u32) -> String {
    format!(
        "Rarity: RARE
Doom Choker
Gold Amulet
Variant: Socket
Variant: Notable
Selected Variant: {selected}
Implicits: 2
{{variant:1}}{{enchant}}Allocates Zarokh's Gift
{{variant:2}}{{enchant}}Allocates Lust for Power"
    )
}

/// The oracle, and for each line it has no answer for, PoB2's parse of the forms the items here
/// use: ModParser.lua "allocates (%d+) sinister jewel sockets?", "allocates (.+)", "can allocate
/// passive skills from the (%a+)'s starting point" and "passives in radius can be allocated
/// without being connected to your tree"; no mods for any other line.
struct Pob<'m>(&'m dyn ModSource);

impl ModSource for Pob<'_> {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        if let Some(answer) = self.0.parse(line, budget)? {
            return Ok(Some(answer));
        }
        let lower = line.to_lowercase();
        let (name, value) = if let Some(passive) = lower.strip_prefix("allocates ") {
            let sinister = (passive.split_once(' '))
                .filter(|(_, rest)| rest.starts_with("sinister jewel socket"))
                .and_then(|(count, _)| count.parse::<u32>().ok());
            match sinister {
                Some(count) => (
                    "GrantedPassive",
                    format!(r#"{{"count":{count},"type":"SinisterJewelSockets"}}"#),
                ),
                None => ("GrantedPassive", format!(r#""{passive}""#)),
            }
        } else if let Some(class) = (lower.strip_prefix("can allocate passive skills from the "))
            .and_then(|rest| rest.strip_suffix("'s starting point"))
        {
            let mut letters = class.chars();
            let class: String = letters
                .next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .chain(letters)
                .collect();
            ("AlternateClassStart", format!(r#""{class}""#))
        } else if lower
            == "passives in radius can be allocated without being connected to your tree"
        {
            (
                "JewelData",
                r#"{"key":"intuitiveLeapLike","value":true}"#.to_owned(),
            )
        } else {
            return Ok(Some(ParseResult {
                mods: None,
                extra: Some(line.into()),
            }));
        };
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"LIST","value":{value}}}"#
        );
        let modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
        Ok(Some(ParseResult {
            mods: Some(vec![modifier]),
            extra: None,
        }))
    }
}

fn assert_unmodelled<T: std::fmt::Debug>(result: Result<T, BuildError>, what: &str) {
    match result {
        Err(BuildError::InvalidOp(OpFault::Unmodelled)) => {}
        other => panic!("{what}: {:?}", other.map(|_| ())),
    }
}

/// Asserts every tree edit and path query refuses `build` as unmodelled.
fn assert_all_unmodelled(build: &Build, tree: &Tree, what: &str) {
    let budget = &mut RequestBudget::default();
    let allocated = build.passive_spec.nodes[0];
    assert_unmodelled(Paths::new(build, tree, NO_JEWELS, budget), what);
    assert_unmodelled(dealloc(build, tree, allocated, NO_JEWELS, budget), what);
    let switch = set_variant(build, tree, NodeId(635), EffectId(20051), NO_JEWELS, budget);
    assert_unmodelled(switch, what);
    for op in [Op::Alloc(NodeId(4)), Op::Dealloc(allocated)] {
        let mut edited = build.clone();
        assert_unmodelled(edited.apply(&op, tree, budget), what);
        assert_eq!(&edited, build, "{what}");
    }
}

#[test]
fn tree_edits_refuse_a_build_whose_items_grant_sockets_or_change_roots() {
    let data = game_data();
    let tree = Tree::new(&data);
    let items = [
        ("Voices", VOICES.to_owned()),
        ("Split Personality", SPLIT_PERSONALITY.to_owned()),
        (
            "Controlled Metamorphosis",
            CONTROLLED_METAMORPHOSIS.to_owned(),
        ),
        ("From Nothing", FROM_NOTHING.to_owned()),
        ("Zarokh's Gift", anointed_amulet(1)),
    ];
    for (what, text) in items {
        let build = read(witch_with_item(&text), &data, &Pob(data.oracle()));
        assert_all_unmodelled(&build, &tree, what);
    }
}

#[test]
fn an_item_granting_a_notable_or_an_unselected_socket_leaves_paths_modelled() {
    let data = game_data();
    let tree = Tree::new(&data);
    let build = read(
        witch_with_item(&anointed_amulet(2)),
        &data,
        &Pob(data.oracle()),
    );
    let paths = Paths::new(&build, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
    let ops = paths.alloc(NodeId(4)).unwrap();
    assert_eq!(
        ops.len(),
        usize::try_from(paths.distance(NodeId(4)).unwrap()).unwrap()
    );
    assert!(
        applied(&build, &ops, &tree)
            .passive_spec
            .nodes
            .contains(&NodeId(4))
    );
}

#[test]
fn tree_edits_refuse_a_build_with_items_until_they_are_read() {
    let data = game_data();
    let tree = Tree::new(&data);
    let path = repo().join("tests/crosscheck/golden/L4/gear-armour-body-warrior-l50/build.xml");
    let xml = fs::read(path).unwrap();
    let unread = Build::from_xml(&xml, &Limits::default(), &mut RequestBudget::default()).unwrap();
    assert_all_unmodelled(&unread, &tree, "unread");
    let build = read(unread, &data, data.oracle());
    assert!(Paths::new(&build, &tree, NO_JEWELS, &mut RequestBudget::default()).is_ok());
}

#[test]
fn tree_edits_refuse_a_build_with_an_item_line_the_mod_source_cannot_answer() {
    let data = game_data();
    let tree = Tree::new(&data);
    let build = witch_with_item(CONTROLLED_METAMORPHOSIS);
    assert_all_unmodelled(&read(build, &data, data.oracle()), &tree, "unanswered");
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

/// `mods`, with no answer for the line `silent`.
struct Silent<'m>(&'m dyn ModSource, &'static str);

impl ModSource for Silent<'_> {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        if line == self.1 {
            Ok(None)
        } else {
            self.0.parse(line, budget)
        }
    }
}

/// `tree-life-witch-l90` holding a Gold Amulet with the line `line`, read through the oracle
/// with no answer for that line, which must be among the item's unanswered lines.
fn witch_with_unanswered(data: &GameData, line: &'static str) -> Build {
    let text = format!("Rarity: MAGIC\nGold Amulet\n{line}");
    let mods = Silent(data.oracle(), line);
    let item = tc_item::parse(
        &text,
        &tc_item::ItemData::new(data),
        &mods,
        &tc_item::Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap();
    assert!(item.unanswered.iter().any(|l| &**l == line), "{line}");
    read(witch_with_item(&text), data, &mods)
}

/// Asserts paths reach node 4 on `build` and allocating it applies.
fn assert_modelled(build: &Build, tree: &Tree, what: &str) {
    let paths = Paths::new(build, tree, NO_JEWELS, &mut RequestBudget::default())
        .unwrap_or_else(|err| panic!("{what}: {err:?}"));
    let ops = paths.alloc(NodeId(4)).unwrap();
    assert!(
        applied(build, &ops, tree)
            .passive_spec
            .nodes
            .contains(&NodeId(4)),
        "{what}"
    );
}

#[test]
fn unanswered_item_lines_that_cannot_change_the_roots_leave_paths_modelled() {
    let data = game_data();
    let tree = Tree::new(&data);
    for line in [
        "+5 to Strength",
        "Allocates Lust for Power",
        "25% reduced Effect of Small Passive Skills in Radius",
    ] {
        assert_modelled(&witch_with_unanswered(&data, line), &tree, line);
    }
}

#[test]
fn unanswered_allocates_item_lines_that_may_change_the_roots_refuse_tree_edits() {
    let data = game_data();
    let tree = Tree::new(&data);
    for line in [
        "Allocates Jewel Socket",
        "Allocates Zarokh's Gift",
        "Allocates 3 Sinister Jewel sockets",
        "Allocates Lust for Power if you have the matching modifier on Forbidden Flame",
        "Can Allocate Passive Skills from the Ranger's starting point",
    ] {
        assert_all_unmodelled(&witch_with_unanswered(&data, line), &tree, line);
    }
}

/// A mod source that fails every line with `error`.
struct Failing(fn(&RequestBudget) -> tc_core::Error);

impl ModSource for Failing {
    fn parse(
        &self,
        _: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        Err((self.0)(budget))
    }
}

fn amulet() -> Build {
    witch_with_item("Rarity: MAGIC\nGold Amulet\n+5 to Strength")
}

#[test]
fn read_items_reports_an_exhausted_budget_in_stage_build_items() {
    use tc_core::budget::{BudgetExceeded, BudgetLimits, Counter};

    let data = game_data();
    let mut build = amulet();
    let mut budget = RequestBudget::new(BudgetLimits::default().with(Counter::Memory, 0));
    let err = build
        .read_items(&data, data.oracle(), &mut budget)
        .unwrap_err();
    let BuildError::BudgetExceeded(BudgetExceeded { stage, counter }) = err else {
        panic!("{err:?}");
    };
    assert_eq!((stage, counter), ("build.items", Counter::Memory));
    assert_eq!(budget.stage(), RequestBudget::default().stage());
    let source = Failing(|budget| {
        tc_core::Error::BudgetExceeded(BudgetExceeded {
            stage: budget.stage(),
            counter: Counter::Iterations,
        })
    });
    let err = (build.read_items(&data, &source, &mut RequestBudget::default())).unwrap_err();
    let BuildError::BudgetExceeded(BudgetExceeded { stage, counter }) = err else {
        panic!("{err:?}");
    };
    assert_eq!((stage, counter), ("build.items", Counter::Iterations));
}

#[test]
fn read_items_reports_a_failing_mod_source() {
    let data = game_data();
    let source = Failing(|_| tc_core::Error::IntKeyOutOfRange);
    let err = (amulet().read_items(&data, &source, &mut RequestBudget::default())).unwrap_err();
    assert!(
        matches!(err, BuildError::ModSource(tc_core::Error::IntKeyOutOfRange)),
        "{err:?}"
    );
}

#[test]
fn an_item_naming_no_known_base_refuses_tree_edits() {
    let data = game_data();
    let tree = Tree::new(&data);
    let build = read(
        witch_with_item("Rarity: NORMAL\nNo Such Base"),
        &data,
        data.oracle(),
    );
    assert_all_unmodelled(&build, &tree, "no base");
}
