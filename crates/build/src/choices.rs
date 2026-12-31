//! Multiple-choice options a saved tree encodes as a variant override on their parent.

// Behaviour reference: src/Classes/PassiveSpec.lua Load § importChoice (lines 224-253)
// @ 60e8e7c4

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::mem::size_of;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, Counter, reserve_btree_entry};
use tc_data::GameData;

use crate::{EffectId, NodeId, PassiveSpec, Tree, VariantOverride};

pub(crate) trait ChoiceTree {
    fn is_option(&self, node: NodeId) -> bool;

    fn choice_links(
        &self,
        node: NodeId,
        effect: EffectId,
    ) -> Option<impl ExactSizeIterator<Item = NodeId> + Clone>;
}

impl ChoiceTree for GameData {
    fn is_option(&self, node: NodeId) -> bool {
        self.node(tc_data::NodeId::new(node.0))
            .is_some_and(|node| node.multiple_choice_option)
    }

    fn choice_links(
        &self,
        node: NodeId,
        effect: EffectId,
    ) -> Option<impl ExactSizeIterator<Item = NodeId> + Clone> {
        let parent = self.node(tc_data::NodeId::new(node.0))?;
        let switches = parent.variant(tc_data::EffectId::new(effect.0)).is_some();
        (parent.multiple_choice && !switches)
            .then(|| parent.linked.iter().map(|id| NodeId(id.get())))
    }
}

impl ChoiceTree for Tree {
    fn is_option(&self, node: NodeId) -> bool {
        self.node(node).is_ok_and(|node| node.option)
    }

    fn choice_links(
        &self,
        node: NodeId,
        effect: EffectId,
    ) -> Option<impl ExactSizeIterator<Item = NodeId> + Clone> {
        let parent = self.node(node).ok()?;
        (parent.multiple_choice && !parent.variants.contains(&effect))
            .then(|| parent.linked.iter().copied())
    }
}

impl PassiveSpec {
    /// The option nodes the load allocates after the saved nodes, in order, for the variant
    /// overrides that name no variant of their node: an override whose node is an allocated
    /// multiple-choice parent and whose effect is one of the parent's linked options imports that
    /// option, unless an option of the parent is already allocated.
    ///
    /// # Errors
    ///
    /// [`BudgetExceeded`] when `budget` runs out.
    pub fn imported_choices(
        &self,
        data: &GameData,
        budget: &mut RequestBudget,
    ) -> Result<Vec<NodeId>, BudgetExceeded> {
        imported(self, data, budget)
    }

    pub(crate) fn as_loaded(
        &self,
        tree: &Tree,
        budget: &mut RequestBudget,
    ) -> Result<Cow<'_, Self>, BudgetExceeded> {
        let imported = imported(self, tree, budget)?;
        let switches = |o: &VariantOverride| {
            tree.node(o.node)
                .is_ok_and(|node| node.variants.contains(&o.effect))
        };
        if imported.is_empty() && self.variant_overrides.iter().all(switches) {
            return Ok(Cow::Borrowed(self));
        }
        budget.reserve_bytes(
            size_of_val(self.nodes.as_slice())
                .saturating_add(size_of_val(imported.as_slice()))
                .saturating_add(size_of_val(self.variant_overrides.as_slice())),
        )?;
        let mut loaded = self.clone();
        loaded.nodes.extend(imported);
        loaded.variant_overrides.retain(switches);
        Ok(Cow::Owned(loaded))
    }
}

fn imported(
    spec: &PassiveSpec,
    tree: &impl ChoiceTree,
    budget: &mut RequestBudget,
) -> Result<Vec<NodeId>, BudgetExceeded> {
    budget.charge_iter(Counter::Iterations, spec.nodes.len())?;
    for _ in &spec.nodes {
        reserve_btree_entry::<NodeId, ()>(budget)?;
    }
    let mut allocated: BTreeSet<NodeId> = spec.nodes.iter().copied().collect();
    let mut imported = Vec::new();
    budget.charge_iter(Counter::Iterations, spec.variant_overrides.len())?;
    for &VariantOverride { node, effect } in &spec.variant_overrides {
        let choice = NodeId(effect.0);
        let Some(mut linked) = tree.choice_links(node, effect).filter(|linked| {
            tree.is_option(choice)
                && allocated.contains(&node)
                && linked.clone().any(|id| id == choice)
        }) else {
            continue;
        };
        budget.charge_iter(Counter::Iterations, linked.len())?;
        let chosen = linked.any(|id| tree.is_option(id) && allocated.contains(&id));
        if !chosen {
            reserve_btree_entry::<NodeId, ()>(budget)?;
            budget.reserve_bytes(size_of::<NodeId>())?;
            allocated.insert(choice);
            imported.push(choice);
        }
    }
    Ok(imported)
}
