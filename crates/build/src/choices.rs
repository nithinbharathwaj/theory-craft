//! Multiple-choice options a saved tree encodes as a variant override on their parent.

// Behaviour reference: src/Classes/PassiveSpec.lua Load § importChoice (lines 224-253)
// @ 60e8e7c4

use std::collections::BTreeSet;
use std::mem::size_of;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, Counter, reserve_btree_entry};
use tc_data::GameData;

use crate::{NodeId, PassiveSpec, VariantOverride};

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
        budget.charge_iter(Counter::Iterations, self.nodes.len())?;
        for _ in &self.nodes {
            reserve_btree_entry::<NodeId, ()>(budget)?;
        }
        let mut allocated: BTreeSet<NodeId> = self.nodes.iter().copied().collect();
        let mut imported = Vec::new();
        budget.charge_iter(Counter::Iterations, self.variant_overrides.len())?;
        for &VariantOverride { node, effect } in &self.variant_overrides {
            let parent = data.node(tc_data::NodeId::new(node.0));
            let switches =
                parent.and_then(|parent| parent.variant(tc_data::EffectId::new(effect.0)));
            let choice = NodeId(effect.0);
            let Some(parent) = parent.filter(|parent| {
                switches.is_none()
                    && parent.multiple_choice
                    && is_option(data, choice)
                    && allocated.contains(&node)
                    && parent.linked.iter().any(|&id| id.get() == choice.0)
            }) else {
                continue;
            };
            budget.charge_iter(Counter::Iterations, parent.linked.len())?;
            let chosen = parent
                .linked
                .iter()
                .map(|id| NodeId(id.get()))
                .any(|id| is_option(data, id) && allocated.contains(&id));
            if !chosen {
                reserve_btree_entry::<NodeId, ()>(budget)?;
                budget.reserve_bytes(size_of::<NodeId>())?;
                allocated.insert(choice);
                imported.push(choice);
            }
        }
        Ok(imported)
    }
}

/// Whether the tree's node `id` is an option of a multiple-choice node.
fn is_option(data: &GameData, id: NodeId) -> bool {
    data.node(tc_data::NodeId::new(id.0))
        .is_some_and(|node| node.multiple_choice_option)
}
