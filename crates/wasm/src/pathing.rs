//! Tree pathing for the tree screen (design note 0019 §6): the ops of an edit, in `l6-ops.v1`
//! form, and the path a hovered node would allocate.

use std::collections::BTreeSet;

use tc_build::pathing::{Paths, dealloc, set_ascendancy, set_variant};
use tc_build::{
    AscendancyId, Build, BuildError, EffectId, NodeId, Op, OpFault, Tree, write_passive_spec,
};
use tc_core::RequestBudget;

use crate::{BuildInput, Error, read_build};

const JEWEL_SOCKETS: &BTreeSet<NodeId> = &BTreeSet::new();

/// A tree edit the tree screen asks for; node and effect ids are the passive tree's.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// Gives the class the ascendancy of that internal id, or none.
    SetAscendancy(Option<String>),
}

/// The ops that make `edit` to the build `input`, as `{"ops":[…]}` in `l6-ops.v1` form, within
/// `budget`. The build is not changed: the caller applies the ops in order (design note 0019 §6).
///
/// # Errors
///
/// [`Error::Build`] when the build is rejected, the edit is refused, or the budget runs out.
pub fn edit_json(
    tree: &Tree,
    input: BuildInput<'_>,
    edit: &TreeEdit,
    budget: &mut RequestBudget,
) -> Result<String, Error> {
    let build = read_build(input, budget)?;
    let ops = ops(&build, tree, edit, budget)?;
    let ops = ops
        .iter()
        .map(op_json)
        .collect::<Option<Vec<String>>>()
        .ok_or(BuildError::InvalidOp(OpFault::Unmodelled))?;
    Ok(format!("{{\"ops\":[{}]}}", ops.join(",")))
}

fn ops(
    build: &Build,
    tree: &Tree,
    edit: &TreeEdit,
    budget: &mut RequestBudget,
) -> Result<Vec<Op>, BuildError> {
    match edit {
        TreeEdit::Alloc(node) => {
            Paths::new(build, tree, JEWEL_SOCKETS, budget)?.alloc(NodeId(*node))
        }
        TreeEdit::Dealloc(node) => dealloc(build, tree, NodeId(*node), JEWEL_SOCKETS, budget),
        TreeEdit::SetVariant { node, effect } => set_variant(
            build,
            tree,
            NodeId(*node),
            EffectId(*effect),
            JEWEL_SOCKETS,
            budget,
        ),
        TreeEdit::SetAscendancy(id) => {
            let id = id.as_ref().map(|id| AscendancyId(id.clone()));
            set_ascendancy(build, tree, id.as_ref(), JEWEL_SOCKETS, budget)
        }
    }
}

/// The build XML `xml` with `edits` made in order, as `{"xml":…}`: each edit's ops applied with
/// [`Build::apply`], and the active spec written back with [`write_passive_spec`], so every byte
/// outside it stays as it was (design note 0019 §6). Within `budget`.
///
/// # Errors
///
/// [`Error::Build`] when the build is rejected, an edit is refused, the spec cannot be written
/// back, or the budget runs out.
pub fn edit_xml(
    tree: &Tree,
    xml: &str,
    edits: &[TreeEdit],
    budget: &mut RequestBudget,
) -> Result<String, Error> {
    budget.reserve_bytes(xml.len()).map_err(BuildError::from)?;
    let mut text = xml.to_owned();
    for edit in edits {
        let mut build = read_build(BuildInput::Xml(&text), budget)?;
        for op in ops(&build, tree, edit, budget)? {
            build.apply(&op, tree, budget)?;
        }
        let written = write_passive_spec(text.as_bytes(), &build.passive_spec, tree, budget)?;
        text = String::from_utf8(written).map_err(|_| Error::Build(BuildError::InvalidUtf8))?;
    }
    budget
        .reserve_bytes(text.len().saturating_mul(7).saturating_add(2))
        .map_err(BuildError::from)?;
    Ok(format!("{{\"xml\":{}}}", crate::json::text(&text)))
}

/// The variant of `node` on the build `input` after PoB2's load, as `{"variant":…}`: its chosen
/// or inferred effect id, else `null`.
///
/// # Errors
///
/// As [`path_json`].
pub fn variant_json(
    tree: &Tree,
    input: BuildInput<'_>,
    node: u32,
    budget: &mut RequestBudget,
) -> Result<String, Error> {
    let build = read_build(input, budget)?;
    let paths = Paths::new(&build, tree, JEWEL_SOCKETS, budget)?;
    let variant = paths
        .variant(NodeId(node))
        .map_or_else(|| "null".to_owned(), |effect| effect.0.to_string());
    Ok(format!("{{\"variant\":{variant}}}"))
}

/// The class and ascendancy of the build `input`'s active spec, as `{"classId":…,"ascendancy":…}`:
/// the class's integer id and the ascendancy's internal id, or `null` for none.
///
/// # Errors
///
/// [`Error::Build`] when the build is rejected or the budget runs out.
pub fn spec_json(input: BuildInput<'_>, budget: &mut RequestBudget) -> Result<String, Error> {
    let spec = read_build(input, budget)?.passive_spec;
    let ascendancy = spec
        .ascendancy
        .map_or_else(|| "null".to_owned(), |id| crate::json::text(&id.0));
    Ok(format!(
        "{{\"classId\":{},\"ascendancy\":{ascendancy}}}",
        spec.class.0
    ))
}

/// The nodes allocating `node` on the build `input` would allocate, `node` first, as
/// `{"path":[…]}`; `[]` when it is already allocated, `{"path":null}` when no path reaches it.
///
/// # Errors
///
/// [`Error::Build`] when the build is rejected, its allocation is one pathing does not model, or
/// the budget runs out.
pub fn path_json(
    tree: &Tree,
    input: BuildInput<'_>,
    node: u32,
    budget: &mut RequestBudget,
) -> Result<String, Error> {
    let build = read_build(input, budget)?;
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

fn op_json(op: &Op) -> Option<String> {
    match op {
        Op::Alloc(node) => Some(format!("{{\"op\":\"alloc\",\"node_id\":{}}}", node.0)),
        Op::Dealloc(node) => Some(format!("{{\"op\":\"dealloc\",\"node_id\":{}}}", node.0)),
        Op::SetVariant { node, effect } => Some(format!(
            "{{\"op\":\"set_variant\",\"node_id\":{},\"effect_id\":{}}}",
            node.0, effect.0
        )),
        Op::SetAscendancy(Some(id)) => Some(format!(
            "{{\"op\":\"set_ascendancy\",\"ascendancy\":{}}}",
            crate::json::text(&id.0)
        )),
        Op::SetAscendancy(None) => Some("{\"op\":\"set_ascendancy\"}".to_owned()),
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
