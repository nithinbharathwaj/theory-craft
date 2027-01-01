//! Build operations: the edits of an L6 variant (docs/design/crosscheck.md §12.1), applied to a
//! [`Build`] as PoB2 applies them to its open build.
//!
//! An op that PoB2 would carry out in more than one step, or with side effects on other parts of
//! the build, is refused with [`OpFault`], never approximated: `alloc` takes only a node next to
//! the allocation, so no path is chosen, `dealloc` only a node no other allocated node
//! depends on, and `set_variant` only a choice that deallocates nothing. [`crate::pathing`]
//! turns PoB2's multi-step edits into lists of these ops.
//!
//! `alloc` and `dealloc` accept normal, notable, keystone and jewel socket nodes, in the main tree
//! or an ascendancy, except multiple-choice options; all others are
//! [`OpFault::NotAllocatable`] (design note 0019 §3).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use tc_core::RequestBudget;
use tc_core::budget::{Counter, reserve_btree_entry};
use tc_core::model::{ModName, ModValue, Modifier};
use tc_data::{GameData, NodeKind, NodeOptions, VariantRequirement};

use crate::model::{is_lua_space, lua_number, owned, reserve_items};
use crate::{
    Attribute, Build, BuildError, ConfigValue, EffectId, Element, Level, Node, NodeId, PassiveSpec,
    VariantOverride, WeaponSet,
};

/// The stage [`Build::apply`] names when an op exhausts the request budget.
const STAGE: &str = "build.ops";

/// One edit of a build.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Op {
    /// Allocates a passive node next to the allocated tree.
    Alloc(NodeId),
    /// Deallocates a passive node that no other allocated node depends on.
    Dealloc(NodeId),
    /// Appends a modifier line to the last custom modifier block.
    AddMod(String),
    /// Sets a config input.
    SetConfig {
        /// The config option.
        key: String,
        /// Its value.
        value: ConfigValue,
    },
    /// Sets the character level.
    SetLevel(Level),
    /// Empties an item slot of the active item set.
    RemoveItem(String),
    /// Picks the variant of a multiple-choice variant node. Refused while an allocated node needs
    /// the old choice; [`crate::pathing::set_variant`] deallocates those first.
    SetVariant {
        /// The variant node.
        node: NodeId,
        /// The variant.
        effect: EffectId,
    },
}

/// Why an op cannot be applied to a build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum OpFault {
    /// The passive tree has no such node.
    #[error("the passive tree has no such node")]
    UnknownNode,
    /// The node is not one ops allocate or deallocate: a start, an image or an option of a
    /// multiple-choice node.
    #[error("the node cannot be allocated or deallocated by an op")]
    NotAllocatable,
    /// The node's unlock constraint or variant requirement is not met, so no path may enter it
    /// until the nodes or the variant it names are allocated or chosen.
    #[error("the node is locked")]
    Locked,
    /// The node is already allocated.
    #[error("the node is already allocated")]
    AlreadyAllocated,
    /// PoB2 would change the allocation when loading the build: infer a variant from the nodes
    /// that require it, or deallocate nodes with no path to a start or whose variant requirement
    /// is not met. [`crate::pathing`] makes those changes first.
    #[error("PoB2 would change the allocation when loading the build")]
    Unsettled,
    /// No allocated node outside weapon sets, or granted class start, is linked to the node.
    #[error("the node is not next to the allocated tree")]
    NotAdjacent,
    /// The node is not allocated.
    #[error("the node is not allocated")]
    NotAllocated,
    /// Deallocating the node would deallocate other nodes too.
    #[error("other allocated nodes depend on the node")]
    HasDependents,
    /// The modifier line is blank or spans more than one line.
    #[error("the modifier line is blank or spans more than one line")]
    InvalidModLine,
    /// The config key is empty or names the custom modifiers.
    #[error("the config key is not a config input")]
    InvalidConfigKey,
    /// The build has no item set.
    #[error("the build has no item set")]
    NoItemSet,
    /// The active item set has no slot of that name.
    #[error("the active item set has no such slot")]
    UnknownSlot,
    /// The slot holds no item.
    #[error("the slot holds no item")]
    EmptySlot,
    /// The effect is not one of the node's variants, or the node has none.
    #[error("the node has no such variant")]
    UnknownVariant,
    /// No path connects the node to the allocated tree under PoB2's step rules (design note 0019
    /// §1).
    #[error("no path connects the node to the allocated tree")]
    NoPath,
    /// The node's path starts in a weapon set, which PoB2 would move out of its set.
    /// Weapon-set allocation is not modelled yet (design note 0019 §5).
    #[error("the node's path starts in a weapon set")]
    WeaponSetBranch,
    /// An allocated `AllocateFromNodeRadius` node, or a chosen variant with
    /// `AlternateClassStart`, changes pathing in a way that is not modelled (design note 0019 §5).
    #[error("an allocated node changes pathing in a way that is not modelled")]
    Unmodelled,
    /// The node can only be allocated to a weapon set, and ops allocate outside weapon sets.
    #[error("the node can only be allocated to a weapon set")]
    OnlyWeaponSet,
}

/// What ops need to know about the passive tree: each node's links and how ops may treat it.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub(crate) nodes: BTreeMap<NodeId, TreeNode>,
}

#[derive(Clone, Debug)]
pub(crate) struct TreeNode {
    pub(crate) role: Role,
    pub(crate) linked: Box<[NodeId]>,
    pub(crate) ascendancy: Option<Box<str>>,
    pub(crate) attribute: bool,
    pub(crate) free: bool,
    pub(crate) only_weapon_set: bool,
    pub(crate) multiple_choice: bool,
    pub(crate) option: bool,
    pub(crate) unlock_constraint: Box<[NodeId]>,
    pub(crate) variants: Box<[EffectId]>,
    pub(crate) requirement: Option<VariantRequirement>,
    pub(crate) radius_leap: bool,
    pub(crate) alternate_start_variants: Box<[EffectId]>,
    pub(crate) alternate_starts: Box<[NodeId]>,
}

/// How ops may treat a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// A class or ascendancy start, where every path to the tree ends.
    Start,
    /// A node ops may allocate and deallocate.
    Allocatable,
    /// Any other node.
    Fixed,
}

impl Tree {
    /// The tree of `data`.
    #[must_use]
    pub fn new(data: &GameData) -> Self {
        let class_starts: BTreeMap<&str, NodeId> = (data.classes().iter())
            .map(|class| (&*class.name, NodeId(class.start_node.get())))
            .collect();
        let nodes = data
            .nodes()
            .iter()
            .map(|node| {
                let role = match node.kind {
                    NodeKind::ClassStart | NodeKind::AscendancyStart => Role::Start,
                    NodeKind::Normal
                    | NodeKind::Notable
                    | NodeKind::Keystone
                    | NodeKind::JewelSocket
                        if !node.multiple_choice_option =>
                    {
                        Role::Allocatable
                    }
                    _ => Role::Fixed,
                };
                let id = |id: &tc_data::NodeId| NodeId(id.get());
                let variants = match &node.options {
                    NodeOptions::Variants(variants) => variants.as_ref(),
                    _ => &[],
                };
                let effect = |(effect, _): &(tc_data::EffectId, _)| EffectId(effect.get());
                let tree_node = TreeNode {
                    role,
                    linked: node.linked.iter().map(id).collect(),
                    ascendancy: node.ascendancy.clone(),
                    attribute: node.is_attribute,
                    free: node.free_allocate,
                    only_weapon_set: node.only_weapon_set,
                    multiple_choice: node.multiple_choice,
                    option: node.multiple_choice_option,
                    unlock_constraint: node.unlock_constraint.iter().map(id).collect(),
                    variants: variants.iter().map(effect).collect(),
                    requirement: node.variant_requirement,
                    radius_leap: node
                        .mods
                        .iter()
                        .any(|m| is_stat(m, "AllocateFromNodeRadius")),
                    alternate_start_variants: variants
                        .iter()
                        .filter(|(_, option)| {
                            option
                                .mods
                                .iter()
                                .any(|m| is_stat(m, "AlternateClassStart"))
                        })
                        .map(effect)
                        .collect(),
                    alternate_starts: (node.mods.iter())
                        .filter(|m| is_stat(m, "AlternateClassStart"))
                        .filter_map(|m| match &m.value {
                            ModValue::Str(class) => class_starts.get(&**class).copied(),
                            _ => None,
                        })
                        .collect(),
                };
                (NodeId(node.id.get()), tree_node)
            })
            .collect();
        Self { nodes }
    }

    pub(crate) fn node(&self, id: NodeId) -> Result<&TreeNode, OpFault> {
        self.nodes.get(&id).ok_or(OpFault::UnknownNode)
    }

    /// The variant `overrides` choose, by node: the last that names a variant of its node.
    pub(crate) fn choices(&self, overrides: &[VariantOverride]) -> BTreeMap<NodeId, EffectId> {
        overrides
            .iter()
            .filter(|o| {
                self.node(o.node)
                    .is_ok_and(|n| n.variants.contains(&o.effect))
            })
            .map(|o| (o.node, o.effect))
            .collect()
    }

    /// The class starts in the tree that the allocated nodes of `modes` grant with their own
    /// `AlternateClassStart`: extra roots for paths and connectivity.
    // Behaviour reference: src/Classes/PassiveSpec.lua BuildAllDependsAndPaths
    // § alternateClassStartNodes (lines 1664-1684) @ 60e8e7c4
    pub(crate) fn alternate_starts(
        &self,
        modes: &BTreeMap<NodeId, u8>,
        budget: &mut RequestBudget,
    ) -> Result<BTreeSet<NodeId>, BuildError> {
        budget.charge_iter(Counter::Iterations, modes.len())?;
        let mut starts = BTreeSet::new();
        for node in modes.keys().filter_map(|&id| self.node(id).ok()) {
            for &start in &node.alternate_starts {
                if self.node(start).is_ok() && !starts.contains(&start) {
                    reserve_btree_entry::<NodeId, ()>(budget)?;
                    starts.insert(start);
                }
            }
        }
        Ok(starts)
    }

    pub(crate) fn allocatable(&self, id: NodeId) -> Result<&TreeNode, OpFault> {
        let node = self.node(id)?;
        if node.role == Role::Allocatable {
            Ok(node)
        } else {
            Err(OpFault::NotAllocatable)
        }
    }
}

impl TreeNode {
    pub(crate) fn detached(&self) -> bool {
        self.free && self.linked.is_empty()
    }

    /// Whether every node of the unlock constraint is allocated.
    pub(crate) fn unlocked(&self, allocated: &impl Fn(NodeId) -> bool) -> bool {
        self.unlock_constraint.iter().all(|&id| allocated(id))
    }

    /// Whether the node may be a path's target or step: unlocked, and its variant requirement, if
    /// any, met.
    pub(crate) fn pathable(
        &self,
        allocated: &impl Fn(NodeId) -> bool,
        choices: &BTreeMap<NodeId, EffectId>,
    ) -> bool {
        self.unlocked(allocated) && self.requirement.is_none_or(|r| met(r, allocated, choices))
    }

    /// The parent named by the node's variant requirement, if it has one.
    pub(crate) fn requirement_parent(&self) -> Option<NodeId> {
        self.requirement.map(|r| NodeId(r.node.get()))
    }

    /// Whether the node has a variant requirement that is not met.
    pub(crate) fn requirement_unmet(
        &self,
        allocated: &impl Fn(NodeId) -> bool,
        choices: &BTreeMap<NodeId, EffectId>,
    ) -> bool {
        self.requirement
            .is_some_and(|r| !met(r, allocated, choices))
    }

    /// Whether a path may step from the allocated node `from` to this node: from a node in the
    /// same ascendancy, or from the main tree.
    pub(crate) fn steps_from(&self, from: &Self, from_allocated: bool) -> bool {
        self.ascendancy == from.ascendancy || (from_allocated && self.ascendancy.is_none())
    }
}

fn met(
    requirement: VariantRequirement,
    allocated: &impl Fn(NodeId) -> bool,
    choices: &BTreeMap<NodeId, EffectId>,
) -> bool {
    let parent = NodeId(requirement.node.get());
    let choice = choices.get(&parent).map(|e| tc_data::EffectId::new(e.0));
    requirement.is_met(allocated(parent), choice)
}

fn is_stat(modifier: &Modifier, name: &str) -> bool {
    matches!(&modifier.name, ModName::Stat(stat) if stat.pob_name() == name)
}

impl Build {
    /// Applies `op` as PoB2 applies it to its open build, charging `budget` as stage
    /// `build.ops`. A refused op leaves the build unchanged.
    ///
    /// # Errors
    ///
    /// [`BuildError::InvalidOp`] when the op cannot be applied to this build, or
    /// [`BuildError::BudgetExceeded`].
    pub fn apply(
        &mut self,
        op: &Op,
        tree: &Tree,
        budget: &mut RequestBudget,
    ) -> Result<(), BuildError> {
        let outer = budget.enter_stage(STAGE);
        let applied = self.apply_op(op, tree, budget);
        budget.enter_stage(outer);
        applied
    }

    fn apply_op(
        &mut self,
        op: &Op,
        tree: &Tree,
        budget: &mut RequestBudget,
    ) -> Result<(), BuildError> {
        match op {
            Op::Alloc(node) => self.edit_tree(tree, budget, |build, budget| {
                build.alloc(*node, tree, budget)
            }),
            Op::Dealloc(node) => self.edit_tree(tree, budget, |build, budget| {
                build.passive_spec.dealloc(*node, tree, budget)
            }),
            Op::AddMod(line) => self.add_mod(line, budget),
            Op::SetConfig { key, value } => self.set_config(key, value, budget),
            Op::SetLevel(level) => {
                self.level = *level;
                Ok(())
            }
            Op::RemoveItem(slot) => remove_item(self.items.as_mut(), slot),
            Op::SetVariant { node, effect } => self.edit_tree(tree, budget, |build, budget| {
                build.passive_spec.set_variant(*node, *effect, tree, budget)
            }),
        }
    }

    fn edit_tree(
        &mut self,
        tree: &Tree,
        budget: &mut RequestBudget,
        edit: impl FnOnce(&mut Self, &mut RequestBudget) -> Result<(), BuildError>,
    ) -> Result<(), BuildError> {
        let Cow::Owned(loaded) = self.passive_spec.as_loaded(tree, budget)? else {
            return edit(self, budget);
        };
        let saved = std::mem::replace(&mut self.passive_spec, loaded);
        let edited = edit(self, budget);
        if edited.is_err() {
            self.passive_spec = saved;
        }
        edited
    }

    // Behaviour reference: src/Classes/PassiveSpec.lua AllocNode, BuildNodePathsToRootNodes
    // (lines 1096-1148, 1526-1598) @ 868135ae; AllocNode § isOnlyWeaponSet,
    // BuildAllDependsAndPaths § detached quest reward nodes (lines 1123-1126, 2258-2263)
    // @ 60e8e7c4
    fn alloc(
        &mut self,
        id: NodeId,
        tree: &Tree,
        budget: &mut RequestBudget,
    ) -> Result<(), BuildError> {
        let node = tree.allocatable(id)?;
        let spec = &self.passive_spec;
        if spec.nodes.contains(&id) {
            return Err(OpFault::AlreadyAllocated.into());
        }
        budget.charge_iter(Counter::Iterations, spec.nodes.len())?;
        for _ in 0..spec.nodes.len().saturating_mul(3) {
            reserve_btree_entry::<NodeId, u8>(budget)?;
        }
        let allocated: BTreeSet<NodeId> = spec.nodes.iter().copied().collect();
        let is_allocated = |id: NodeId| allocated.contains(&id);
        let choices = tree.choices(&spec.variant_overrides);
        let modes = modes(spec);
        if !inferred(tree, &modes, &choices, budget)?.is_empty()
            || settle(tree, &modes, &choices, budget)?.len() != modes.len()
        {
            return Err(OpFault::Unsettled.into());
        }
        if !node.pathable(&is_allocated, &choices) {
            return Err(OpFault::Locked.into());
        }
        let starts = tree.alternate_starts(&modes, budget)?;
        // A path from a weapon-set node would move that branch out of its set.
        let adjacent = node.detached()
            || node.linked.iter().any(|link| {
                ((allocated.contains(link) && !spec.weapon_sets.contains_key(link))
                    || starts.contains(link))
                    && tree.node(*link).is_ok_and(|root| {
                        root.unlocked(&is_allocated) && node.steps_from(root, true)
                    })
            });
        if !adjacent {
            return Err(OpFault::NotAdjacent.into());
        }
        if node.only_weapon_set {
            return Err(OpFault::OnlyWeaponSet.into());
        }
        let first_variant = node
            .variants
            .first()
            .filter(|_| !choices.contains_key(&id))
            .map(|&effect| VariantOverride { node: id, effect });
        if node.attribute {
            reserve_btree_entry::<NodeId, Attribute>(budget)?;
        }
        reserve_items(&mut self.passive_spec.nodes, 1, budget)?;
        if first_variant.is_some() {
            reserve_items(&mut self.passive_spec.variant_overrides, 1, budget)?;
        }
        let spec = &mut self.passive_spec;
        spec.nodes.push(id);
        spec.weapon_sets.remove(&id);
        if node.attribute {
            spec.attribute_overrides.insert(id, Attribute::Strength);
        }
        spec.variant_overrides.extend(first_variant);
        Ok(())
    }

    // Behaviour reference: src/Classes/ConfigTab.lua BuildModList § custom modifier groups
    // @ 868135ae
    fn add_mod(&mut self, line: &str, budget: &mut RequestBudget) -> Result<(), BuildError> {
        if line.contains(['\n', '\r']) || line.trim_matches(is_lua_space).is_empty() {
            return Err(OpFault::InvalidModLine.into());
        }
        if self.config.custom_mods.is_empty() {
            self.config
                .custom_mods
                .push(crate::CustomModBlock::default());
        }
        let Some(block) = self.config.custom_mods.last_mut() else {
            return Err(OpFault::InvalidModLine.into());
        };
        budget.reserve_bytes(
            block
                .text
                .len()
                .saturating_add(line.len())
                .saturating_add(1),
        )?;
        if !block.text.is_empty() && !block.text.ends_with('\n') {
            block.text.push('\n');
        }
        block.text.push_str(line);
        Ok(())
    }

    // Behaviour reference: src/Classes/ConfigTab.lua ConfigTab (input controls) @ 868135ae
    fn set_config(
        &mut self,
        key: &str,
        value: &ConfigValue,
        budget: &mut RequestBudget,
    ) -> Result<(), BuildError> {
        if key.is_empty() || key == "customMods" {
            return Err(OpFault::InvalidConfigKey.into());
        }
        let value = match value {
            ConfigValue::Text(text) => ConfigValue::Text(owned(text, budget)?),
            ConfigValue::Number(n) => ConfigValue::Number(*n),
            ConfigValue::Boolean(b) => ConfigValue::Boolean(*b),
        };
        reserve_btree_entry::<String, ConfigValue>(budget)?;
        self.config.inputs.insert(owned(key, budget)?, value);
        Ok(())
    }
}

impl PassiveSpec {
    // Behaviour reference: src/Classes/PassiveSpec.lua SwitchVariantNode, BuildAllDependsAndPaths
    // (lines 3038-3057, 1610-1615) and src/Classes/TreeTab.lua ModifyVariantPopup @ 868135ae
    pub(crate) fn set_variant(
        &mut self,
        id: NodeId,
        effect: EffectId,
        tree: &Tree,
        budget: &mut RequestBudget,
    ) -> Result<(), BuildError> {
        let node = tree.node(id)?;
        if !node.variants.contains(&effect) {
            return Err(OpFault::UnknownVariant.into());
        }
        let spec = &*self;
        budget.charge_iter(Counter::Iterations, spec.nodes.len())?;
        let allocated: BTreeSet<NodeId> = spec.nodes.iter().copied().collect();
        let is_allocated = |id: NodeId| allocated.contains(&id);
        let mut choices = tree.choices(&spec.variant_overrides);
        choices.insert(id, effect);
        let unmet = allocated.iter().any(|&other| {
            tree.node(other).is_ok_and(|other| {
                other.requirement_parent() == Some(id)
                    && other.requirement_unmet(&is_allocated, &choices)
            })
        });
        if unmet {
            return Err(OpFault::HasDependents.into());
        }
        let overrides = &mut self.variant_overrides;
        reserve_items(overrides, 1, budget)?;
        overrides.retain(|o| o.node != id);
        overrides.push(VariantOverride { node: id, effect });
        Ok(())
    }

    // Behaviour reference: src/Classes/PassiveSpec.lua DeallocNode, BuildAllDependsAndPaths,
    // FindStartFromNode (lines 1165-1178, 1213-1244, 1610-1615, 1957-2055) @ 868135ae
    pub(crate) fn dealloc(
        &mut self,
        id: NodeId,
        tree: &Tree,
        budget: &mut RequestBudget,
    ) -> Result<(), BuildError> {
        let node = tree.allocatable(id)?;
        if !self.nodes.contains(&id) {
            return Err(OpFault::NotAllocated.into());
        }
        budget.charge_iter(Counter::Iterations, self.nodes.len())?;
        // The modes, the remaining modes and the two connected sets.
        for _ in 0..self.nodes.len().saturating_mul(4) {
            reserve_btree_entry::<NodeId, u8>(budget)?;
        }
        let modes = modes(self);
        let unlocks_another = modes.keys().any(|&other| {
            tree.node(other).is_ok_and(|other| {
                other.unlock_constraint.contains(&id) || other.requirement_parent() == Some(id)
            })
        });
        let mut remaining = modes.clone();
        remaining.remove(&id);
        let before = connected(tree, &modes, budget)?;
        let after = connected(tree, &remaining, budget)?;
        if unlocks_another || before.iter().any(|n| *n != id && !after.contains(n)) {
            return Err(OpFault::HasDependents.into());
        }
        self.nodes.retain(|&node| node != id);
        self.weapon_sets.remove(&id);
        self.variant_overrides.retain(|o| o.node != id);
        if node.attribute {
            self.attribute_overrides.remove(&id);
        }
        Ok(())
    }
}

impl From<OpFault> for BuildError {
    fn from(fault: OpFault) -> Self {
        Self::InvalidOp(fault)
    }
}

/// The alloc mode of each allocated node.
pub(crate) fn modes(spec: &PassiveSpec) -> BTreeMap<NodeId, u8> {
    spec.nodes
        .iter()
        .map(|&node| (node, mode(spec.weapon_sets.get(&node))))
        .collect()
}

/// PoB2's alloc mode of a node: 0 outside weapon sets, else the set's number.
fn mode(set: Option<&WeaponSet>) -> u8 {
    match set {
        None => 0,
        Some(WeaponSet::First) => 1,
        Some(WeaponSet::Second) => 2,
        Some(WeaponSet::Third) => 3,
    }
}

/// The nodes of `modes` PoB2 finds connected: free ones, and those reaching an allocated or
/// granted class start through nodes outside weapon sets or in their own set, never leaving an
/// ascendancy for the main tree. Nodes the tree does not have are left out.
pub(crate) fn connected(
    tree: &Tree,
    modes: &BTreeMap<NodeId, u8>,
    budget: &mut RequestBudget,
) -> Result<BTreeSet<NodeId>, BuildError> {
    let mut out: BTreeSet<NodeId> = modes
        .keys()
        .filter(|id| tree.node(**id).is_ok_and(|node| node.free))
        .copied()
        .collect();
    let starts = tree.alternate_starts(modes, budget)?;
    for set in 0..=3 {
        let passable = |id: &NodeId| modes.get(id).is_some_and(|&m| m == 0 || m == set);
        let mut reached: BTreeSet<NodeId> = modes
            .keys()
            .filter(|id| passable(id) && tree.node(**id).is_ok_and(|n| n.role == Role::Start))
            .chain(&starts)
            .copied()
            .collect();
        let mut queue: Vec<NodeId> = reached.iter().copied().collect();
        while let Some(from) = queue.pop() {
            let Ok(from_node) = tree.node(from) else {
                continue;
            };
            budget.charge_iter(Counter::Iterations, from_node.linked.len())?;
            for &to in &from_node.linked {
                // A path never leaves an ascendancy for the main tree.
                let allowed = tree
                    .node(to)
                    .is_ok_and(|to| from_node.ascendancy.is_some() || to.ascendancy.is_none());
                if passable(&to) && allowed && reached.insert(to) {
                    queue.push(to);
                }
            }
        }
        out.extend(reached.into_iter().filter(|id| modes.get(id) == Some(&set)));
    }
    Ok(out)
}

// Behaviour reference: src/Classes/PassiveSpec.lua RestoreVariantsFromAllocations
// (lines 495-515) @ 868135ae
pub(crate) fn inferred(
    tree: &Tree,
    modes: &BTreeMap<NodeId, u8>,
    choices: &BTreeMap<NodeId, EffectId>,
    budget: &mut RequestBudget,
) -> Result<BTreeMap<NodeId, EffectId>, BuildError> {
    budget.charge_iter(Counter::Iterations, modes.len())?;
    let mut named: BTreeMap<NodeId, Option<EffectId>> = BTreeMap::new();
    for node in modes.keys().filter_map(|id| tree.node(*id).ok()) {
        let Some(VariantRequirement {
            node: parent,
            effect: Some(effect),
        }) = node.requirement
        else {
            continue;
        };
        let (parent, effect) = (NodeId(parent.get()), EffectId(effect.get()));
        if modes.contains_key(&parent) && !choices.contains_key(&parent) {
            if !named.contains_key(&parent) {
                reserve_btree_entry::<NodeId, Option<EffectId>>(budget)?;
            }
            named
                .entry(parent)
                .and_modify(|seen| {
                    if *seen != Some(effect) {
                        *seen = None;
                    }
                })
                .or_insert(Some(effect));
        }
    }
    Ok(named
        .into_iter()
        .filter_map(|(parent, effect)| Some((parent, effect?)))
        .filter(|(parent, effect)| {
            tree.node(*parent)
                .is_ok_and(|node| node.variants.contains(effect))
        })
        .collect())
}

/// The nodes of `modes` a rebuild keeps: it deallocates the nodes whose variant requirement is
/// not met, then those with no path to a start. Nodes the tree does not have are kept.
// Behaviour reference: src/Classes/PassiveSpec.lua BuildAllDependsAndPaths (lines 1610-1615,
// 2000-2170) @ 868135ae
pub(crate) fn settle(
    tree: &Tree,
    modes: &BTreeMap<NodeId, u8>,
    choices: &BTreeMap<NodeId, EffectId>,
    budget: &mut RequestBudget,
) -> Result<BTreeSet<NodeId>, BuildError> {
    budget.charge_iter(Counter::Iterations, modes.len())?;
    let met: BTreeMap<NodeId, u8> = modes
        .iter()
        .filter(|(id, _)| {
            !tree.node(**id).is_ok_and(|node| {
                node.requirement_unmet(&|parent| modes.contains_key(&parent), choices)
            })
        })
        .map(|(&id, &mode)| (id, mode))
        .collect();
    let mut kept = connected(tree, &met, budget)?;
    kept.extend(met.keys().filter(|id| tree.node(**id).is_err()));
    Ok(kept)
}

/// Empties `slot` in the active item set: the `ItemSet` whose id is the `activeItemSet`, else the
/// first.
// Behaviour reference: src/Classes/ItemsTab.lua SetActiveItemSet, Save and
// src/Classes/ItemSlotControl.lua SetSelItemId @ 868135ae
fn remove_item(items: Option<&mut Element>, slot: &str) -> Result<(), BuildError> {
    let items = items.ok_or(OpFault::NoItemSet)?;
    let active = attr(items, "activeItemSet").unwrap_or("1").to_owned();
    let sets = || {
        items.children.iter().filter_map(|child| match child {
            Node::Element(set) if set.name == "ItemSet" => Some(set),
            _ => None,
        })
    };
    let index = sets()
        .position(|set| attr(set, "id") == Some(active.as_str()))
        .or_else(|| sets().next().map(|_| 0))
        .ok_or(OpFault::NoItemSet)?;
    let set = items
        .children
        .iter_mut()
        .filter_map(|child| match child {
            Node::Element(set) if set.name == "ItemSet" => Some(set),
            _ => None,
        })
        .nth(index)
        .ok_or(OpFault::NoItemSet)?;
    let slot = set
        .children
        .iter_mut()
        .find_map(|child| match child {
            Node::Element(e) if e.name == "Slot" && attr(e, "name") == Some(slot) => Some(e),
            _ => None,
        })
        .ok_or(OpFault::UnknownSlot)?;
    // PoB2 reads the id with `tonumber`; an id it reads as nil or 0 is no item.
    let item_id = slot
        .attributes
        .iter_mut()
        .find(|(key, value)| {
            key == "itemId" && lua_number(Some(value.as_str())).is_some_and(|id| id != 0.0)
        })
        .ok_or(OpFault::EmptySlot)?;
    "0".clone_into(&mut item_id.1);
    Ok(())
}

fn attr<'a>(element: &'a Element, name: &str) -> Option<&'a str> {
    element
        .attributes
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use tc_core::budget::{BudgetExceeded, BudgetLimits};

    use super::*;
    use crate::Limits;

    /// A node of `role` linked to `linked`, with nothing else.
    pub(crate) fn node(role: Role, linked: &[u32]) -> TreeNode {
        TreeNode {
            role,
            linked: linked.iter().copied().map(NodeId).collect(),
            ascendancy: None,
            attribute: false,
            free: false,
            only_weapon_set: false,
            multiple_choice: false,
            option: false,
            unlock_constraint: Box::default(),
            variants: Box::default(),
            requirement: None,
            radius_leap: false,
            alternate_start_variants: Box::default(),
            alternate_starts: Box::default(),
        }
    }

    pub(crate) fn requirement(parent: u32, effect: Option<u32>) -> Option<VariantRequirement> {
        Some(VariantRequirement {
            node: tc_data::NodeId::new(parent),
            effect: effect.map(tc_data::EffectId::new),
        })
    }

    /// The tree of the tests: start 1; 2 and 3 linked to it, 3 an attribute node; 4 past 2; 5 a
    /// fixed node by 1; 6 past 4 and 7, unlocked by 4; 7 linked to 2, 3, 4 and 6, closing loops.
    /// Ascendancy `A`: start 10, 11 past it and linked to 2. Variant node 12 by 1, with variants
    /// 100 and 200; 13 past it needs 200, 14 past it needs no variant. 15 past 2 is free to
    /// allocate.
    fn tree() -> Tree {
        let mut tree = Tree::default();
        for (id, role, linked) in [
            (1, Role::Start, &[2, 3, 5, 12, 20][..]),
            (2, Role::Allocatable, &[1, 4, 7, 11, 15]),
            (3, Role::Allocatable, &[1, 7]),
            (4, Role::Allocatable, &[2, 6, 7]),
            (5, Role::Fixed, &[1]),
            (6, Role::Allocatable, &[4, 7]),
            (7, Role::Allocatable, &[2, 3, 4, 6]),
            (10, Role::Start, &[11]),
            (11, Role::Allocatable, &[2, 10]),
            (12, Role::Allocatable, &[1, 13, 14]),
            (13, Role::Allocatable, &[12]),
            (14, Role::Allocatable, &[12]),
            (15, Role::Allocatable, &[2]),
            (16, Role::Allocatable, &[2]),
            (17, Role::Allocatable, &[]),
            (18, Role::Allocatable, &[]),
            (20, Role::Allocatable, &[1, 21, 23]),
            (21, Role::Fixed, &[20, 22]),
            (22, Role::Allocatable, &[21]),
            (23, Role::Fixed, &[20]),
        ] {
            tree.nodes.insert(NodeId(id), node(role, linked));
        }
        let nodes = &mut tree.nodes;
        nodes.get_mut(&NodeId(18)).unwrap().free = true;
        nodes.get_mut(&NodeId(16)).unwrap().only_weapon_set = true;
        nodes.get_mut(&NodeId(20)).unwrap().multiple_choice = true;
        for id in [21, 23] {
            nodes.get_mut(&NodeId(id)).unwrap().option = true;
        }
        nodes.get_mut(&NodeId(3)).unwrap().attribute = true;
        nodes.get_mut(&NodeId(15)).unwrap().free = true;
        nodes.get_mut(&NodeId(6)).unwrap().unlock_constraint = Box::new([NodeId(4)]);
        for id in [10, 11] {
            nodes.get_mut(&NodeId(id)).unwrap().ascendancy = Some("A".into());
        }
        nodes.get_mut(&NodeId(12)).unwrap().variants = Box::new([EffectId(100), EffectId(200)]);
        nodes.get_mut(&NodeId(13)).unwrap().requirement = requirement(12, Some(200));
        nodes.get_mut(&NodeId(14)).unwrap().requirement = requirement(12, None);
        tree
    }

    fn build(nodes: &str, extra: &str, sections: &str) -> Build {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="50"/><Tree><Spec treeVersion="0_5" classInternalId="1"
            ascendancyInternalId="" nodes="{nodes}">{extra}</Spec></Tree>{sections}</PathOfBuilding2>"#
        );
        Build::from_xml(
            xml.as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default(),
        )
        .unwrap()
    }

    fn apply(build: &mut Build, op: &Op) -> Result<(), BuildError> {
        build.apply(op, &tree(), &mut RequestBudget::default())
    }

    /// Applies `op`, which must be refused with `fault`, and checks the build is unchanged.
    fn refused(mut build: Build, op: &Op, fault: OpFault) {
        let before = build.clone();
        let err = apply(&mut build, op).unwrap_err();
        assert!(
            matches!(err, BuildError::InvalidOp(f) if f == fault),
            "{op:?}: {err:?}"
        );
        assert_eq!(build, before, "{op:?}");
    }

    fn nodes(build: &Build) -> Vec<u32> {
        build.passive_spec.nodes.iter().map(|node| node.0).collect()
    }

    #[test]
    fn alloc_appends_a_node_next_to_the_tree_and_gives_an_attribute_node_strength() {
        let mut b = build("1,2", "", "");
        apply(&mut b, &Op::Alloc(NodeId(4))).unwrap();
        apply(&mut b, &Op::Alloc(NodeId(3))).unwrap();
        assert_eq!(nodes(&b), [1, 2, 4, 3]);
        let overrides = &b.passive_spec.attribute_overrides;
        assert_eq!(
            overrides.iter().collect::<Vec<_>>(),
            [(&NodeId(3), &Attribute::Strength)]
        );
    }

    #[test]
    fn alloc_refuses_a_node_it_cannot_allocate_without_a_path_or_side_effects() {
        let cases = [
            (99, OpFault::UnknownNode),
            (5, OpFault::NotAllocatable),
            (1, OpFault::NotAllocatable),
            (3, OpFault::AlreadyAllocated),
            (4, OpFault::NotAdjacent),
        ];
        for (id, fault) in cases {
            refused(build("1,3", "", ""), &Op::Alloc(NodeId(id)), fault);
        }
    }

    #[test]
    fn alloc_next_only_to_a_weapon_set_node_is_refused() {
        let b = build("1,2", r#"<WeaponSet1 nodes="2"/>"#, "");
        refused(b, &Op::Alloc(NodeId(4)), OpFault::NotAdjacent);
    }

    #[test]
    fn alloc_next_only_to_a_node_whose_unlock_constraint_is_unmet_is_refused() {
        let mut locked = tree();
        locked.nodes.get_mut(&NodeId(7)).unwrap().unlock_constraint = Box::new([NodeId(4)]);
        let mut b = build("1,3,7", "", "");
        let err = b.apply(
            &Op::Alloc(NodeId(4)),
            &locked,
            &mut RequestBudget::default(),
        );
        assert!(
            matches!(err, Err(BuildError::InvalidOp(OpFault::NotAdjacent))),
            "{err:?}"
        );
    }

    #[test]
    fn alloc_refuses_a_build_holding_nodes_pob_prunes_on_load() {
        for list in ["1,6", "1,12,13"] {
            refused(
                build(list, "", ""),
                &Op::Alloc(NodeId(2)),
                OpFault::Unsettled,
            );
        }
    }

    #[test]
    fn a_free_node_allocates_next_to_the_tree_and_keeps_itself_connected() {
        let mut b = build("1,2", "", "");
        apply(&mut b, &Op::Alloc(NodeId(15))).unwrap();
        assert_eq!(nodes(&b), [1, 2, 15]);
        apply(&mut b, &Op::Dealloc(NodeId(2))).unwrap();
        assert_eq!(nodes(&b), [1, 15]);
        apply(&mut b, &Op::Dealloc(NodeId(15))).unwrap();
        assert_eq!(nodes(&b), [1]);
    }

    #[test]
    fn alloc_drops_a_stale_weapon_set_of_the_node() {
        let mut b = build("1,2", r#"<WeaponSet2 nodes="4"/>"#, "");
        apply(&mut b, &Op::Alloc(NodeId(4))).unwrap();
        assert!(b.passive_spec.weapon_sets.is_empty());
    }

    #[test]
    fn dealloc_removes_a_node_nothing_else_needs_and_its_overrides() {
        let mut b = build(
            "1,2,3,4,7",
            r#"<Overrides><AttributeOverride strNodes="" dexNodes="3" intNodes=""/></Overrides>
            <WeaponSet1 nodes="7"/>"#,
            "",
        );
        apply(&mut b, &Op::Dealloc(NodeId(3))).unwrap();
        // 7 stays connected through 2 without 4, and 4 through 2 without 7.
        apply(&mut b, &Op::Dealloc(NodeId(4))).unwrap();
        assert_eq!(nodes(&b), [1, 2, 7]);
        apply(&mut b, &Op::Dealloc(NodeId(7))).unwrap();
        assert_eq!(nodes(&b), [1, 2]);
        assert!(b.passive_spec.attribute_overrides.is_empty());
        assert!(b.passive_spec.weapon_sets.is_empty());
    }

    #[test]
    fn dealloc_refuses_a_node_others_depend_on() {
        let cases = [
            ("1,2,4", "", 2, OpFault::HasDependents),
            // 6 stays connected through 7, but 4 unlocks it.
            ("1,2,4,6,7", "", 4, OpFault::HasDependents),
            // Without 2, 4 could reach the start only through 7, which is in a weapon set.
            (
                "1,2,3,4,7",
                r#"<WeaponSet1 nodes="7"/>"#,
                2,
                OpFault::HasDependents,
            ),
            ("1,2", "", 4, OpFault::NotAllocated),
            ("1,2", "", 1, OpFault::NotAllocatable),
            ("1,2", "", 99, OpFault::UnknownNode),
        ];
        for (list, extra, id, fault) in cases {
            refused(build(list, extra, ""), &Op::Dealloc(NodeId(id)), fault);
        }
    }

    #[test]
    fn dealloc_refuses_a_node_a_third_weapon_set_node_depends_on() {
        let b = build("1,2,4", r#"<WeaponSet3 nodes="2,4"/>"#, "");
        refused(b, &Op::Dealloc(NodeId(2)), OpFault::HasDependents);
    }

    #[test]
    fn dealloc_ignores_a_node_reached_only_through_a_third_weapon_set_node() {
        let mut b = build("1,2,4", r#"<WeaponSet3 nodes="2"/>"#, "");
        apply(&mut b, &Op::Dealloc(NodeId(2))).unwrap();
        assert_eq!(nodes(&b), [1, 4]);
    }

    #[test]
    fn dealloc_keeps_nodes_with_another_path() {
        let mut b = build("1,2,3,4,7", "", "");
        apply(&mut b, &Op::Dealloc(NodeId(2))).unwrap();
        assert_eq!(nodes(&b), [1, 3, 4, 7]);
    }

    #[test]
    fn dealloc_ignores_nodes_that_were_not_connected_before() {
        // 4 is in weapon set 2 and 2 in set 1, so 4 never had a path; removing 7 cuts nothing.
        let mut b = build(
            "1,2,4,7",
            r#"<WeaponSet2 nodes="4"/><WeaponSet1 nodes="2,7"/>"#,
            "",
        );
        apply(&mut b, &Op::Dealloc(NodeId(7))).unwrap();
        assert_eq!(nodes(&b), [1, 2, 4]);
    }

    fn variants(build: &Build) -> Vec<(u32, u32)> {
        let overrides = &build.passive_spec.variant_overrides;
        overrides.iter().map(|o| (o.node.0, o.effect.0)).collect()
    }

    const CHOICE_200: &str =
        r#"<Overrides><VariantOverride nodeId="12" effectId="200"/></Overrides>"#;

    #[test]
    fn alloc_refuses_a_locked_node_or_a_step_into_an_ascendancy() {
        let cases = [
            ("1,2", "", 6, OpFault::Locked),
            ("1,12", "", 13, OpFault::Locked),
            ("1,12", CHOICE_200, 14, OpFault::Locked),
            ("1,2", "", 11, OpFault::NotAdjacent),
        ];
        for (list, extra, id, fault) in cases {
            refused(build(list, extra, ""), &Op::Alloc(NodeId(id)), fault);
        }
    }

    #[test]
    fn alloc_steps_within_an_ascendancy_and_out_of_it_to_the_main_tree() {
        let mut b = build("10", "", "");
        apply(&mut b, &Op::Alloc(NodeId(11))).unwrap();
        apply(&mut b, &Op::Alloc(NodeId(2))).unwrap();
        assert_eq!(nodes(&b), [10, 11, 2]);
    }

    #[test]
    fn alloc_of_a_variant_node_without_a_choice_gives_it_the_first_variant() {
        let mut b = build("1", "", "");
        apply(&mut b, &Op::Alloc(NodeId(12))).unwrap();
        assert_eq!(variants(&b), [(12, 100)]);
        let mut chosen = build("1", CHOICE_200, "");
        apply(&mut chosen, &Op::Alloc(NodeId(12))).unwrap();
        apply(&mut chosen, &Op::Alloc(NodeId(13))).unwrap();
        assert_eq!(variants(&chosen), [(12, 200)]);
        assert_eq!(nodes(&chosen), [1, 12, 13]);
    }

    #[test]
    fn dealloc_of_a_variant_node_clears_its_choice_unless_a_requirement_needs_it() {
        refused(
            build("1,12,13", CHOICE_200, ""),
            &Op::Dealloc(NodeId(12)),
            OpFault::HasDependents,
        );
        let mut b = build("1,12", CHOICE_200, "");
        apply(&mut b, &Op::Dealloc(NodeId(12))).unwrap();
        assert_eq!(nodes(&b), [1]);
        assert!(variants(&b).is_empty());
    }

    #[test]
    fn set_variant_replaces_the_choice_unless_it_unmeets_a_requirement() {
        let set = |node, effect| Op::SetVariant {
            node: NodeId(node),
            effect: EffectId(effect),
        };
        refused(build("1,12", "", ""), &set(99, 100), OpFault::UnknownNode);
        refused(
            build("1,12", "", ""),
            &set(12, 300),
            OpFault::UnknownVariant,
        );
        refused(build("1,2", "", ""), &set(2, 100), OpFault::UnknownVariant);
        refused(
            build("1,12,13", CHOICE_200, ""),
            &set(12, 100),
            OpFault::HasDependents,
        );
        let mut b = build("1,12", CHOICE_200, "");
        apply(&mut b, &set(12, 200)).unwrap();
        apply(&mut b, &set(12, 100)).unwrap();
        assert_eq!(variants(&b), [(12, 100)]);
        let mut unallocated = build("1", "", "");
        apply(&mut unallocated, &set(12, 200)).unwrap();
        assert_eq!(variants(&unallocated), [(12, 200)]);
    }

    #[test]
    fn add_mod_appends_a_line_to_the_last_block() {
        let config = r#"<Config><ConfigSet id="1"><CustomModifierBlock enabled="true" title="A">x</CustomModifierBlock>
            <CustomModifierBlock enabled="false" title="B">+1 to Strength</CustomModifierBlock></ConfigSet></Config>"#;
        let mut b = build("1", "", config);
        apply(&mut b, &Op::AddMod("+20 to Dexterity".into())).unwrap();
        let blocks = &b.config.custom_mods;
        assert_eq!(blocks[0].text, "x");
        assert_eq!(blocks[1].text, "+1 to Strength\n+20 to Dexterity");
        let mut empty = build("1", "", "");
        apply(&mut empty, &Op::AddMod("+20 to Dexterity".into())).unwrap();
        assert_eq!(empty.config.custom_mods[0].text, "+20 to Dexterity");
    }

    #[test]
    fn add_mod_refuses_a_blank_or_multi_line_line() {
        for line in ["", " \t", "a\nb", "a\r"] {
            refused(
                build("1", "", ""),
                &Op::AddMod(line.into()),
                OpFault::InvalidModLine,
            );
        }
    }

    #[test]
    fn set_config_and_set_level_replace_the_value() {
        let mut b = build("1", "", "");
        let value = ConfigValue::Text("Pinnacle".into());
        let op = Op::SetConfig {
            key: "enemyIsBoss".into(),
            value: value.clone(),
        };
        apply(&mut b, &op).unwrap();
        apply(&mut b, &Op::SetLevel(Level::new(72).unwrap())).unwrap();
        assert_eq!(b.config.inputs.get("enemyIsBoss"), Some(&value));
        assert_eq!(b.level.get(), 72);
        for key in ["", "customMods"] {
            let op = Op::SetConfig {
                key: key.into(),
                value: ConfigValue::Boolean(true),
            };
            refused(build("1", "", ""), &op, OpFault::InvalidConfigKey);
        }
    }

    const ITEMS: &str = r#"<Items activeItemSet="2"><Item id="1">x</Item>
        <ItemSet id="1"><Slot name="Helmet" itemId="1"/></ItemSet>
        <ItemSet id="2"><Slot name="Helmet" itemId="1"/><Slot name="Gloves" itemId="0"/>
        <Slot name="Boots"/></ItemSet></Items>"#;

    fn slot_ids(build: &Build) -> Vec<&str> {
        let mut ids = Vec::new();
        for set in &build.items.as_ref().unwrap().children {
            let Node::Element(set) = set else { continue };
            for slot in &set.children {
                if let Node::Element(slot) = slot
                    && let Some(id) = attr(slot, "itemId")
                {
                    ids.push(id);
                }
            }
        }
        ids
    }

    #[test]
    fn remove_item_empties_the_slot_in_the_active_item_set() {
        let mut b = build("1", "", ITEMS);
        apply(&mut b, &Op::RemoveItem("Helmet".into())).unwrap();
        assert_eq!(slot_ids(&b), ["1", "0", "0"]);
    }

    #[test]
    fn remove_item_falls_back_to_the_first_item_set() {
        let mut b = build(
            "1",
            "",
            &ITEMS.replace(r#"activeItemSet="2""#, r#"activeItemSet="9""#),
        );
        apply(&mut b, &Op::RemoveItem("Helmet".into())).unwrap();
        assert_eq!(slot_ids(&b), ["0", "1", "0"]);
    }

    #[test]
    fn remove_item_refuses_a_missing_or_empty_slot() {
        let cases = [
            ("", "Helmet", OpFault::NoItemSet),
            ("<Items/>", "Helmet", OpFault::NoItemSet),
            (ITEMS, "Ring 1", OpFault::UnknownSlot),
            (ITEMS, "Gloves", OpFault::EmptySlot),
            (ITEMS, "Boots", OpFault::EmptySlot),
        ];
        for (items, slot, fault) in cases {
            refused(build("1", "", items), &Op::RemoveItem(slot.into()), fault);
        }
    }

    #[test]
    fn alloc_of_a_free_node_linked_to_none_appends_it_alone() {
        let mut b = build("1", "", "");
        apply(&mut b, &Op::Alloc(NodeId(18))).unwrap();
        assert_eq!(nodes(&b), [1, 18]);
        apply(&mut b, &Op::Dealloc(NodeId(18))).unwrap();
        assert_eq!(nodes(&b), [1]);
        refused(
            build("1", "", ""),
            &Op::Alloc(NodeId(17)),
            OpFault::NotAdjacent,
        );
    }

    #[test]
    fn alloc_of_an_only_weapon_set_node_next_to_the_tree_is_refused() {
        refused(
            build("1,2", "", ""),
            &Op::Alloc(NodeId(16)),
            OpFault::OnlyWeaponSet,
        );
    }

    const IMPORT_21: &str =
        r#"<Overrides><VariantOverride nodeId="20" effectId="21"/></Overrides>"#;

    #[test]
    fn alloc_next_to_an_imported_choice_saves_the_choice_as_allocated() {
        let mut b = build("1,20", IMPORT_21, "");
        apply(&mut b, &Op::Alloc(NodeId(22))).unwrap();
        assert_eq!(nodes(&b), [1, 20, 21, 22]);
        assert!(variants(&b).is_empty());
        refused(
            build("1,20", "", ""),
            &Op::Alloc(NodeId(22)),
            OpFault::NotAdjacent,
        );
        refused(
            build("1,20,23", IMPORT_21, ""),
            &Op::Alloc(NodeId(22)),
            OpFault::NotAdjacent,
        );
    }

    #[test]
    fn dealloc_of_a_parent_with_an_imported_choice_is_refused_and_keeps_the_override() {
        refused(
            build("1,20", IMPORT_21, ""),
            &Op::Dealloc(NodeId(20)),
            OpFault::HasDependents,
        );
    }

    #[test]
    fn alloc_imports_no_option_an_override_names_off_a_multiple_choice_node() {
        let off_parent = r#"<Overrides><VariantOverride nodeId="22" effectId="21"/></Overrides>"#;
        let mut tree = tree();
        tree.nodes.get_mut(&NodeId(1)).unwrap().linked = [2, 3, 5, 12, 20, 22].map(NodeId).into();
        tree.nodes.get_mut(&NodeId(22)).unwrap().linked = [21, 1].map(NodeId).into();
        let mut b = build("1,20,22", off_parent, "");
        b.apply(&Op::Alloc(NodeId(2)), &tree, &mut RequestBudget::default())
            .unwrap();
        assert_eq!(nodes(&b), [1, 20, 22, 2]);
        assert!(variants(&b).is_empty());
    }

    #[test]
    fn alloc_of_a_parent_drops_an_override_the_load_could_not_import() {
        let mut b = build("1", IMPORT_21, "");
        apply(&mut b, &Op::Alloc(NodeId(20))).unwrap();
        assert_eq!(nodes(&b), [1, 20]);
        assert!(variants(&b).is_empty());
    }

    #[test]
    fn apply_charges_the_budget_in_stage_build_ops() {
        let mut b = build("1,2,4", "", "");
        let limits = BudgetLimits::default().with(Counter::Iterations, 1);
        let mut budget = RequestBudget::new(limits);
        let err = b
            .apply(&Op::Dealloc(NodeId(4)), &tree(), &mut budget)
            .unwrap_err();
        let BuildError::BudgetExceeded(BudgetExceeded { stage, .. }) = err else {
            panic!("{err:?}");
        };
        assert_eq!(stage, "build.ops");
        assert_eq!(budget.stage(), RequestBudget::default().stage());
    }
}
