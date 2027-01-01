//! Tree pathing for the tree screen (design note 0019 §6): the ops of an edit, in `l6-ops.v1`
//! form, and the path a hovered node would allocate.

use std::collections::BTreeSet;

use tc_build::pathing::{Paths, dealloc, set_variant};
use tc_build::{Build, BuildError, EffectId, NodeId, Op, OpFault, Tree};
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;

use crate::{BuildInput, Error, read_build};

const JEWEL_SOCKETS: &BTreeSet<NodeId> = &BTreeSet::new();

/// A tree edit the tree screen asks for; node and effect ids are the passive tree's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeEdit {
    /// Allocates the node along its path.
    Alloc(u32),
    /// Deallocates the node and every node that goes with it.
    Dealloc(u32),
    /// Gives the variant node the variant.
    SetVariant {
        /// The variant node.
        node: u32,
        /// The variant.
        effect: u32,
    },
}

/// The ops that make `edit` to the build `input`, as `{"ops":[…]}` in `l6-ops.v1` form, within
/// `budget`. The build is not changed: the caller applies the ops in order (design note 0019 §6).
///
/// # Errors
///
/// [`Error::Build`] when the build is rejected, the edit is refused, or the budget runs out.
pub fn edit_json(
    data: &GameData,
    mods: &dyn ModSource,
    tree: &Tree,
    input: BuildInput<'_>,
    edit: TreeEdit,
    budget: &mut RequestBudget,
) -> Result<String, Error> {
    let build = read_with_items(input, data, mods, budget)?;
    let ops = match edit {
        TreeEdit::Alloc(node) => {
            Paths::new(&build, tree, JEWEL_SOCKETS, budget)?.alloc(NodeId(node))
        }
        TreeEdit::Dealloc(node) => dealloc(&build, tree, NodeId(node), JEWEL_SOCKETS, budget),
        TreeEdit::SetVariant { node, effect } => set_variant(
            &build,
            tree,
            NodeId(node),
            EffectId(effect),
            JEWEL_SOCKETS,
            budget,
        ),
    }?;
    let ops = ops
        .iter()
        .map(op_json)
        .collect::<Option<Vec<String>>>()
        .ok_or(BuildError::InvalidOp(OpFault::Unmodelled))?;
    Ok(format!("{{\"ops\":[{}]}}", ops.join(",")))
}

/// The nodes allocating `node` on the build `input` would allocate, `node` first, as
/// `{"path":[…]}`; `[]` when it is already allocated, `{"path":null}` when no path reaches it.
///
/// # Errors
///
/// [`Error::Build`] when the build is rejected, its allocation is one pathing does not model, or
/// the budget runs out.
pub fn path_json(
    data: &GameData,
    mods: &dyn ModSource,
    tree: &Tree,
    input: BuildInput<'_>,
    node: u32,
    budget: &mut RequestBudget,
) -> Result<String, Error> {
    let build = read_with_items(input, data, mods, budget)?;
    let path = Paths::new(&build, tree, JEWEL_SOCKETS, budget)?.path(NodeId(node));
    let path = path.map_or_else(
        || "null".to_owned(),
        |path| {
            let ids: Vec<String> = path.iter().map(|id| id.0.to_string()).collect();
            format!("[{}]", ids.join(","))
        },
    );
    Ok(format!("{{\"path\":{path}}}"))
}

fn read_with_items(
    input: BuildInput<'_>,
    data: &GameData,
    mods: &dyn ModSource,
    budget: &mut RequestBudget,
) -> Result<Build, Error> {
    let mut build = read_build(input, budget)?;
    build.read_items(data, mods, budget).map_err(Error::Build)?;
    Ok(build)
}

fn op_json(op: &Op) -> Option<String> {
    match op {
        Op::Alloc(node) => Some(format!("{{\"op\":\"alloc\",\"node_id\":{}}}", node.0)),
        Op::Dealloc(node) => Some(format!("{{\"op\":\"dealloc\",\"node_id\":{}}}", node.0)),
        Op::SetVariant { node, effect } => Some(format!(
            "{{\"op\":\"set_variant\",\"node_id\":{},\"effect_id\":{}}}",
            node.0, effect.0
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn op_json_writes_the_l6_ops_form() {
        assert_eq!(
            op_json(&Op::Alloc(NodeId(4))).unwrap(),
            r#"{"op":"alloc","node_id":4}"#
        );
        assert_eq!(
            op_json(&Op::Dealloc(NodeId(5))).unwrap(),
            r#"{"op":"dealloc","node_id":5}"#
        );
        let switch = Op::SetVariant {
            node: NodeId(635),
            effect: EffectId(20051),
        };
        assert_eq!(
            op_json(&switch).unwrap(),
            r#"{"op":"set_variant","node_id":635,"effect_id":20051}"#
        );
    }

    #[test]
    fn op_json_writes_no_op_but_a_tree_edit() {
        assert_eq!(op_json(&Op::AddMod("+1 to Strength".to_owned())), None);
    }
}
