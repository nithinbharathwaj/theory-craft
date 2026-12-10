//! The prune at the end of `BuildAllDependsAndPaths`: allocated nodes with no path to a start node
//! are deallocated (design note 0003 §4).

// Behaviour reference: src/Classes/PassiveSpec.lua PassiveSpecClass:BuildAllDependsAndPaths
// (lines 1868-2036), FindStartFromNode (lines 1109-1139), CanPathThroughAllocMode (lines
// 897-901), DeallocSingleNode (lines 1052-1060) @ 0ed218c5

use std::collections::{BTreeMap, BTreeSet};

use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_data::NodeId;

use crate::CalcError;

/// An allocated node, as the prune sees it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Allocated<'d> {
    /// A class or ascendancy start node.
    pub(super) start: bool,
    /// The node belongs to an ascendancy.
    pub(super) ascendancy: bool,
    /// Its `allocMode`: 0, or the weapon set it is allocated for.
    pub(super) mode: u8,
    /// The nodes it is linked to, in PoB's order.
    pub(super) linked: &'d [NodeId],
}

/// `CanPathThroughAllocMode`: a node allocated for both weapon sets is passable by any node, a
/// weapon set's node only by nodes of the same set.
fn can_path(mode: u8, other: &Allocated<'_>) -> bool {
    other.mode == 0 || (mode > 0 && other.mode == mode)
}

/// One prune over the allocated nodes, visited in `order`, PoB's `pairs(self.allocNodes)`.
///
/// A node finds a start node through a linked allocated node it can path through, which is a
/// start node or finds one in turn; a search through an ascendancy node does not count a path that
/// leaves the ascendancy. A node that finds none is deallocated with the nodes its failed searches
/// visited, which depend on it. Removes the pruned nodes from `allocated` and gives them in the
/// order PoB deallocates them.
///
/// # Errors
///
/// [`CalcError::BudgetExceeded`]: one iteration per link a node or a search looks at.
pub(super) fn prune(
    order: &[u32],
    allocated: &mut BTreeMap<u32, Allocated<'_>>,
    budget: &mut RequestBudget,
) -> Result<Vec<u32>, CalcError> {
    let mut pruned = Vec::new();
    for &id in order {
        let Some(&node) = allocated.get(&id) else {
            continue;
        };
        budget.charge_iter(Counter::Iterations, node.linked.len())?;
        let mut depends = vec![id];
        let mut found = node.start;
        for other in node.linked.iter().map(|other| other.get()) {
            let Some(next) = allocated.get(&other) else {
                continue;
            };
            if !can_path(node.mode, next) || depends.contains(&other) {
                continue;
            }
            if next.start {
                found = true;
                continue;
            }
            let mut search = Search::new(allocated, node.mode, id);
            if search.find(other, budget)? {
                found = true;
            } else {
                depends.extend(search.visited.into_iter().skip(1));
            }
        }
        if !found {
            for depend in depends {
                if allocated.remove(&depend).is_some() {
                    pruned.push(depend);
                }
            }
        }
    }
    Ok(pruned)
}

/// One `FindStartFromNode` search, which may not pass through the node it starts for.
struct Search<'a, 'd> {
    allocated: &'a BTreeMap<u32, Allocated<'d>>,
    mode: u8,
    /// The visited nodes in visiting order, the blocked node first.
    visited: Vec<u32>,
    seen: BTreeSet<u32>,
}

/// A node whose links the search is going through.
struct Frame {
    id: u32,
    next: usize,
    start: usize,
}

impl<'a, 'd> Search<'a, 'd> {
    fn new(allocated: &'a BTreeMap<u32, Allocated<'d>>, mode: u8, blocked: u32) -> Self {
        Self {
            allocated,
            mode,
            visited: vec![blocked],
            seen: BTreeSet::from([blocked]),
        }
    }

    fn visit(&mut self, id: u32) {
        self.visited.push(id);
        self.seen.insert(id);
    }

    /// Un-visits the nodes visited since `start`, as PoB does for a path out of an ascendancy.
    fn unvisit_from(&mut self, start: usize) {
        for id in self.visited.drain(start..) {
            self.seen.remove(&id);
        }
    }

    /// Whether a start node is reachable from `root`, depth first in link order.
    fn find(&mut self, root: u32, budget: &mut RequestBudget) -> Result<bool, CalcError> {
        self.visit(root);
        let mut stack = vec![Frame {
            id: root,
            next: 0,
            start: 0,
        }];
        let mut returned = None;
        while let Some(frame) = stack.last_mut() {
            let Some(&node) = self.allocated.get(&frame.id) else {
                return Err(CalcError::LuaTable(tc_core::Error::TableInvariant));
            };
            let reached = match returned.take() {
                Some(true) => Some(frame.next.checked_sub(1)),
                _ => None,
            };
            if let Some(index) = reached {
                let child = index
                    .and_then(|index| node.linked.get(index))
                    .and_then(|child| self.allocated.get(&child.get()));
                if node.ascendancy && child.is_some_and(|child| !child.ascendancy) {
                    let start = frame.start;
                    self.unvisit_from(start);
                } else {
                    stack.pop();
                    returned = Some(true);
                    continue;
                }
            }
            let Some(other) = node.linked.get(frame.next).map(|other| other.get()) else {
                stack.pop();
                returned = Some(false);
                continue;
            };
            frame.next = frame.next.saturating_add(1);
            budget.charge_iter(Counter::Iterations, 1)?;
            let Some(next) = self.allocated.get(&other) else {
                continue;
            };
            if !can_path(self.mode, next) {
                continue;
            }
            frame.start = self.visited.len();
            if next.start {
                if !(node.ascendancy && !next.ascendancy) {
                    stack.pop();
                    returned = Some(true);
                }
            } else if !self.seen.contains(&other) {
                self.visit(other);
                stack.push(Frame {
                    id: other,
                    next: 0,
                    start: 0,
                });
            }
        }
        Ok(returned == Some(true))
    }
}

#[cfg(test)]
mod tests {
    use tc_core::budget::BudgetLimits;

    use super::*;

    /// A node: its id, whether it is a start, whether it is an ascendancy node, its mode and links.
    type Spec = (u32, bool, bool, u8, &'static [u32]);

    fn run(nodes: &[Spec], order: &[u32], limits: BudgetLimits) -> Result<Vec<u32>, CalcError> {
        let mut allocated: BTreeMap<u32, Allocated<'static>> = nodes
            .iter()
            .map(|&(id, start, ascendancy, mode, links)| {
                let linked: Vec<NodeId> = links.iter().map(|&link| NodeId::new(link)).collect();
                let node = Allocated {
                    start,
                    ascendancy,
                    mode,
                    linked: Vec::leak(linked),
                };
                (id, node)
            })
            .collect();
        prune(order, &mut allocated, &mut RequestBudget::new(limits))
    }

    fn pruned(nodes: &[Spec], order: &[u32]) -> Vec<u32> {
        run(nodes, order, BudgetLimits::default()).unwrap()
    }

    #[test]
    fn prune_keeps_connected_nodes_and_drops_each_unconnected_one_with_its_dependents() {
        // 1 is the start; 2-3 hang off it; 4-5-6 is a chain no allocated node connects.
        let nodes: [Spec; 6] = [
            (1, true, false, 0, &[2, 9]),
            (2, false, false, 0, &[1, 3]),
            (3, false, false, 0, &[2]),
            (4, false, false, 0, &[5, 9]),
            (5, false, false, 0, &[4, 6]),
            (6, false, false, 0, &[5]),
        ];
        assert_eq!(pruned(&nodes, &[3, 5, 1, 2, 4, 6]), [5, 4, 6]);
        assert_eq!(pruned(&nodes, &[1, 2, 3]), Vec::<u32>::new());
    }

    #[test]
    fn prune_lets_a_weapon_set_node_path_only_through_its_own_set_or_both() {
        // 1 is the start; 2 is for set 1; 3 for set 2 hangs off 2; 4 for set 1 hangs off 2; 5 for
        // both sets hangs off 2; 6 for set 2 hangs off 1.
        let nodes: [Spec; 6] = [
            (1, true, false, 0, &[2, 6]),
            (2, false, false, 1, &[1, 3, 4, 5]),
            (3, false, false, 2, &[2]),
            (4, false, false, 1, &[2]),
            (5, false, false, 0, &[2]),
            (6, false, false, 2, &[1]),
        ];
        assert_eq!(pruned(&nodes, &[1, 2, 3, 4, 5, 6]), [3, 5]);
    }

    #[test]
    fn prune_does_not_count_a_search_that_leaves_an_ascendancy() {
        // 1 is the class start and 2 a main tree node next to it; 3 and 4 are ascendancy nodes.
        // 3 reaches the start through 2 directly, but 4 only through 3 and then out of the
        // ascendancy, so 4 is pruned with 3, which its search visited.
        let nodes: [Spec; 4] = [
            (1, true, false, 0, &[2]),
            (2, false, false, 0, &[1, 3]),
            (3, false, true, 0, &[2, 4]),
            (4, false, true, 0, &[3]),
        ];
        assert_eq!(pruned(&nodes, &[2, 3, 4]), [4, 3]);
    }

    #[test]
    fn prune_charges_an_iteration_per_link_it_looks_at() {
        let nodes: [Spec; 3] = [
            (1, true, false, 0, &[2]),
            (2, false, false, 0, &[1, 3]),
            (3, false, false, 0, &[2]),
        ];
        let limits = |n| BudgetLimits::default().with(Counter::Iterations, n);
        assert!(run(&nodes, &[3], limits(2)).is_ok());
        let err = run(&nodes, &[3], limits(1)).unwrap_err();
        assert!(matches!(err, CalcError::BudgetExceeded(_)), "{err:?}");
    }
}
