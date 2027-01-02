//! Resolving a build's passive spec against the game data, before any ModDb work (design note
//! 0003 §4).

// Behaviour reference: src/Classes/PassiveSpec.lua Load, SelectClass, SelectAscendClass,
// SwitchAttributeNode, BuildAllDependsAndPaths § switchable nodes @ 0ed218c5; Load's final
// BuildAllDependsAndPaths (line 276), BuildAllDependsAndPaths § AlternateClassStart (lines
// 1636-1642) @ 868135ae; Load § importChoice, AttributeOverride (lines 224-284),
// SwitchAttributeNode § unlockedBy (lines 2958-2990) @ 60e8e7c4

use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;
use std::sync::Arc;

use tc_build::{Build, InactiveSpecClass, LegacyId, NodeId as SavedNode, WeaponSet};
use tc_core::budget::Counter;
use tc_core::calc::pob_math::lua_table::LuaTable;
use tc_core::model::{ModName, Modifier};
use tc_core::{ModSource, RequestBudget};
use tc_data::{
    Ascendancy, Class, EffectId, GameData, Node, NodeId, NodeKind, NodeOption, NodeOptions,
};

use super::config::ConfigTab;
use super::gear::read_weapons;
use super::prune::{Allocated, BYTES_PER_NODE, prune};
use super::skills::{Equipped, SetupOverride, SkillSetup, resolve_skills};
use super::tables::{TREE_CLASSES, Tables};
use super::tree::weapon_set;
use super::variants::Variants;
use super::walk::{Walk, walk};
use crate::{CalcError, InvalidBuild, StageId};

/// A build's passive spec, resolved against the game data.
#[derive(Clone, Debug)]
pub struct Setup<'d> {
    class: &'d Class,
    ascendancy: &'d Ascendancy,
    class_start: AllocatedNode<'d>,
    ascendancy_start: Option<AllocatedNode<'d>>,
    saved: Box<[AllocatedNode<'d>]>,
    unknown: Box<[u32]>,
    allocated: Box<[AllocatedNode<'d>]>,
    pruned: Box<[u32]>,
    notables: Notables,
    unsupported: Box<[&'static str]>,
    variants: BTreeMap<NodeId, EffectId>,
    skills: SkillSetup<'d>,
    config: ConfigTab<'d>,
}

/// PoB's `allocatedNotableCount` and `allocatedSmithBodyArmourNodeCount`, as the spec holds them
/// after the load.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Notables {
    /// The allocated notables.
    pub all: u32,
    /// Those that apply to Body Armour, `applyToArmour`.
    pub armour: u32,
}

/// An allocated tree node with the stats it has for the build's class, ascendancy, attribute
/// and variant choices; read their mods with [`mods`](Self::mods).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct AllocatedNode<'d> {
    /// The tree node.
    pub node: &'d Node,
    /// Its stat lines: its own, a switchable node's option, the chosen attribute's or variant's,
    /// or an unchosen ascendancy variant node's listing.
    pub stats: &'d [Box<str>],
    mods: NodeMods<'d>,
    /// The id its mods are sourced with, `Tree:<id>`.
    pub source: NodeId,
    /// Its keystone mod; a replaced node has none.
    pub keystone_mod: Option<&'d Modifier>,
    /// The weapon set it is allocated for, if any.
    pub weapon_set: Option<WeaponSet>,
}

/// Where an allocated node's mods come from: the node's own data, an option's data, or the
/// load's parse of the node's variant listing.
#[derive(Clone, Debug)]
enum NodeMods<'d> {
    Own(&'d [Modifier]),
    Option(&'d [Modifier]),
    Listing(Arc<[Modifier]>),
}

impl<'d> AllocatedNode<'d> {
    /// The mods the data holds for [`stats`](Self::stats), or those the load parses from them.
    #[must_use]
    pub fn mods(&self) -> &[Modifier] {
        match &self.mods {
            NodeMods::Own(mods) | NodeMods::Option(mods) => mods,
            NodeMods::Listing(mods) => mods,
        }
    }

    /// Reports whether the node still has its own stats: no option or variant listing replaced
    /// them. Only such a node gets the `ConnectedTo<Class>Start` flags of its data mods.
    pub(super) fn keeps_own_stats(&self) -> bool {
        matches!(self.mods, NodeMods::Own(_))
    }

    /// Replaces the node's stats and mods with `option`'s. Sets `source` to the node's
    /// id and drops the keystone mod.
    pub(super) fn take_option(&mut self, option: &'d NodeOption) {
        self.stats = &option.stats;
        self.mods = NodeMods::Option(&option.mods);
        self.source = self.node.id;
        self.keystone_mod = None;
    }

    /// PoB's `allocMode`: 0 for both weapon sets, else the set's number; `None` for a weapon set
    /// the engine does not know.
    #[must_use]
    pub fn alloc_mode(&self) -> Option<u8> {
        match self.weapon_set {
            None => Some(0),
            Some(WeaponSet::First) => Some(1),
            Some(WeaponSet::Second) => Some(2),
            Some(WeaponSet::Third) => Some(3),
            Some(_) => None,
        }
    }
}

impl<'d> Setup<'d> {
    /// The character's class.
    #[must_use]
    pub fn class(&self) -> &'d Class {
        self.class
    }

    /// The character's ascendancy; PoB's index 0, `None`, when it has none.
    #[must_use]
    pub fn ascendancy(&self) -> &'d Ascendancy {
        self.ascendancy
    }

    /// The class's start node, which `SelectClass` allocates.
    #[must_use]
    pub fn class_start(&self) -> &AllocatedNode<'d> {
        &self.class_start
    }

    /// The ascendancy's start node, which `SelectAscendClass` allocates, if it has one.
    #[must_use]
    pub fn ascendancy_start(&self) -> Option<&AllocatedNode<'d>> {
        self.ascendancy_start.as_ref()
    }

    /// The saved nodes the tree has, in saved order, repeats kept, then the multiple-choice
    /// options the load imports from variant overrides.
    #[must_use]
    pub fn saved(&self) -> &[AllocatedNode<'d>] {
        &self.saved
    }

    /// The saved ids that are no tree node, in saved order. PoB makes cluster jewel subgraph
    /// nodes of them, which the engine does not calculate.
    #[must_use]
    pub fn unknown(&self) -> &[u32] {
        &self.unknown
    }

    /// The nodes the load leaves allocated, in the order `initEnv` merges them: `pairs` over its
    /// copy of the spec's node table.
    #[must_use]
    pub fn allocated(&self) -> &[AllocatedNode<'d>] {
        &self.allocated
    }

    /// The saved nodes the load deallocates because no allocated path reaches a start node or
    /// the variant they require is not chosen, in the order PoB deallocates them.
    #[must_use]
    pub fn pruned(&self) -> &[u32] {
        &self.pruned
    }

    /// The allocated notable counts the spec holds after the load.
    #[must_use]
    pub fn notables(&self) -> Notables {
        self.notables
    }

    /// The prune rules the load needed that the engine does not model, as diagnostic mechanics:
    /// `tree.allocate_from_radius` when an allocated ascendancy node lets nodes near keystones be
    /// allocated unconnected, `tree.unlock_constraint` when a pruned node's dependents change the
    /// table's layout mid-iteration. With either, [`pruned`](Self::pruned) and
    /// [`allocated`](Self::allocated) may differ from PoB's. `tree.alternate_class_start` when an
    /// allocated node lets nodes be allocated from another class's start, which the prune does
    /// not model either.
    #[must_use]
    pub fn unsupported(&self) -> &[&'static str] {
        &self.unsupported
    }

    /// The variant each multiple-choice variant node has after the load, saved or inferred from
    /// the allocated nodes that require it; a deallocated node has none.
    #[must_use]
    pub fn variants(&self) -> &BTreeMap<NodeId, EffectId> {
        &self.variants
    }

    /// The skill setup: the env's socket groups, main socket group and weapon set.
    #[must_use]
    pub fn skills(&self) -> &SkillSetup<'d> {
        &self.skills
    }

    pub(crate) fn config(&self) -> &ConfigTab<'d> {
        &self.config
    }
}

/// Resolves `build`'s passive spec against `data` as PoB loads it, charging `budget` for each
/// saved node before reading it, then its skill setup, reading the weapons' item text with
/// `source`.
///
/// # Errors
///
/// [`CalcError::InvalidBuild`] when PoB would refuse the build or the data has no tree for it;
/// [`CalcError::ModSource`] when `source` fails on a weapon's mod line;
/// [`CalcError::BudgetExceeded`].
pub fn resolve<'d>(
    build: &Build,
    data: &'d GameData,
    source: &dyn ModSource,
    budget: &mut RequestBudget,
) -> Result<Setup<'d>, CalcError> {
    let spec = &build.passive_spec;
    let version = spec.tree_version.as_str();
    if data.manifest().tree_version != version {
        return Err(CalcError::InvalidBuild(InvalidBuild::TreeUnavailable {
            version,
        }));
    }
    let (class, ascendancy) = class_and_ascendancy(build, data)?;
    check_inactive_specs(build, data, budget)?;

    let resolver = Resolver {
        build,
        data,
        class,
        ascendancy,
    };
    let class_start = resolver
        .node(class.start_node, None)
        .ok_or(CalcError::InvalidBuild(InvalidBuild::UnknownClass {
            class: class.id,
        }))?;
    let ascendancy_start = match ascendancy.start_node {
        Some(start) => Some(
            resolver
                .node(start, None)
                .ok_or(CalcError::InvalidBuild(InvalidBuild::UnknownAscendancy))?,
        ),
        None => None,
    };
    let (mut saved, unknown) = resolver.saved(budget)?;
    let starts = [Some(&class_start), ascendancy_start.as_ref()];
    let nodes: Vec<&AllocatedNode<'d>> = starts.into_iter().flatten().chain(&saved).collect();
    let mut variants = Variants::choose(spec, data, &nodes, budget)?;
    for allocated in &mut saved {
        variants.apply(allocated);
    }
    let nodes: Vec<&AllocatedNode<'d>> = starts.into_iter().flatten().chain(&saved).collect();
    let load = Load::replay(data, &nodes, &mut variants, budget)?;
    relist(&mut saved, source, budget)?;
    resolver.unlock_attributes(&mut saved, &load.after_import, budget)?;
    let nodes: Vec<&AllocatedNode<'d>> = starts.into_iter().flatten().chain(&saved).collect();
    let by_id: BTreeMap<u32, &AllocatedNode<'d>> = nodes
        .iter()
        .map(|&allocated| (allocated.node.id.get(), allocated))
        .collect();
    let allocated: Box<[AllocatedNode<'d>]> = load
        .order
        .iter()
        .filter_map(|id| by_id.get(id).map(|&allocated| allocated.clone()))
        .collect();
    let skills = skills(
        build,
        data,
        &allocated,
        source,
        &SetupOverride::default(),
        budget,
    )?;
    Ok(Setup {
        class,
        ascendancy,
        class_start,
        ascendancy_start,
        saved: saved.into(),
        unknown: unknown.into(),
        allocated,
        pruned: load.pruned.into(),
        notables: load.notables,
        unsupported: load.unsupported.into(),
        variants: variants.into_chosen(),
        skills,
        config: ConfigTab::new(build, data, budget)?,
    })
}

/// `base`, the setup [`resolve`] gives for `build`, with its skill setup resolved again with the
/// main group and weapon set `setup_override` gives instead of those the build implies; the
/// class and tree resolution are kept.
///
/// # Errors
///
/// [`CalcError::ModSource`] when `source` fails on a weapon's mod line;
/// [`CalcError::SkillData`] when a skill record the build names does not decode;
/// [`CalcError::BudgetExceeded`].
pub fn resolve_with<'d>(
    base: &Setup<'d>,
    build: &Build,
    data: &'d GameData,
    source: &dyn ModSource,
    setup_override: &SetupOverride,
    budget: &mut RequestBudget,
) -> Result<Setup<'d>, CalcError> {
    let nodes = base
        .saved
        .len()
        .saturating_add(base.allocated.len())
        .saturating_add(base.unknown.len())
        .saturating_add(base.pruned.len());
    budget.reserve_bytes(nodes.saturating_mul(size_of::<AllocatedNode<'_>>()))?;
    let skills = skills(build, data, &base.allocated, source, setup_override, budget)?;
    Ok(Setup {
        class: base.class,
        ascendancy: base.ascendancy,
        class_start: base.class_start.clone(),
        ascendancy_start: base.ascendancy_start.clone(),
        saved: base.saved.clone(),
        unknown: base.unknown.clone(),
        allocated: base.allocated.clone(),
        pruned: base.pruned.clone(),
        notables: base.notables,
        unsupported: base.unsupported.clone(),
        variants: base.variants.clone(),
        skills,
        config: base.config.clone(),
    })
}

/// The skill setup of `build`, with the tree nodes `allocated`, the weapons of each weapon set
/// read with `source` and `setup_override`'s main group and weapon set.
fn skills<'d>(
    build: &Build,
    data: &'d GameData,
    allocated: &[AllocatedNode<'d>],
    source: &dyn ModSource,
    setup_override: &SetupOverride,
    budget: &mut RequestBudget,
) -> Result<SkillSetup<'d>, CalcError> {
    let items = build.items.as_ref();
    let weapons = read_weapons(items, data, source, budget)?;
    resolve_skills(
        build,
        data,
        allocated,
        &Equipped {
            active: weapon_set(items),
            weapons: &weapons,
        },
        setup_override,
        budget,
    )
}

/// The active spec's class and ascendancy.
fn class_and_ascendancy<'d>(
    build: &Build,
    data: &'d GameData,
) -> Result<(&'d Class, &'d Ascendancy), CalcError> {
    let spec = &build.passive_spec;
    let class = data
        .classes()
        .iter()
        .find(|class| class.id == spec.class.0)
        .ok_or(CalcError::InvalidBuild(InvalidBuild::UnknownClass {
            class: spec.class.0,
        }))?;
    let ascendancy = match &spec.ascendancy {
        None => class
            .ascendancies
            .iter()
            .find(|ascendancy| ascendancy.index == 0),
        Some(id) => class
            .ascendancies
            .iter()
            .find(|ascendancy| ascendancy.internal_id.as_deref() == Some(id.0.as_str())),
    }
    .ok_or(CalcError::InvalidBuild(InvalidBuild::UnknownAscendancy))?;
    Ok((class, ascendancy))
}

/// What loading the spec leaves: the merge order, the pruned nodes and the notable counts.
struct Load {
    order: Vec<u32>,
    /// The nodes allocated after `ImportFromNodeList`'s pass, which unlock attribute options.
    after_import: BTreeSet<u32>,
    pruned: Vec<u32>,
    notables: Notables,
    unsupported: Vec<&'static str>,
}

impl Load {
    /// Replays the history of the spec's node table on the LuaJIT table model. `Init` allocates
    /// the default class's start node; the load stores nil for every node but the start nodes, in
    /// ascending id (`ResetNodes`), swaps the start nodes (`SelectClass`, `SelectAscendClass`) and
    /// allocates `nodes` in order. Then [`REBUILDS`] passes of `BuildAllDependsAndPaths` each
    /// deallocate the nodes whose variant requirement is not met, count the allocated notables
    /// and prune; the spec keeps the last pass's counts, taken after every earlier prune.
    /// `initEnv` iterates a copy of the table.
    fn replay(
        data: &GameData,
        nodes: &[&AllocatedNode<'_>],
        variants: &mut Variants,
        budget: &mut RequestBudget,
    ) -> Result<Self, CalcError> {
        budget.charge_iter(
            Counter::Iterations,
            data.nodes().len().saturating_add(nodes.len()),
        )?;
        budget.reserve_bytes(nodes.len().saturating_mul(BYTES_PER_NODE))?;
        let mut table = loaded_table(data, nodes)?;
        let mut graph: BTreeMap<u32, Allocated<'_>> = nodes
            .iter()
            .map(|allocated| {
                let node = allocated.node;
                let mode = allocated.alloc_mode().unwrap_or(0);
                let start = matches!(node.kind, NodeKind::ClassStart | NodeKind::AscendancyStart);
                let prune_node = Allocated {
                    start,
                    free: node.free_allocate,
                    ascendancy: node.ascendancy.is_some(),
                    mode,
                    linked: &node.linked,
                };
                (node.id.get(), prune_node)
            })
            .collect();
        let constrained = constrained(data, budget)?;
        let mut unsupported = unmodelled_roots(nodes);
        let distinct: BTreeMap<u32, &AllocatedNode<'_>> = nodes
            .iter()
            .map(|&allocated| (allocated.node.id.get(), allocated))
            .collect();
        let mut pruned = Vec::new();
        let mut notables = Notables::default();
        let mut after_import = BTreeSet::new();
        for pass in 0..REBUILDS {
            let order: Vec<u32> = table.keys().map(i32::unsigned_abs).collect();
            budget.charge_iter(Counter::Iterations, order.len())?;
            for id in variants.deallocate_unmet(&order, &distinct, &mut graph) {
                table
                    .store_nil(key(NodeId::new(id))?)
                    .map_err(CalcError::LuaTable)?;
                pruned.push(id);
            }
            notables = count_notables(&distinct, &graph);
            for node in prune(&order, &mut graph, &constrained, budget)? {
                let id = NodeId::new(node.id);
                let key = key(id)?;
                let moves = !table.has_slot(key).map_err(CalcError::LuaTable)?;
                if moves && !unsupported.contains(&"tree.unlock_constraint") {
                    unsupported.push("tree.unlock_constraint");
                }
                table.store_nil(key).map_err(CalcError::LuaTable)?;
                variants.forget(id);
                if node.allocated {
                    pruned.push(node.id);
                }
            }
            if pass == 0 {
                budget.reserve_bytes(graph.len().saturating_mul(size_of::<u32>()))?;
                after_import = graph.keys().copied().collect();
            }
        }
        let order = table
            .copied()
            .map_err(CalcError::LuaTable)?
            .keys()
            .map(i32::unsigned_abs)
            .collect();
        Ok(Self {
            order,
            after_import,
            pruned,
            notables,
            unsupported,
        })
    }
}

/// The root rules of `nodes` the prune does not model, as diagnostic mechanics.
fn unmodelled_roots(nodes: &[&AllocatedNode<'_>]) -> Vec<&'static str> {
    let mut unsupported = Vec::new();
    // Behaviour reference: PassiveSpec.lua BuildAllDependsAndPaths, intuitiveLeapLikeNodes
    // (lines 1524-1531) and the prune's exemption (lines 2010-2033) @ 0ed218c5
    let leaps = nodes.iter().any(|allocated| {
        allocated.node.ascendancy.is_some() && root_mods(allocated).any(allocates_from_radius)
    });
    if leaps {
        unsupported.push("tree.allocate_from_radius");
    }
    if nodes
        .iter()
        .any(|allocated| root_mods(allocated).any(starts_elsewhere))
    {
        unsupported.push("tree.alternate_class_start");
    }
    unsupported
}

/// The `BuildAllDependsAndPaths` passes a load runs: `ImportFromNodeList`'s, the one that ends
/// `Load`, and `PostLoad`'s, through `BuildClusterJewelGraphs`.
// Behaviour reference: PassiveSpec.lua Load (line 276), ImportFromNodeList (line 492),
// BuildClusterJewelGraphs (line 2329) @ 868135ae
const REBUILDS: usize = 3;

/// The allocated notables among `nodes` that `graph` still holds, and those that apply to Body
/// Armour.
// Behaviour reference: PassiveSpec.lua BuildAllDependsAndPaths (lines 1953-1997) @ 868135ae
fn count_notables(
    nodes: &BTreeMap<u32, &AllocatedNode<'_>>,
    graph: &BTreeMap<u32, Allocated<'_>>,
) -> Notables {
    let mut notables = Notables::default();
    let allocated = nodes
        .values()
        .map(|allocated| allocated.node)
        .filter(|node| node.kind == NodeKind::Notable && graph.contains_key(&node.id.get()));
    for node in allocated {
        notables.all = notables.all.saturating_add(1);
        if node.apply_to_armour {
            notables.armour = notables.armour.saturating_add(1);
        }
    }
    notables
}

/// Whether `modifier` is an `AllocateFromNodeRadius` mod, Entwined Realities' rule.
fn allocates_from_radius(modifier: &Modifier) -> bool {
    matches!(&modifier.name, ModName::Stat(stat) if stat.pob_name() == "AllocateFromNodeRadius")
}

/// Whether `modifier` is an `AlternateClassStart` mod, which lets nodes be allocated from another
/// class's start.
fn starts_elsewhere(modifier: &Modifier) -> bool {
    matches!(&modifier.name, ModName::Stat(stat) if stat.pob_name() == "AlternateClassStart")
}

/// The nodes each node's prune deallocates with it, the tree's `unlockConstraint` turned
/// around, ascending by id.
// Behaviour reference: PassiveSpec.lua BuildAllDependsAndPaths (lines 1621-1628) @ 0ed218c5
fn constrained(
    data: &GameData,
    budget: &mut RequestBudget,
) -> Result<BTreeMap<u32, Vec<u32>>, CalcError> {
    let mut constrained: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for node in data.nodes() {
        budget.charge_iter(Counter::Iterations, node.unlock_constraint.len())?;
        for constraint in &node.unlock_constraint {
            constrained
                .entry(constraint.get())
                .or_default()
                .push(node.id.get());
        }
    }
    Ok(constrained)
}

/// The spec's node table after the load allocates `nodes`, before it prunes.
fn loaded_table(data: &GameData, nodes: &[&AllocatedNode<'_>]) -> Result<LuaTable, CalcError> {
    let dex = Tables::new(data).constant(TREE_CLASSES, "DexClass")?;
    let initial = data
        .classes()
        .iter()
        .find(|class| f64::from(class.id).total_cmp(&dex).is_eq())
        .ok_or(CalcError::MissingData {
            table: TREE_CLASSES,
            key: "DexClass",
        })?;
    let mut table = LuaTable::new();
    table
        .insert(key(initial.start_node)?)
        .map_err(CalcError::LuaTable)?;
    for node in data.nodes() {
        if !matches!(node.kind, NodeKind::ClassStart | NodeKind::AscendancyStart) {
            table
                .store_nil(key(node.id)?)
                .map_err(CalcError::LuaTable)?;
        }
    }
    table
        .store_nil(key(initial.start_node)?)
        .map_err(CalcError::LuaTable)?;
    for allocated in nodes {
        table
            .insert(key(allocated.node.id)?)
            .map_err(CalcError::LuaTable)?;
    }
    Ok(table)
}

/// A node id as the table's integer key.
fn key(id: NodeId) -> Result<i32, CalcError> {
    i32::try_from(id.get()).map_err(|_| CalcError::LuaTable(tc_core::Error::IntKeyOutOfRange))
}

/// Rejects the build if an inactive spec makes PoB's load fail.
fn check_inactive_specs(
    build: &Build,
    data: &GameData,
    budget: &mut RequestBudget,
) -> Result<(), CalcError> {
    let version = build.passive_spec.tree_version.as_str();
    budget.charge_iter(Counter::Iterations, build.inactive_spec_classes.len())?;
    for (index, inactive) in build.inactive_spec_classes.iter().enumerate() {
        check_inactive(inactive, data, version).map_err(|problem| {
            CalcError::InvalidBuild(match problem {
                Inactive::Tree => InvalidBuild::InactiveSpecTree { index },
                Inactive::Class => InvalidBuild::InactiveSpecClass { index },
            })
        })?;
    }
    Ok(())
}

/// Why an inactive spec makes PoB's load fail.
enum Inactive {
    Tree,
    Class,
}

/// Whether PoB loads `spec`'s class: it skips a spec whose class or ascendancy ends absent, and
/// aborts on a class the tree does not have.
fn check_inactive(
    spec: &InactiveSpecClass,
    data: &GameData,
    version: &str,
) -> Result<(), Inactive> {
    if spec.tree_version != version {
        return Err(Inactive::Tree);
    }
    let is_class = |id: f64| {
        data.classes()
            .iter()
            .any(|class| f64::from(class.id).total_cmp(&id).is_eq())
    };
    let class = match spec.class_internal_id {
        Some(id) if is_class(id) => LegacyId::Number(id),
        _ => spec.class_fallback,
    };
    let names_ascendancy = spec
        .ascendancy_internal_id
        .as_deref()
        .is_some_and(|wanted| {
            data.classes().iter().any(|class| {
                class
                    .ascendancies
                    .iter()
                    .any(|ascendancy| ascendancy.internal_id.as_deref() == Some(wanted))
            })
        });
    if class == LegacyId::Absent
        || (!names_ascendancy && spec.ascendancy_fallback == LegacyId::Absent)
    {
        return Ok(());
    }
    match class {
        LegacyId::Number(id) if is_class(id) => Ok(()),
        _ => Err(Inactive::Class),
    }
}

/// What resolving a node needs.
struct Resolver<'b, 'd> {
    build: &'b Build,
    data: &'d GameData,
    class: &'d Class,
    ascendancy: &'d Ascendancy,
}

impl<'d> Resolver<'_, 'd> {
    /// The saved nodes the tree has, then the options the load imports, each charged before it
    /// is read, and the saved ids that are no tree node.
    fn saved(
        &self,
        budget: &mut RequestBudget,
    ) -> Result<(Vec<AllocatedNode<'d>>, Vec<u32>), CalcError> {
        let spec = &self.build.passive_spec;
        let imported = spec.imported_choices(self.data, budget)?;
        let count = spec.nodes.len().saturating_add(imported.len());
        budget.charge_iter(Counter::Iterations, count)?;
        budget.reserve_bytes(count.saturating_mul(size_of::<AllocatedNode<'_>>()))?;
        let mut saved = Vec::with_capacity(count);
        let mut unknown = Vec::new();
        for &SavedNode(id) in spec.nodes.iter().chain(&imported) {
            let weapon_set = spec.weapon_sets.get(&SavedNode(id)).copied();
            match self.node(NodeId::new(id), weapon_set) {
                Some(node) => saved.push(node),
                None => unknown.push(id),
            }
        }
        Ok((saved, unknown))
    }

    /// Gives each of `saved` the attribute option its override picks when one of the option's
    /// unlocking nodes is among `allocated`, the nodes allocated when the load switches them.
    fn unlock_attributes(
        &self,
        saved: &mut [AllocatedNode<'d>],
        allocated: &BTreeSet<u32>,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        budget.charge_iter(Counter::Iterations, saved.len())?;
        for node in saved {
            if let Some(option) = self.attribute(node.node)
                && (option.unlocked_by.iter()).any(|id| allocated.contains(&id.get()))
            {
                node.take_option(option);
            }
        }
        Ok(())
    }

    /// The tree node `id` with the stats the build gives it, or `None` when the tree has no such
    /// node.
    fn node(&self, id: NodeId, weapon_set: Option<WeaponSet>) -> Option<AllocatedNode<'d>> {
        let node = self.data.node(id)?;
        let own = AllocatedNode {
            node,
            stats: &node.stats,
            mods: NodeMods::Own(&node.mods),
            source: node.id,
            keystone_mod: node.keystone_mod.as_ref(),
            weapon_set,
        };
        let mut allocated = own;
        if let Some(option) = node.switched_to(&self.class.name, Some(&self.ascendancy.name)) {
            allocated.take_option(option);
            allocated.source = option.id.unwrap_or(node.id);
        }
        if let Some(option) = self
            .attribute(node)
            .filter(|option| option.unlocked_by.is_empty())
        {
            allocated.take_option(option);
        }
        Some(allocated)
    }

    /// The option the build's attribute override picks for the attribute node `node`, by name;
    /// `None` without an override or when the node has no option of that name.
    fn attribute(&self, node: &'d Node) -> Option<&'d NodeOption> {
        let attribute =
            (self.build.passive_spec.attribute_overrides).get(&SavedNode(node.id.get()))?;
        let NodeOptions::Choices(choices) = &node.options else {
            return None;
        };
        choices
            .iter()
            .filter(|_| node.is_attribute)
            .find(|option| option.name.as_deref() == Some(attribute.name()))
    }
}

/// Gives each ascendancy node of `saved` that has no chosen variant the stats and mods PoB
/// parses again from its variant listing, when the load rebuilds its paths, parsing each node
/// once for all its repeats. A listing line the source has no answer for leaves it no mods; the
/// tree stage reports that line.
// Behaviour reference: src/Classes/PassiveSpec.lua BuildAllDependsAndPaths (lines 1686-1690),
// src/Classes/PassiveTree.lua ProcessNode (lines 616-629) @ 60e8e7c4
fn relist(
    saved: &mut [AllocatedNode<'_>],
    source: &dyn ModSource,
    budget: &mut RequestBudget,
) -> Result<(), CalcError> {
    budget.charge_iter(Counter::Iterations, saved.len())?;
    let mut parsed: BTreeMap<NodeId, Arc<[Modifier]>> = BTreeMap::new();
    for allocated in saved.iter_mut().filter(|allocated| relists(allocated)) {
        let node = allocated.node;
        let mods = match parsed.get(&node.id) {
            Some(mods) => Arc::clone(mods),
            None => {
                let mods = listing_mods(node, source, budget)?;
                parsed.insert(node.id, Arc::clone(&mods));
                mods
            }
        };
        allocated.stats = &node.variant_listing;
        allocated.mods = NodeMods::Listing(mods);
    }
    Ok(())
}

/// The mods parsed from `node`'s variant listing, sourced `Tree:<id>`; none when `source` has
/// no answer for a line.
fn listing_mods(
    node: &Node,
    source: &dyn ModSource,
    budget: &mut RequestBudget,
) -> Result<Arc<[Modifier]>, CalcError> {
    let stage = StageId::new("setup.tree");
    let mut mods = match walk(budget, source, &node.variant_listing, stage)? {
        Walk::Mods(mods) => mods,
        Walk::NotInSource(_) => Vec::new(),
    };
    let entry = size_of::<(NodeId, Arc<[Modifier]>)>();
    budget.reserve_bytes(
        mods.len()
            .saturating_mul(size_of::<Modifier>())
            .saturating_add(entry),
    )?;
    let tree_source = format!("Tree:{}", node.id.get());
    for modifier in &mut mods {
        modifier.set_source(&tree_source);
    }
    Ok(mods.into())
}

/// Whether the load parses `allocated` again from its variant listing: an ascendancy variant
/// node that keeps its own stats.
fn relists(allocated: &AllocatedNode<'_>) -> bool {
    let node = allocated.node;
    node.ascendancy.is_some() && !node.variant_listing.is_empty() && allocated.keeps_own_stats()
}

/// The mods the load's root rules see on `allocated`: its own, and every variant's for a node
/// the load parses again from its variant listing.
fn root_mods<'a>(allocated: &'a AllocatedNode<'_>) -> impl Iterator<Item = &'a Modifier> {
    let variants = relists(allocated).then(|| allocated.node.options.iter());
    (allocated.mods().iter()).chain(
        variants
            .into_iter()
            .flatten()
            .flat_map(|option| option.mods.iter()),
    )
}
