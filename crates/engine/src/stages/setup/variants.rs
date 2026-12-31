//! Multiple-choice variant nodes: the variant each takes, and the nodes the load deallocates
//! because the variant they require is not chosen (design note 0006 §4).

// Behaviour reference: src/Classes/PassiveSpec.lua Load (lines 224-239), ImportFromNodeList
// (lines 452-466), RestoreVariantsFromAllocations (lines 496-514), DeallocSingleNode (lines
// 1149-1161), BuildAllDependsAndPaths (lines 1611-1615), SwitchVariantNode (lines 3038-3057)
// @ 868135ae

use std::collections::BTreeMap;
use std::mem::size_of;

use tc_build::{EffectId as SavedEffect, NodeId as SavedNode, PassiveSpec, VariantOverride};
use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_data::{EffectId, GameData, Node, NodeId, VariantRequirement};

use super::prune::Allocated;
use super::resolve::AllocatedNode;
use crate::CalcError;

/// The variant chosen for each multiple-choice variant node.
#[derive(Clone, Debug)]
pub(super) struct Variants {
    chosen: BTreeMap<NodeId, EffectId>,
}

impl Variants {
    /// The variants the spec gives its nodes: the last valid override of each node, then, for
    /// an allocated node with none, the variant its allocated requirement nodes agree on.
    /// `nodes` is the start nodes and the saved nodes, before any prune.
    pub(super) fn choose(
        spec: &PassiveSpec,
        data: &GameData,
        nodes: &[&AllocatedNode<'_>],
        budget: &mut RequestBudget,
    ) -> Result<Self, CalcError> {
        let overrides = &spec.variant_overrides;
        let count = overrides.len().saturating_add(nodes.len());
        budget.charge_iter(Counter::Iterations, count)?;
        let entry = size_of::<(NodeId, Option<EffectId>)>() + size_of::<(NodeId, &Node)>();
        budget.reserve_bytes(count.saturating_mul(entry))?;
        let valid = |node: NodeId, effect: EffectId| {
            data.node(node)
                .and_then(|node| node.variant(effect))
                .is_some()
        };
        let mut chosen = BTreeMap::new();
        for &VariantOverride {
            node: SavedNode(node),
            effect: SavedEffect(effect),
        } in overrides
        {
            let (node, effect) = (NodeId::new(node), EffectId::new(effect));
            if valid(node, effect) {
                chosen.insert(node, effect);
            }
        }
        let allocated: BTreeMap<NodeId, &Node> = nodes
            .iter()
            .map(|allocated| (allocated.node.id, allocated.node))
            .collect();
        let mut votes: BTreeMap<NodeId, Option<EffectId>> = BTreeMap::new();
        for node in allocated.values() {
            let Some(VariantRequirement {
                node: parent,
                effect: Some(effect),
            }) = node.variant_requirement
            else {
                continue;
            };
            if allocated.contains_key(&parent) && !chosen.contains_key(&parent) {
                votes
                    .entry(parent)
                    .and_modify(|vote| {
                        if *vote != Some(effect) {
                            *vote = None;
                        }
                    })
                    .or_insert(Some(effect));
            }
        }
        for (parent, vote) in votes {
            if let Some(effect) = vote
                && valid(parent, effect)
            {
                chosen.insert(parent, effect);
            }
        }
        Ok(Self { chosen })
    }

    /// Gives `allocated` the stats of its node's chosen variant, sourced with the node's id; a
    /// node with no chosen variant keeps its stats.
    pub(super) fn apply(&self, allocated: &mut AllocatedNode<'_>) {
        let node = allocated.node;
        let Some(option) = self
            .chosen
            .get(&node.id)
            .and_then(|&effect| node.variant(effect))
        else {
            return;
        };
        allocated.stats = &option.stats;
        allocated.mods = std::borrow::Cow::Borrowed(&option.mods);
        allocated.source = node.id;
        allocated.keystone_mod = None;
    }

    /// Deallocates, visiting `order`, each node of `graph` whose variant requirement is not met
    /// by the graph of that moment, and returns them in that order.
    pub(super) fn deallocate_unmet(
        &mut self,
        order: &[u32],
        nodes: &BTreeMap<u32, &AllocatedNode<'_>>,
        graph: &mut BTreeMap<u32, Allocated<'_>>,
    ) -> Vec<u32> {
        let mut unmet = Vec::new();
        for &id in order {
            let Some(requirement) = nodes
                .get(&id)
                .and_then(|allocated| allocated.node.variant_requirement)
            else {
                continue;
            };
            let parent = requirement.node;
            let parent_allocated = graph.contains_key(&parent.get());
            if graph.contains_key(&id)
                && !requirement.is_met(parent_allocated, self.chosen.get(&parent).copied())
            {
                graph.remove(&id);
                self.forget(NodeId::new(id));
                unmet.push(id);
            }
        }
        unmet
    }

    /// Drops the choice of a deallocated node, as deallocating a variant node resets it.
    pub(super) fn forget(&mut self, node: NodeId) {
        self.chosen.remove(&node);
    }

    /// The chosen variants, by node.
    pub(super) fn into_chosen(self) -> BTreeMap<NodeId, EffectId> {
        self.chosen
    }
}
