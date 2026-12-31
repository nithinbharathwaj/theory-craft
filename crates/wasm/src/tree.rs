//! The passive tree as the tree renderer draws it (design note 0016 §8): the geometry, each
//! node's kind, names and art, and the group centres.

use tc_data::{GameData, Group, Node, NodeFrame, NodeKind, NodePosition};

use crate::geometry::{number, push_edges, separator};
use crate::json::{Object, text};

/// The version of the [`tree_json`] payload. Fields are only ever added; a change that removes
/// or redefines one raises it.
pub const TREE_VERSION: u32 = 1;

/// The tree of `data` as `{"version","nodes":[…],"groups":[…],"edges":[…]}`.
///
/// A node is `{"id","x","y","angle","group","kind","name","ascendancy","icon","nodeOverlay",
/// "activeEffectImage","unlockConstraint","classesStart"}`, ascending by id. `kind` is `normal`,
/// `attribute`, `notable`, `keystone`, `jewelSocket`, `onlyImage`, `ascendancyStart` or
/// `classStart`. `ascendancy`, `icon`, `activeEffectImage` and `nodeOverlay`
/// (`{"alloc","path","unalloc"}`) are `null` when the tree gives none; an empty `icon` or
/// `activeEffectImage` in the tree is `null` too, so a text that is present is never empty. A group is `{"id","x","y"}`, ascending by id, and edges are as
/// [`tree_geometry_json`](crate::tree_geometry_json) writes them.
#[must_use]
pub fn tree_json(data: &GameData) -> String {
    let geometry = data.tree_geometry();
    let mut out = format!("{{\"version\":{TREE_VERSION},\"nodes\":[");
    let placed = geometry
        .positions()
        .iter()
        .filter_map(|position| Some((position, data.node(position.node)?)));
    for (i, (position, node)) in placed.enumerate() {
        out.push_str(separator(i));
        out.push_str(&node_json(position, node, data.node_frame(node)));
    }
    out.push_str("],\"groups\":[");
    for (i, group) in geometry.groups().iter().enumerate() {
        out.push_str(separator(i));
        out.push_str(&group_json(group));
    }
    out.push_str("],\"edges\":");
    push_edges(&mut out, geometry.edges());
    out.push('}');
    out
}

fn node_json(position: &NodePosition, node: &Node, frame: Option<NodeFrame<'_>>) -> String {
    let ids: Vec<String> = node
        .unlock_constraint
        .iter()
        .map(ToString::to_string)
        .collect();
    let classes: Vec<String> = node.starting_classes.iter().map(|c| text(c)).collect();
    Object::new()
        .int("id", position.node)
        .raw("x", &number(position.point.x))
        .raw("y", &number(position.point.y))
        .raw("angle", &number(position.angle))
        .int("group", position.group)
        .text("kind", renderer_kind(node))
        .text("name", &node.name)
        .raw("ascendancy", &nullable(node.ascendancy.as_deref()))
        .raw("icon", &nullable(node.art.icon.as_deref()))
        .raw("nodeOverlay", &frame.map_or("null".to_owned(), overlay))
        .raw(
            "activeEffectImage",
            &nullable(node.art.effect_image.as_deref()),
        )
        .raw("unlockConstraint", &format!("[{}]", ids.join(",")))
        .raw("classesStart", &format!("[{}]", classes.join(",")))
        .finish()
}

fn group_json(group: &Group) -> String {
    Object::new()
        .int("id", group.id)
        .raw("x", &number(group.centre.x))
        .raw("y", &number(group.centre.y))
        .finish()
}

fn renderer_kind(node: &Node) -> &'static str {
    if node.contains_jewel_socket {
        "jewelSocket"
    } else {
        kind(node.kind, node.is_attribute)
    }
}

/// The renderer's kind of a node of PoB type `kind`, with an attribute node apart from the other
/// small passives.
fn kind(kind: NodeKind, is_attribute: bool) -> &'static str {
    match kind {
        NodeKind::Normal if is_attribute => "attribute",
        NodeKind::Normal => "normal",
        NodeKind::Notable => "notable",
        NodeKind::Keystone => "keystone",
        NodeKind::JewelSocket => "jewelSocket",
        NodeKind::ImageOnly => "onlyImage",
        NodeKind::AscendancyStart => "ascendancyStart",
        NodeKind::ClassStart => "classStart",
    }
}

fn overlay(frame: NodeFrame<'_>) -> String {
    let (allocated, path, unallocated) = match frame {
        NodeFrame::ByState(overlay) => (&*overlay.allocated, &*overlay.path, &*overlay.unallocated),
        NodeFrame::Fixed(name) => (name, name, name),
    };
    Object::new()
        .text("alloc", allocated)
        .text("path", path)
        .text("unalloc", unallocated)
        .finish()
}

fn nullable(value: Option<&str>) -> String {
    value.map_or("null".to_owned(), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_every_pob_node_type_apart() {
        let types = [
            "Normal",
            "Notable",
            "Keystone",
            "Socket",
            "ClassStart",
            "AscendClassStart",
            "OnlyImage",
        ];
        let mut names: Vec<&str> = types
            .iter()
            .map(|name| kind(NodeKind::from_pob(name).unwrap(), false))
            .collect();
        names.push(kind(NodeKind::Normal, true));
        assert_eq!(
            names,
            [
                "normal",
                "notable",
                "keystone",
                "jewelSocket",
                "classStart",
                "ascendancyStart",
                "onlyImage",
                "attribute"
            ]
        );
    }
}
