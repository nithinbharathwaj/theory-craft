//! Passive tree pathing as PoB2 does it (design note 0019): the shortest path to each node, and
//! the edits PoB2 makes in more than one step, as lists of [`Op`]s.
//!
//! Nothing here changes a [`Build`]: apply the ops with [`Build::apply`].

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use tc_core::RequestBudget;
use tc_core::budget::{Counter, reserve_btree_entry};

use crate::model::reserve_items;
use crate::ops::{Role, connected, inferred, modes, settle};
use crate::{Build, BuildError, EffectId, NodeId, Op, OpFault, PassiveSpec, Tree};

/// The stage pathing charges the request budget as.
const STAGE: &str = "build.pathing";

/// The distance PoB2 gives an unreached node; no path is this long.
const UNREACHED: u32 = 1000;

/// The shortest path from the allocated tree to each node, as PoB2 finds them.
#[derive(Clone, Debug)]
pub struct Paths<'t> {
    tree: &'t Tree,
    modes: BTreeMap<NodeId, u8>,
    choices: BTreeMap<NodeId, EffectId>,
    visits: BTreeMap<NodeId, Visit>,
    prune: Vec<Op>,
}

/// How the search reached a node.
#[derive(Clone, Copy, Debug)]
struct Visit {
    distance: u32,
    root: NodeId,
    /// The node the path steps from; `None` for an allocated node.
    previous: Option<NodeId>,
}

// Behaviour reference: src/Classes/PassiveSpec.lua BuildNodePathsToRootNodes,
// BuildAllDependsAndPaths § paths (lines 1526-1598, 2214-2238) @ 868135ae; Load § importChoice,
// BuildAllDependsAndPaths § detached quest reward nodes, alternateClassStartNodes (lines 224-253,
// 2258-2263, 2280-2284) @ 60e8e7c4
impl<'t> Paths<'t> {
    /// Searches the paths from `build`'s allocation as PoB2 loads it and the class starts it
    /// grants, charging `budget` as stage `build.pathing`. `jewel_sockets` are the tree's sockets
    /// holding a jewel that changes PoB2's roots or prune. They describe that allocation only: make
    /// a new `Paths` after applying ops.
    ///
    /// # Errors
    ///
    /// [`BuildError::InvalidOp`] with [`OpFault::Unmodelled`] or [`OpFault::NotAllocatable`], or
    /// [`BuildError::BudgetExceeded`].
    pub fn new(
        build: &Build,
        tree: &'t Tree,
        jewel_sockets: &BTreeSet<NodeId>,
        budget: &mut RequestBudget,
    ) -> Result<Self, BuildError> {
        staged(budget, |budget| {
            let spec = build.passive_spec.as_loaded(tree, budget)?;
            let Loaded {
                modes,
                choices,
                ops,
                ..
            } = load(&spec, tree, jewel_sockets, budget)?;
            let mut paths = Self {
                tree,
                modes,
                choices,
                visits: BTreeMap::new(),
                prune: ops,
            };
            paths.search(budget)?;
            Ok(paths)
        })
    }

    fn search(&mut self, budget: &mut RequestBudget) -> Result<(), BuildError> {
        let tree = self.tree;
        budget.reserve_bytes(size_of::<NodeId>().saturating_mul(self.modes.len()))?;
        let roots: VecDeque<NodeId> = (self.modes.keys())
            .copied()
            .filter(|&id| tree.node(id).is_ok())
            .collect();
        for &id in &roots {
            let root = Visit {
                distance: 0,
                root: id,
                previous: None,
            };
            self.visit(id, root, budget)?;
        }
        for (&id, node) in &tree.nodes {
            if node.detached() && !self.modes.contains_key(&id) {
                let alone = Visit {
                    distance: 1,
                    root: id,
                    previous: None,
                };
                self.visit(id, alone, budget)?;
            }
        }
        // PoB2's 0-1 BFS is a plain BFS here: every allocated node is a start and is never
        // relaxed again, so every relaxed step weighs 1 (design note 0019 §2).
        self.spread(roots, budget)?;
        let starts = tree.alternate_starts(&self.modes, budget)?;
        for &id in &starts {
            let root = Visit {
                distance: 0,
                root: id,
                previous: None,
            };
            self.visit(id, root, budget)?;
        }
        self.spread(starts.into_iter().collect(), budget)?;
        Ok(())
    }

    fn spread(
        &mut self,
        mut queue: VecDeque<NodeId>,
        budget: &mut RequestBudget,
    ) -> Result<(), BuildError> {
        while let Some(id) = queue.pop_front() {
            for to in self.relax(id, budget)? {
                queue.push_back(to);
            }
        }
        Ok(())
    }

    /// Relaxes the links of `id`, returning the nodes it reached anew.
    fn relax(&mut self, id: NodeId, budget: &mut RequestBudget) -> Result<Vec<NodeId>, BuildError> {
        let tree = self.tree;
        let (Ok(node), Some(&from)) = (tree.node(id), self.visits.get(&id)) else {
            return Ok(Vec::new());
        };
        let allocated = |id: NodeId| self.modes.contains_key(&id);
        if !node.unlocked(&allocated) {
            return Ok(Vec::new());
        }
        budget.charge_iter(Counter::Iterations, node.linked.len())?;
        let mut reached = Vec::new();
        for &to in &node.linked {
            let Ok(other) = tree.node(to) else { continue };
            if allocated(to)
                || other.role == Role::Start
                || !other.steps_from(node, from.distance == 0)
                || !other.pathable(&allocated, &self.choices)
            {
                continue;
            }
            let distance = from.distance.saturating_add(1);
            let better = match self.visits.get(&to) {
                None => distance < UNREACHED,
                Some(old) => {
                    distance < old.distance
                        || (distance == old.distance
                            && self.mode(from.root) == 0
                            && self.mode(old.root) != 0)
                }
            };
            if better {
                reached.push(to);
            }
        }
        let visit = Visit {
            distance: from.distance.saturating_add(1),
            root: from.root,
            previous: Some(id),
        };
        for &to in &reached {
            self.visit(to, visit, budget)?;
        }
        Ok(reached)
    }

    fn visit(
        &mut self,
        id: NodeId,
        visit: Visit,
        budget: &mut RequestBudget,
    ) -> Result<(), BuildError> {
        if !self.visits.contains_key(&id) {
            reserve_btree_entry::<NodeId, Visit>(budget)?;
        }
        self.visits.insert(id, visit);
        Ok(())
    }

    fn mode(&self, id: NodeId) -> u8 {
        self.modes.get(&id).copied().unwrap_or(0)
    }

    /// The number of nodes the path to `node` allocates: 0 for an allocated node or granted class
    /// start, `None` if no path reaches it. [`Self::alloc`] may still refuse the node.
    #[must_use]
    pub fn distance(&self, node: NodeId) -> Option<u32> {
        self.visits.get(&node).map(|visit| visit.distance)
    }

    /// The nodes the path to `node` allocates, `node` first; empty at distance 0, `None`
    /// for a node no path reaches. PoB2 may take another path as long (design note 0019 §1).
    #[must_use]
    pub fn path(&self, node: NodeId) -> Option<Vec<NodeId>> {
        let mut visit = self.visits.get(&node)?;
        let mut path = vec![node];
        while let Some(previous) = visit.previous
            && path.len() <= self.visits.len()
        {
            visit = self.visits.get(&previous)?;
            path.push(previous);
        }
        if visit.distance == 0 {
            path.pop();
        }
        Some(path)
    }

    /// The ops that allocate `node` as PoB2's `AllocNode` does in normal allocation: the
    /// [`Op::SetVariant`]s and [`Op::Dealloc`]s of the changes PoB2 makes when loading the build,
    /// then one [`Op::Alloc`] per node of its path, the one next to the tree first.
    /// Refuses, rather than approximates, a path from a weapon set (design note 0019 §5).
    ///
    /// # Errors
    ///
    /// [`BuildError::InvalidOp`] with [`OpFault::UnknownNode`], [`OpFault::NotAllocatable`],
    /// [`OpFault::AlreadyAllocated`], [`OpFault::Locked`], [`OpFault::NoPath`] or
    /// [`OpFault::WeaponSetBranch`].
    // Behaviour reference: src/Classes/PassiveSpec.lua AllocNode, GetEffectiveAllocationPath
    // (lines 1067-1148) @ 868135ae; AllocNode § isOnlyWeaponSet (lines 1123-1126) @ 60e8e7c4
    pub fn alloc(&self, node: NodeId) -> Result<Vec<Op>, BuildError> {
        let target = self.tree.allocatable(node)?;
        if self.modes.contains_key(&node) {
            return Err(OpFault::AlreadyAllocated.into());
        }
        let allocated = |id: NodeId| self.modes.contains_key(&id);
        if !target.pathable(&allocated, &self.choices) {
            return Err(OpFault::Locked.into());
        }
        let visit = self.visits.get(&node).ok_or(OpFault::NoPath)?;
        if self.mode(visit.root) != 0 {
            return Err(OpFault::WeaponSetBranch.into());
        }
        if target.only_weapon_set {
            return Err(OpFault::OnlyWeaponSet.into());
        }
        let path = self.path(node).unwrap_or_default();
        let mut ops = self.prune.clone();
        ops.extend(path.into_iter().rev().map(Op::Alloc));
        Ok(ops)
    }
}

/// The ops that deallocate `node` as PoB2's `DeallocNode` does: [`Op::Dealloc`]s of the node and
/// of every node that goes with it, each applicable in turn. Charges `budget` as stage
/// `build.pathing`. The resulting allocation is PoB2's exactly (design note 0019 §4).
///
/// # Errors
///
/// [`BuildError::InvalidOp`] with [`OpFault::UnknownNode`], [`OpFault::NotAllocatable`],
/// [`OpFault::NotAllocated`] or [`OpFault::Unmodelled`], or [`OpFault::NotAllocatable`] when a
/// node that goes with it is one ops cannot deallocate; [`BuildError::BudgetExceeded`].
// Behaviour reference: src/Classes/PassiveSpec.lua DeallocNode, BuildAllDependsAndPaths
// (lines 1165-1178, 1610-1615, 1743-1751, 2000-2170) @ 868135ae
pub fn dealloc(
    build: &Build,
    tree: &Tree,
    node: NodeId,
    jewel_sockets: &BTreeSet<NodeId>,
    budget: &mut RequestBudget,
) -> Result<Vec<Op>, BuildError> {
    staged(budget, |budget| {
        let spec = &*build.passive_spec.as_loaded(tree, budget)?;
        tree.allocatable(node)?;
        if !spec.nodes.contains(&node) {
            return Err(OpFault::NotAllocated.into());
        }
        let Loaded {
            modes,
            choices,
            mut ops,
            mut scratch,
        } = load(spec, tree, jewel_sockets, budget)?;
        if !modes.contains_key(&node) {
            return Err(OpFault::NotAllocated.into());
        }
        let depends = depends(tree, &modes, node, budget)?;
        let (kept, _) = rebuild(spec, tree, modes, choices, &depends, budget)?;
        ops.extend(deallocs(&mut scratch, tree, node, &kept, budget)?);
        Ok(ops)
    })
}

/// The ops that give the variant node `node` the variant `effect` as PoB2's variant popup does:
/// [`Op::Dealloc`]s of the nodes the new choice leaves without their requirement, and of those
/// cut off with them, then [`Op::SetVariant`]. Charges `budget` as stage `build.pathing`.
///
/// # Errors
///
/// [`BuildError::InvalidOp`] with [`OpFault::UnknownNode`], [`OpFault::UnknownVariant`] or
/// [`OpFault::Unmodelled`], or [`OpFault::NotAllocatable`] when a node that goes is one ops cannot
/// deallocate; [`BuildError::BudgetExceeded`].
// Behaviour reference: src/Classes/TreeTab.lua ModifyVariantPopup and
// src/Classes/PassiveSpec.lua SwitchVariantNode, BuildAllDependsAndPaths (lines 3038-3057,
// 1610-1615) @ 868135ae
pub fn set_variant(
    build: &Build,
    tree: &Tree,
    node: NodeId,
    effect: EffectId,
    jewel_sockets: &BTreeSet<NodeId>,
    budget: &mut RequestBudget,
) -> Result<Vec<Op>, BuildError> {
    staged(budget, |budget| {
        if !tree.node(node)?.variants.contains(&effect) {
            return Err(OpFault::UnknownVariant.into());
        }
        let spec = &*build.passive_spec.as_loaded(tree, budget)?;
        let Loaded {
            modes,
            mut choices,
            mut ops,
            mut scratch,
        } = load(spec, tree, jewel_sockets, budget)?;
        choices.insert(node, effect);
        modelled(tree, &modes, &choices, jewel_sockets)?;
        let (kept, _) = rebuild(spec, tree, modes, choices, &BTreeSet::new(), budget)?;
        ops.extend(deallocs(&mut scratch, tree, node, &kept, budget)?);
        reserve_items(&mut ops, 1, budget)?;
        ops.push(Op::SetVariant { node, effect });
        Ok(ops)
    })
}

fn staged<T>(
    budget: &mut RequestBudget,
    run: impl FnOnce(&mut RequestBudget) -> Result<T, BuildError>,
) -> Result<T, BuildError> {
    let outer = budget.enter_stage(STAGE);
    let out = run(budget);
    budget.enter_stage(outer);
    out
}

/// Refuses an allocation whose nodes change PoB2's roots: an allocated socket of `jewel_sockets`,
/// an `AllocateFromNodeRadius` node, or a variant chosen with `AlternateClassStart`. A node's own
/// `AlternateClassStart` is modelled: see [`Tree::alternate_starts`].
fn modelled(
    tree: &Tree,
    modes: &BTreeMap<NodeId, u8>,
    choices: &BTreeMap<NodeId, EffectId>,
    jewel_sockets: &BTreeSet<NodeId>,
) -> Result<(), OpFault> {
    let unmodelled = jewel_sockets.iter().any(|id| modes.contains_key(id))
        || modes.keys().any(|id| {
            tree.node(*id).is_ok_and(|node| {
                node.radius_leap
                    || choices
                        .get(id)
                        .is_some_and(|e| node.alternate_start_variants.contains(e))
            })
        });
    if unmodelled {
        Err(OpFault::Unmodelled)
    } else {
        Ok(())
    }
}

type Allocation = (BTreeMap<NodeId, u8>, BTreeMap<NodeId, EffectId>);

struct Loaded {
    modes: BTreeMap<NodeId, u8>,
    choices: BTreeMap<NodeId, EffectId>,
    ops: Vec<Op>,
    scratch: PassiveSpec,
}

// Behaviour reference: src/Classes/PassiveSpec.lua ImportFromNodeList, BuildAllDependsAndPaths
// (lines 429-493, 1610-1615, 2000-2170) @ 868135ae
fn load(
    spec: &PassiveSpec,
    tree: &Tree,
    jewel_sockets: &BTreeSet<NodeId>,
    budget: &mut RequestBudget,
) -> Result<Loaded, BuildError> {
    let modes = modes(spec);
    let mut choices = tree.choices(&spec.variant_overrides);
    modelled(tree, &modes, &choices, jewel_sockets)?;
    let inferred = inferred(tree, &modes, &choices, budget)?;
    for (&node, &effect) in &inferred {
        reserve_btree_entry::<NodeId, EffectId>(budget)?;
        choices.insert(node, effect);
    }
    modelled(tree, &modes, &choices, jewel_sockets)?;
    let (modes, choices) = rebuild(spec, tree, modes, choices, &BTreeSet::new(), budget)?;
    budget.reserve_bytes(size_of_val(spec.nodes.as_slice()))?;
    let mut scratch = spec.clone();
    let mut ops = match spec.nodes.iter().find(|id| !modes.contains_key(id)) {
        Some(&origin) => match deallocs(&mut scratch, tree, origin, &modes, budget) {
            Err(BuildError::InvalidOp(OpFault::HasDependents)) => {
                return Err(OpFault::Unmodelled.into());
            }
            ops => ops?,
        },
        None => Vec::new(),
    };
    reserve_items(&mut ops, inferred.len(), budget)?;
    for (&node, &effect) in inferred.iter().filter(|(node, _)| modes.contains_key(node)) {
        scratch
            .set_variant(node, effect, tree, budget)
            .map_err(|_| OpFault::Unmodelled)?;
        ops.push(Op::SetVariant { node, effect });
    }
    Ok(Loaded {
        modes,
        choices,
        ops,
        scratch,
    })
}

// Behaviour reference: src/Classes/PassiveSpec.lua DeallocNode, DeallocSingleNode,
// BuildAllDependsAndPaths (lines 1150-1178, 1610-1615, 2000-2170) @ 868135ae
fn rebuild(
    spec: &PassiveSpec,
    tree: &Tree,
    mut modes: BTreeMap<NodeId, u8>,
    mut choices: BTreeMap<NodeId, EffectId>,
    depends: &BTreeSet<NodeId>,
    budget: &mut RequestBudget,
) -> Result<Allocation, BuildError> {
    let before: Vec<NodeId> = modes.keys().copied().collect();
    modes.retain(|id, _| !depends.contains(id));
    let kept = settle(tree, &modes, &choices, budget)?;
    modes.retain(|id, _| kept.contains(id));
    let removed: BTreeSet<NodeId> = before.into_iter().filter(|id| !kept.contains(id)).collect();
    choices.retain(|id, _| !removed.contains(id));
    budget.charge_iter(
        Counter::Iterations,
        removed.len().saturating_add(modes.len()),
    )?;
    let kept_override = removed.iter().any(|id| {
        !depends.contains(id)
            && spec.attribute_overrides.contains_key(id)
            && tree.node(*id).is_ok_and(|node| node.attribute)
    });
    let locked = modes.keys().any(|id| {
        tree.node(*id).is_ok_and(|node| {
            node.unlock_constraint.iter().any(|c| removed.contains(c))
                || node
                    .requirement_parent()
                    .is_some_and(|p| removed.contains(&p))
        })
    });
    if kept_override || locked {
        return Err(OpFault::Unmodelled.into());
    }
    Ok((modes, choices))
}

// Behaviour reference: src/Classes/PassiveSpec.lua BuildAllDependsAndPaths (lines 1743-1751,
// 2000-2060) @ 868135ae
fn depends(
    tree: &Tree,
    modes: &BTreeMap<NodeId, u8>,
    node: NodeId,
    budget: &mut RequestBudget,
) -> Result<BTreeSet<NodeId>, BuildError> {
    for _ in 0..modes.len().saturating_mul(4) {
        reserve_btree_entry::<NodeId, u8>(budget)?;
    }
    let mut out: BTreeSet<NodeId> = modes
        .keys()
        .copied()
        .filter(|&id| {
            id == node
                || tree
                    .node(id)
                    .is_ok_and(|n| n.unlock_constraint.contains(&node))
        })
        .collect();
    let mode = modes.get(&node).copied().unwrap_or(0);
    let mut passable: BTreeMap<NodeId, u8> = modes
        .iter()
        .filter(|&(_, &m)| m == 0 || (mode > 0 && m == mode))
        .map(|(&id, &m)| (id, m))
        .collect();
    let before = connected(tree, &passable, budget)?;
    passable.remove(&node);
    let after = connected(tree, &passable, budget)?;
    out.extend(before.difference(&after));
    Ok(out)
}

/// [`Op::Dealloc`]s that take `scratch` to `kept`, each applied to it in turn: the nodes farthest from
/// `origin` first, and of those that do not apply yet, the next.
fn deallocs(
    scratch: &mut PassiveSpec,
    tree: &Tree,
    origin: NodeId,
    kept: &BTreeMap<NodeId, u8>,
    budget: &mut RequestBudget,
) -> Result<Vec<Op>, BuildError> {
    let mut pending: Vec<NodeId> = scratch
        .nodes
        .iter()
        .copied()
        .filter(|id| !kept.contains_key(id))
        .collect();
    pending.sort_unstable();
    pending.dedup();
    let distance = distances(tree, origin, &pending, budget)?;
    pending.sort_by_key(|id| std::cmp::Reverse(distance.get(id).copied().unwrap_or(u32::MAX)));
    let mut ops = Vec::new();
    reserve_items(&mut ops, pending.len(), budget)?;
    // Distance does not capture every dependency (unlock constraints, variant requirements,
    // loops), so a refused node waits and the farthest one that applies goes first.
    while !pending.is_empty() {
        let mut applied = None;
        for (at, &id) in pending.iter().enumerate() {
            match scratch.dealloc(id, tree, budget) {
                Ok(()) => {
                    applied = Some(at);
                    break;
                }
                Err(BuildError::InvalidOp(OpFault::HasDependents)) => {}
                Err(err) => return Err(err),
            }
        }
        let at = applied.ok_or(OpFault::HasDependents)?;
        ops.push(Op::Dealloc(pending.remove(at)));
    }
    Ok(ops)
}

/// The number of links from `origin` to each node of `nodes`, through `nodes`.
fn distances(
    tree: &Tree,
    origin: NodeId,
    nodes: &[NodeId],
    budget: &mut RequestBudget,
) -> Result<BTreeMap<NodeId, u32>, BuildError> {
    let mut distance: BTreeMap<NodeId, u32> = BTreeMap::new();
    reserve_btree_entry::<NodeId, u32>(budget)?;
    distance.insert(origin, 0);
    let mut queue = VecDeque::from([origin]);
    while let Some(id) = queue.pop_front() {
        let (Ok(node), Some(&at)) = (tree.node(id), distance.get(&id)) else {
            continue;
        };
        budget.charge_iter(Counter::Iterations, node.linked.len())?;
        for &to in &node.linked {
            if nodes.binary_search(&to).is_ok() && !distance.contains_key(&to) {
                reserve_btree_entry::<NodeId, u32>(budget)?;
                distance.insert(to, at.saturating_add(1));
                queue.push_back(to);
            }
        }
    }
    Ok(distance)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use crate::Limits;
    use crate::ops::tests::{node, requirement};

    /// Main tree: start 1; 2 and 3 linked to it, both to 4; 5 past 4; 6 past 5, unlocked by 2; 7
    /// a fixed node past 3; 8 past 6. Ascendancy `A`: start 10, 11 past it, 12 past 11, 9 a main
    /// node past 11 only. Variant node 20 by 1, with variants 100 and 200; 21 past it needs 200,
    /// 22 past 21; 23 past 20 has a requirement naming no variant, which is never met.
    /// Multiple-choice node 30 by 1, with option 31, which lets paths start from start 40; 41 past
    /// 40, 42 past 41.
    fn tree() -> Tree {
        let mut tree = Tree::default();
        for (id, role, linked) in [
            (1, Role::Start, &[2, 3, 20, 30][..]),
            (2, Role::Allocatable, &[1, 4, 24]),
            (3, Role::Allocatable, &[1, 4, 7]),
            (4, Role::Allocatable, &[2, 3, 5]),
            (5, Role::Allocatable, &[4, 6]),
            (6, Role::Allocatable, &[5, 8]),
            (7, Role::Fixed, &[3]),
            (8, Role::Allocatable, &[6]),
            (9, Role::Allocatable, &[11]),
            (10, Role::Start, &[11]),
            (11, Role::Allocatable, &[9, 10, 12]),
            (12, Role::Allocatable, &[11]),
            (20, Role::Allocatable, &[1, 21, 23]),
            (21, Role::Allocatable, &[20, 22]),
            (22, Role::Allocatable, &[21]),
            (23, Role::Allocatable, &[20]),
            (24, Role::Allocatable, &[2]),
            (25, Role::Allocatable, &[]),
            (30, Role::Allocatable, &[1, 31]),
            (31, Role::Fixed, &[30, 32]),
            (32, Role::Allocatable, &[31, 33]),
            (33, Role::Allocatable, &[32]),
            (40, Role::Start, &[41]),
            (41, Role::Allocatable, &[40, 42]),
            (42, Role::Allocatable, &[41]),
        ] {
            tree.nodes.insert(NodeId(id), node(role, linked));
        }
        let nodes = &mut tree.nodes;
        nodes.get_mut(&NodeId(6)).unwrap().unlock_constraint = Box::new([NodeId(2)]);
        for id in [10, 11, 12] {
            nodes.get_mut(&NodeId(id)).unwrap().ascendancy = Some("A".into());
        }
        nodes.get_mut(&NodeId(20)).unwrap().variants = Box::new([EffectId(100), EffectId(200)]);
        nodes.get_mut(&NodeId(21)).unwrap().requirement = requirement(20, Some(200));
        nodes.get_mut(&NodeId(23)).unwrap().requirement = requirement(20, None);
        nodes.get_mut(&NodeId(25)).unwrap().free = true;
        nodes.get_mut(&NodeId(24)).unwrap().only_weapon_set = true;
        nodes.get_mut(&NodeId(30)).unwrap().multiple_choice = true;
        let option = nodes.get_mut(&NodeId(31)).unwrap();
        option.option = true;
        option.alternate_starts = Box::new([NodeId(40)]);
        tree
    }

    const NO_JEWELS: &BTreeSet<NodeId> = &BTreeSet::new();

    const CHOICE_200: &str =
        r#"<Overrides><VariantOverride nodeId="20" effectId="200"/></Overrides>"#;

    fn build(nodes: &str, extra: &str) -> Build {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="50"/><Tree><Spec treeVersion="0_5" classInternalId="1"
            ascendancyInternalId="" nodes="{nodes}">{extra}</Spec></Tree></PathOfBuilding2>"#
        );
        Build::from_xml(
            xml.as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default(),
        )
        .unwrap()
    }

    fn ids(list: &[u32]) -> Vec<NodeId> {
        list.iter().copied().map(NodeId).collect()
    }

    fn fault(result: Result<impl std::fmt::Debug, BuildError>) -> OpFault {
        match result {
            Err(BuildError::InvalidOp(fault)) => fault,
            other => panic!("{other:?}"),
        }
    }

    /// Applies `ops` to `build` and returns its allocated nodes, ascending.
    fn applied(mut build: Build, ops: &[Op], tree: &Tree) -> Vec<u32> {
        for op in ops {
            build
                .apply(op, tree, &mut RequestBudget::default())
                .unwrap();
        }
        let mut nodes: Vec<u32> = build.passive_spec.nodes.iter().map(|n| n.0).collect();
        nodes.sort_unstable();
        nodes
    }

    #[test]
    fn path_takes_the_first_shortest_route_in_link_order() {
        let tree = tree();
        let b = build("1", "");
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(5)), Some(ids(&[5, 4, 2])));
        assert_eq!(paths.distance(NodeId(5)), Some(3));
        assert_eq!(paths.path(NodeId(1)), Some(Vec::new()));
        assert_eq!(paths.distance(NodeId(1)), Some(0));
        let ops = paths.alloc(NodeId(5)).unwrap();
        assert_eq!(ops, [2, 4, 5].map(|id| Op::Alloc(NodeId(id))));
        assert_eq!(applied(b, &ops, &tree), [1, 2, 4, 5]);
    }

    #[test]
    fn path_from_a_normal_root_wins_a_tie_with_a_weapon_set_root() {
        let tree = tree();
        let b = build("1,2,3", r#"<WeaponSet1 nodes="2"/>"#);
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.alloc(NodeId(4)).unwrap(), [Op::Alloc(NodeId(4))]);
        let only_set = build("1,2", r#"<WeaponSet1 nodes="2"/>"#);
        let paths = Paths::new(&only_set, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(fault(paths.alloc(NodeId(4))), OpFault::WeaponSetBranch);
    }

    #[test]
    fn path_leaves_an_ascendancy_only_from_an_allocated_node() {
        let tree = tree();
        let b = build("1,10", "");
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(12)), Some(ids(&[12, 11])));
        assert_eq!(paths.path(NodeId(9)), None);
        let grown = build("1,10,11", "");
        let paths = Paths::new(&grown, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(9)), Some(ids(&[9])));
    }

    #[test]
    fn path_neither_enters_nor_leaves_a_locked_node() {
        let tree = tree();
        let b = build("1,3,4,5", "");
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(6)), None);
        assert_eq!(fault(paths.alloc(NodeId(6))), OpFault::Locked);
        let unlocked = build("1,2,4,5", "");
        let paths = Paths::new(&unlocked, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(8)), Some(ids(&[8, 6])));
        let stranded = build("1,3,4,5,6", "");
        let paths = Paths::new(&stranded, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(8)), None);
        assert_eq!(fault(paths.alloc(NodeId(8))), OpFault::NoPath);
    }

    #[test]
    fn path_enters_a_requirement_node_only_while_its_variant_is_chosen() {
        let tree = tree();
        let unchosen = build("1,20", "");
        let paths = Paths::new(&unchosen, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(fault(paths.alloc(NodeId(22))), OpFault::NoPath);
        assert_eq!(fault(paths.alloc(NodeId(21))), OpFault::Locked);
        let chosen = build("1,20", CHOICE_200);
        let paths = Paths::new(&chosen, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(22)), Some(ids(&[22, 21])));
    }

    #[test]
    fn path_to_an_unallocated_variant_node_gives_it_its_first_variant() {
        let tree = tree();
        let b = build("1", "");
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        let ops = paths.alloc(NodeId(20)).unwrap();
        let mut grown = b.clone();
        grown
            .apply(&ops[0], &tree, &mut RequestBudget::default())
            .unwrap();
        let overrides = &grown.passive_spec.variant_overrides;
        assert_eq!(overrides.len(), 1);
        assert_eq!(overrides[0].effect, EffectId(100));
    }

    #[test]
    fn path_is_not_found_at_the_unreached_distance() {
        let mut tree = Tree::default();
        let last = UNREACHED + 1;
        for id in 1..=last {
            let linked = [id - 1, id + 1];
            let role = if id == 1 {
                Role::Start
            } else {
                Role::Allocatable
            };
            tree.nodes.insert(NodeId(id), node(role, &linked));
        }
        let b = build("1", "");
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.distance(NodeId(UNREACHED)), Some(UNREACHED - 1));
        assert_eq!(paths.distance(NodeId(last)), None);
    }

    #[test]
    fn alloc_refuses_a_node_it_cannot_reach_or_allocate() {
        let tree = tree();
        let b = build("1,3", "");
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(fault(paths.alloc(NodeId(99))), OpFault::UnknownNode);
        assert_eq!(fault(paths.alloc(NodeId(7))), OpFault::NotAllocatable);
        assert_eq!(fault(paths.alloc(NodeId(3))), OpFault::AlreadyAllocated);
        assert_eq!(fault(paths.alloc(NodeId(12))), OpFault::NoPath);
    }

    #[test]
    fn paths_refuse_an_allocation_that_changes_the_roots() {
        let mut leap = tree();
        leap.nodes.get_mut(&NodeId(3)).unwrap().radius_leap = true;
        let b = build("1,3", "");
        let budget = &mut RequestBudget::default();
        assert_eq!(
            fault(Paths::new(&b, &leap, NO_JEWELS, budget)),
            OpFault::Unmodelled
        );
        assert_eq!(
            fault(dealloc(&b, &leap, NodeId(3), NO_JEWELS, budget)),
            OpFault::Unmodelled
        );
        let mut seeker = tree();
        seeker
            .nodes
            .get_mut(&NodeId(20))
            .unwrap()
            .alternate_start_variants = Box::new([EffectId(200)]);
        let chosen = build("1,20", CHOICE_200);
        assert_eq!(
            fault(Paths::new(&chosen, &seeker, NO_JEWELS, budget)),
            OpFault::Unmodelled
        );
        let unchosen = build("1,20", "");
        assert!(Paths::new(&unchosen, &seeker, NO_JEWELS, budget).is_ok());
        let jewel = BTreeSet::from([NodeId(3)]);
        let tree = tree();
        assert_eq!(
            fault(Paths::new(&b, &tree, &jewel, budget)),
            OpFault::Unmodelled
        );
        assert_eq!(
            fault(dealloc(&b, &tree, NodeId(3), &jewel, budget)),
            OpFault::Unmodelled
        );
        let switch = set_variant(&unchosen, &tree, NodeId(20), EffectId(200), &jewel, budget);
        assert!(switch.is_ok());
        let in_unallocated = BTreeSet::from([NodeId(2)]);
        assert!(Paths::new(&b, &tree, &in_unallocated, budget).is_ok());
        let switch = set_variant(
            &unchosen,
            &seeker,
            NodeId(20),
            EffectId(200),
            NO_JEWELS,
            budget,
        );
        assert_eq!(fault(switch), OpFault::Unmodelled);
    }

    #[test]
    fn alloc_first_deallocates_the_nodes_pob_prunes_on_load() {
        let tree = tree();
        let b = build("1,5", "");
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.distance(NodeId(5)), Some(3));
        let ops = paths.alloc(NodeId(4)).unwrap();
        assert_eq!(
            ops,
            [
                Op::Dealloc(NodeId(5)),
                Op::Alloc(NodeId(2)),
                Op::Alloc(NodeId(4))
            ]
        );
        assert_eq!(applied(b, &ops, &tree), [1, 2, 4]);
    }

    #[test]
    fn dealloc_of_a_node_pob_prunes_on_load_is_refused() {
        let b = build("1,5", "");
        let pruned = dealloc(
            &b,
            &tree(),
            NodeId(5),
            NO_JEWELS,
            &mut RequestBudget::default(),
        );
        assert_eq!(fault(pruned), OpFault::NotAllocated);
    }

    #[test]
    fn pathing_first_sets_the_variant_pob_infers_on_load() {
        let tree = tree();
        let b = build("1,20,21", "");
        let budget = &mut RequestBudget::default();
        let inferred = Op::SetVariant {
            node: NodeId(20),
            effect: EffectId(200),
        };
        let paths = Paths::new(&b, &tree, NO_JEWELS, budget).unwrap();
        let ops = paths.alloc(NodeId(22)).unwrap();
        assert_eq!(ops, [inferred.clone(), Op::Alloc(NodeId(22))]);
        assert_eq!(applied(b.clone(), &ops, &tree), [1, 20, 21, 22]);
        let ops = dealloc(&b, &tree, NodeId(21), NO_JEWELS, budget).unwrap();
        assert_eq!(ops, [inferred, Op::Dealloc(NodeId(21))]);
    }

    #[test]
    fn load_deallocates_unmet_requirement_nodes_before_setting_inferred_variants() {
        let tree = tree();
        let b = build("1,20,21,23", "");
        let budget = &mut RequestBudget::default();
        let paths = Paths::new(&b, &tree, NO_JEWELS, budget).unwrap();
        let ops = paths.alloc(NodeId(22)).unwrap();
        let inferred = Op::SetVariant {
            node: NodeId(20),
            effect: EffectId(200),
        };
        assert_eq!(
            ops,
            [Op::Dealloc(NodeId(23)), inferred, Op::Alloc(NodeId(22))]
        );
        assert_eq!(applied(b.clone(), &ops, &tree), [1, 20, 21, 22]);
        let ops = dealloc(&b, &tree, NodeId(21), NO_JEWELS, budget).unwrap();
        assert_eq!(applied(b, &ops, &tree), [1, 20]);
    }

    #[test]
    fn a_weapon_set_node_cut_off_by_a_normal_dealloc_is_pruned_not_a_dependent() {
        let mut tree = tree();
        tree.nodes.get_mut(&NodeId(4)).unwrap().attribute = true;
        let set = r#"<WeaponSet1 nodes="4"/>"#;
        let budget = &mut RequestBudget::default();
        let plain = build("1,2,4", set);
        let ops = dealloc(&plain, &tree, NodeId(2), NO_JEWELS, budget).unwrap();
        assert_eq!(applied(plain, &ops, &tree), [1]);
        let with_override = build(
            "1,2,4",
            r#"<WeaponSet1 nodes="4"/>
            <Overrides><AttributeOverride strNodes="" dexNodes="4" intNodes=""/></Overrides>"#,
        );
        let cut = dealloc(&with_override, &tree, NodeId(2), NO_JEWELS, budget);
        assert_eq!(fault(cut), OpFault::Unmodelled);
    }

    #[test]
    fn pruning_an_attribute_override_outside_the_dealloc_is_unmodelled() {
        let mut tree = tree();
        tree.nodes.get_mut(&NodeId(22)).unwrap().attribute = true;
        let b = build(
            "1,20,21,22",
            r#"<Overrides><VariantOverride nodeId="20" effectId="200"/>
            <AttributeOverride strNodes="" dexNodes="22" intNodes=""/></Overrides>"#,
        );
        let budget = &mut RequestBudget::default();
        let switch = set_variant(&b, &tree, NodeId(20), EffectId(100), NO_JEWELS, budget);
        assert_eq!(fault(switch), OpFault::Unmodelled);
        let ops = dealloc(&b, &tree, NodeId(20), NO_JEWELS, budget).unwrap();
        assert_eq!(applied(b, &ops, &tree), [1]);
    }

    #[test]
    fn cutting_off_an_unlocking_node_its_locked_nodes_outlive_is_unmodelled() {
        let mut tree = tree();
        tree.nodes.get_mut(&NodeId(5)).unwrap().unlock_constraint = Box::new([NodeId(12)]);
        let b = build("1,3,4,5,10,11,12", "");
        let budget = &mut RequestBudget::default();
        let cut = dealloc(&b, &tree, NodeId(11), NO_JEWELS, budget);
        assert_eq!(fault(cut), OpFault::Unmodelled);
        let ops = dealloc(&b, &tree, NodeId(12), NO_JEWELS, budget).unwrap();
        assert_eq!(applied(b, &ops, &tree), [1, 3, 4, 10, 11]);
    }

    #[test]
    fn path_to_a_free_node_linked_to_none_is_the_node_alone() {
        let tree = tree();
        let b = build("1", "");
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(25)), Some(ids(&[25])));
        assert_eq!(paths.distance(NodeId(25)), Some(1));
        let ops = paths.alloc(NodeId(25)).unwrap();
        assert_eq!(ops, [Op::Alloc(NodeId(25))]);
        assert_eq!(applied(b, &ops, &tree), [1, 25]);
        let allocated = build("1,25", "");
        let paths =
            Paths::new(&allocated, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(25)), Some(Vec::new()));
        assert_eq!(fault(paths.alloc(NodeId(25))), OpFault::AlreadyAllocated);
    }

    #[test]
    fn alloc_refuses_an_only_weapon_set_node_with_a_path() {
        let tree = tree();
        let b = build("1", "");
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(24)), Some(ids(&[24, 2])));
        assert_eq!(fault(paths.alloc(NodeId(24))), OpFault::OnlyWeaponSet);
    }

    const IMPORT_31: &str =
        r#"<Overrides><VariantOverride nodeId="30" effectId="31"/></Overrides>"#;

    #[test]
    fn path_steps_from_an_imported_choice() {
        let tree = tree();
        let b = build("1,30", IMPORT_31);
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(33)), Some(ids(&[33, 32])));
        let ops = paths.alloc(NodeId(33)).unwrap();
        assert_eq!(applied(b, &ops, &tree), [1, 30, 31, 32, 33]);
        let unimported = build("1,30", "");
        let paths =
            Paths::new(&unimported, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(33)), Some(ids(&[33, 32, 31])));
    }

    #[test]
    fn path_starts_from_the_class_start_an_allocated_option_grants() {
        let tree = tree();
        let b = build("1,30", IMPORT_31);
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(42)), Some(ids(&[42, 41])));
        let ops = paths.alloc(NodeId(42)).unwrap();
        assert_eq!(ops, [41, 42].map(|id| Op::Alloc(NodeId(id))));
        assert_eq!(applied(b, &ops, &tree), [1, 30, 31, 41, 42]);
        let ungranted = build("1,30", "");
        let paths =
            Paths::new(&ungranted, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(fault(paths.alloc(NodeId(41))), OpFault::NoPath);
    }

    /// [`tree`] with 33 linked to 41, so the first pass reaches the granted start's nodes too.
    fn tree_with_33_by_41() -> Tree {
        let mut tree = tree();
        tree.nodes.get_mut(&NodeId(33)).unwrap().linked = ids(&[32, 41]).into();
        tree.nodes.get_mut(&NodeId(41)).unwrap().linked = ids(&[40, 42, 33]).into();
        tree
    }

    #[test]
    fn path_from_a_granted_class_start_replaces_a_longer_path_from_the_tree() {
        let tree = tree_with_33_by_41();
        let b = build("1,30", IMPORT_31);
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(41)), Some(ids(&[41])));
        assert_eq!(paths.path(NodeId(42)), Some(ids(&[42, 41])));
        assert_eq!(paths.distance(NodeId(42)), Some(2));
        assert_eq!(paths.visits[&NodeId(42)].root, NodeId(40));
        assert_eq!(paths.path(NodeId(33)), Some(ids(&[33, 32])));
        let ops = paths.alloc(NodeId(42)).unwrap();
        assert_eq!(ops, [41, 42].map(|id| Op::Alloc(NodeId(id))));
        let ungranted = build("1,30", "");
        let paths =
            Paths::new(&ungranted, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.path(NodeId(42)), Some(ids(&[42, 41, 33, 32, 31])));
    }

    #[test]
    fn path_from_a_granted_class_start_wins_a_tie_with_a_weapon_set_root() {
        let tree = tree_with_33_by_41();
        let set = format!(r#"{IMPORT_31}<WeaponSet1 nodes="32,33"/>"#);
        let b = build("1,30,32,33", &set);
        let paths = Paths::new(&b, &tree, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.visits[&NodeId(41)].root, NodeId(40));
        assert_eq!(paths.alloc(NodeId(41)).unwrap(), [Op::Alloc(NodeId(41))]);
        let mut ungranting = tree;
        ungranting
            .nodes
            .get_mut(&NodeId(31))
            .unwrap()
            .alternate_starts = Box::default();
        let paths = Paths::new(&b, &ungranting, NO_JEWELS, &mut RequestBudget::default()).unwrap();
        assert_eq!(paths.visits[&NodeId(41)].root, NodeId(33));
        assert_eq!(fault(paths.alloc(NodeId(41))), OpFault::WeaponSetBranch);
    }

    #[test]
    fn dealloc_keeps_what_a_granted_class_start_connects() {
        let tree = tree();
        let budget = &mut RequestBudget::default();
        let b = build("1,30,41,42", IMPORT_31);
        let ops = dealloc(&b, &tree, NodeId(41), NO_JEWELS, budget).unwrap();
        assert_eq!(ops, [42, 41].map(|id| Op::Dealloc(NodeId(id))));
        let mut single = b.clone();
        let refused = single.apply(&Op::Dealloc(NodeId(41)), &tree, budget);
        assert_eq!(fault(refused), OpFault::HasDependents);
        let ops = dealloc(&b, &tree, NodeId(42), NO_JEWELS, budget).unwrap();
        assert_eq!(applied(b, &ops, &tree), [1, 30, 31, 41]);
    }

    #[test]
    fn dealloc_of_a_parent_refuses_to_take_its_imported_choice() {
        let tree = tree();
        let budget = &mut RequestBudget::default();
        let b = build("1,30", IMPORT_31);
        assert_eq!(
            fault(dealloc(&b, &tree, NodeId(30), NO_JEWELS, budget)),
            OpFault::NotAllocatable
        );
        let ops = dealloc(&build("1,30", ""), &tree, NodeId(30), NO_JEWELS, budget).unwrap();
        assert_eq!(ops, [Op::Dealloc(NodeId(30))]);
    }

    #[test]
    fn set_variant_keeps_the_nodes_an_imported_choice_connects() {
        let tree = tree();
        let b = build("1,30,32", IMPORT_31);
        let ops = set_variant(
            &b,
            &tree,
            NodeId(20),
            EffectId(200),
            NO_JEWELS,
            &mut RequestBudget::default(),
        );
        let switch = Op::SetVariant {
            node: NodeId(20),
            effect: EffectId(200),
        };
        assert_eq!(ops.unwrap(), [switch]);
    }

    #[test]
    fn dealloc_removes_the_nodes_cut_off_farthest_first() {
        let tree = tree();
        let b = build("1,2,4,5,6,8", "");
        let ops = dealloc(
            &b,
            &tree,
            NodeId(4),
            NO_JEWELS,
            &mut RequestBudget::default(),
        )
        .unwrap();
        assert_eq!(ops, [8, 6, 5, 4].map(|id| Op::Dealloc(NodeId(id))));
        assert_eq!(applied(b, &ops, &tree), [1, 2]);
    }

    #[test]
    fn dealloc_keeps_nodes_with_another_route() {
        let tree = tree();
        let b = build("1,2,3,4,5", "");
        let ops = dealloc(
            &b,
            &tree,
            NodeId(2),
            NO_JEWELS,
            &mut RequestBudget::default(),
        )
        .unwrap();
        assert_eq!(ops, [Op::Dealloc(NodeId(2))]);
    }

    #[test]
    fn dealloc_removes_the_nodes_it_unlocks_and_those_cut_off_with_them() {
        let tree = tree();
        let b = build("1,2,3,4,5,6,8", "");
        let ops = dealloc(
            &b,
            &tree,
            NodeId(2),
            NO_JEWELS,
            &mut RequestBudget::default(),
        )
        .unwrap();
        assert_eq!(applied(b, &ops, &tree), [1, 3, 4, 5]);
        assert_eq!(ops.last(), Some(&Op::Dealloc(NodeId(2))));
    }

    #[test]
    fn dealloc_of_a_variant_node_removes_its_requirement_nodes_first() {
        let tree = tree();
        let b = build("1,20,21,22", CHOICE_200);
        let ops = dealloc(
            &b,
            &tree,
            NodeId(20),
            NO_JEWELS,
            &mut RequestBudget::default(),
        )
        .unwrap();
        assert_eq!(ops, [22, 21, 20].map(|id| Op::Dealloc(NodeId(id))));
        assert_eq!(applied(b, &ops, &tree), [1]);
    }

    #[test]
    fn dealloc_refuses_a_node_it_cannot_remove() {
        let tree = tree();
        let budget = &mut RequestBudget::default();
        let b = build("1,3", "");
        assert_eq!(
            fault(dealloc(&b, &tree, NodeId(99), NO_JEWELS, budget)),
            OpFault::UnknownNode
        );
        assert_eq!(
            fault(dealloc(&b, &tree, NodeId(1), NO_JEWELS, budget)),
            OpFault::NotAllocatable
        );
        assert_eq!(
            fault(dealloc(&b, &tree, NodeId(2), NO_JEWELS, budget)),
            OpFault::NotAllocated
        );
        let fixed = build("1,3,7", "");
        assert_eq!(
            fault(dealloc(&fixed, &tree, NodeId(3), NO_JEWELS, budget)),
            OpFault::NotAllocatable
        );
    }

    #[test]
    fn set_variant_removes_the_nodes_the_old_variant_kept_then_switches() {
        let tree = tree();
        let budget = &mut RequestBudget::default();
        let b = build("1,20,21,22", CHOICE_200);
        let ops = set_variant(&b, &tree, NodeId(20), EffectId(100), NO_JEWELS, budget).unwrap();
        let switch = Op::SetVariant {
            node: NodeId(20),
            effect: EffectId(100),
        };
        assert_eq!(
            ops,
            [Op::Dealloc(NodeId(22)), Op::Dealloc(NodeId(21)), switch]
        );
        assert_eq!(applied(b, &ops, &tree), [1, 20]);
        let unknown = set_variant(
            &build("1", ""),
            &tree,
            NodeId(20),
            EffectId(300),
            NO_JEWELS,
            budget,
        );
        assert_eq!(fault(unknown), OpFault::UnknownVariant);
    }

    #[test]
    fn pathing_charges_the_budget_in_stage_build_pathing() {
        use tc_core::budget::{BudgetExceeded, BudgetLimits};

        let tree = tree();
        let b = build("1,2,4,5", "");
        let limits = BudgetLimits::default().with(Counter::Iterations, 1);
        let mut budget = RequestBudget::new(limits);
        let err = dealloc(&b, &tree, NodeId(4), NO_JEWELS, &mut budget).unwrap_err();
        let BuildError::BudgetExceeded(BudgetExceeded { stage, .. }) = err else {
            panic!("{err:?}");
        };
        assert_eq!(stage, STAGE);
        assert_eq!(budget.stage(), RequestBudget::default().stage());
    }
}
