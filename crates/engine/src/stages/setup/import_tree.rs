//! Allocating an imported node list on a fresh spec (design note 0037 §4).

// Behaviour reference: src/Classes/PassiveSpec.lua ImportFromNodeList (lines 445-510),
// src/Modules/BuildExportPoE2.lua ImportTree (lines 460-484) @ 60e8e7c4

use std::collections::BTreeMap;

use tc_build::PassiveSpec;
use tc_core::RequestBudget;
use tc_data::{EffectId, GameData, NodeId};

use super::resolve::{AllocatedNode, IMPORT_REBUILDS, ResolvedTree, class_and_ascendancy};
use crate::CalcError;

/// The tree an imported node list leaves allocated.
#[derive(Clone, Debug)]
pub struct ImportedTree<'d> {
    allocated: Box<[AllocatedNode<'d>]>,
    pruned: Box<[u32]>,
    variants: BTreeMap<NodeId, EffectId>,
    unsupported: Box<[&'static str]>,
}

impl<'d> ImportedTree<'d> {
    /// The allocated nodes, start nodes included, in the order `initEnv` merges them: `pairs`
    /// over its copy of the spec's node table. The order depends on the imported node order.
    /// PoB's `Save` writes the allocated ids sorted ascending instead, without the granted free
    /// nodes.
    #[must_use]
    pub fn allocated(&self) -> &[AllocatedNode<'d>] {
        &self.allocated
    }

    /// The imported nodes the import deallocates, in the order PoB deallocates them.
    #[must_use]
    pub fn pruned(&self) -> &[u32] {
        &self.pruned
    }

    /// The variant each multiple-choice variant node has after the import.
    #[must_use]
    pub fn variants(&self) -> &BTreeMap<NodeId, EffectId> {
        &self.variants
    }

    /// The prune rules the import needed that the engine does not model, as for
    /// [`Setup::unsupported`](super::Setup::unsupported).
    #[must_use]
    pub fn unsupported(&self) -> &[&'static str] {
        &self.unsupported
    }
}

/// Allocates `spec`'s nodes on a fresh spec of `data`'s tree as PoB imports a node list, with
/// one rebuild pass, charging `budget`.
///
/// `spec.nodes` must be in file order, first occurrence, since the table's layout and so the
/// allocation order depend on it. The spec must have no variant or attribute overrides: PoB's
/// import passes none.
///
/// # Errors
///
/// [`CalcError::InvalidBuild`] when the data has no tree for the spec or lacks its class or
/// ascendancy; [`CalcError::BudgetExceeded`].
pub fn import_tree<'d>(
    data: &'d GameData,
    spec: &PassiveSpec,
    budget: &mut RequestBudget,
) -> Result<ImportedTree<'d>, CalcError> {
    debug_assert!(
        spec.variant_overrides.is_empty() && spec.attribute_overrides.is_empty(),
        "an imported spec has no overrides"
    );
    let classes = class_and_ascendancy(spec, data)?;
    let tree = ResolvedTree::new(spec, data, classes, IMPORT_REBUILDS, budget)?;
    Ok(ImportedTree {
        allocated: tree.allocated,
        pruned: tree.load.pruned.into(),
        variants: tree.variants.into_chosen(),
        unsupported: tree.load.unsupported.into(),
    })
}
