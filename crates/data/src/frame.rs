//! The frame PoB draws around each passive tree node.

use tc_core::canon::CanonKey;

use crate::error::RecordProblem;
use crate::node::{Node, NodeKind, NodeOverlay};
use crate::read::{At, Problem};

const ASCENDANCY_MIDDLE: &str = "AscendancyMiddle";
const AZMERI_ASCENDANCY_MIDDLE: &str = "AzmeriAscendancyMiddle";

/// The frame PoB draws around a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeFrame<'a> {
    /// A frame for each allocation state.
    ByState(&'a NodeOverlay),
    /// The same frame in every state.
    Fixed(&'static str),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TreeFrames {
    by_kind: Box<[(NodeKind, NodeOverlay)]>,
    secondary_ascendancies: Box<[Box<str>]>,
}

impl TreeFrames {
    pub(crate) fn read(tree: &At<'_>) -> Result<Self, Problem> {
        let by_kind = tree
            .field("nodeOverlay")?
            .entries()?
            .into_iter()
            .map(|(key, overlay)| match key {
                CanonKey::Str(name) => match NodeKind::from_pob(name) {
                    Some(kind) => Ok((kind, NodeOverlay::read(&overlay)?)),
                    None => overlay.fail(RecordProblem::UnknownNodeKind),
                },
                CanonKey::Int(_) => overlay.fail(RecordProblem::UnknownNodeKind),
            })
            .collect::<Result<_, _>>()?;
        let secondary_ascendancies = match tree.opt_field("secondaryAscendNameMap")? {
            Some(map) => map
                .entries()?
                .into_iter()
                .map(|(key, name)| match key {
                    CanonKey::Str(key) => Ok(key.as_str().into()),
                    CanonKey::Int(_) => name.fail(RecordProblem::WrongType),
                })
                .collect::<Result<_, _>>()?,
            None => Box::default(),
        };
        Ok(Self {
            by_kind,
            secondary_ascendancies,
        })
    }

    pub(crate) fn of<'a>(&'a self, node: &'a Node) -> Option<NodeFrame<'a>> {
        match node.kind {
            NodeKind::ClassStart | NodeKind::ImageOnly => None,
            NodeKind::AscendancyStart => {
                let secondary = node
                    .ascendancy
                    .as_deref()
                    .is_some_and(|name| self.secondary_ascendancies.iter().any(|s| **s == *name));
                Some(NodeFrame::Fixed(if secondary {
                    AZMERI_ASCENDANCY_MIDDLE
                } else {
                    ASCENDANCY_MIDDLE
                }))
            }
            NodeKind::Normal | NodeKind::Notable | NodeKind::Keystone | NodeKind::JewelSocket => {
                node.art
                    .overlay
                    .as_ref()
                    .or_else(|| {
                        self.by_kind
                            .iter()
                            .find(|(kind, _)| *kind == node.kind)
                            .map(|(_, overlay)| overlay)
                    })
                    .map(NodeFrame::ByState)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    const DEFAULTS: &str = r#""nodeOverlay":{"Normal":{"alloc":"NA","path":"NP","unalloc":"NU"},"Socket":{"alloc":"SA","path":"SP","unalloc":"SU"}}"#;

    fn frames(fields: &str) -> Result<TreeFrames, Problem> {
        TreeFrames::read(&At::root(
            &canon::decode(format!("{{{fields}}}").as_bytes()).unwrap(),
        ))
    }

    fn overlay(prefix: &str) -> NodeOverlay {
        NodeOverlay {
            allocated: format!("{prefix}A").into(),
            path: format!("{prefix}P").into(),
            unallocated: format!("{prefix}U").into(),
        }
    }

    fn node(kind: NodeKind, ascendancy: Option<&str>, own: Option<NodeOverlay>) -> Node {
        let record = r#"{"id":1,"linkedId":{"$t":"empty"},"modList":{"$t":"empty"},"sd":{"$t":"empty"},"tree":{"name":"N"},"type":"Normal"}"#;
        let mut node = Node::read(&At::root(&canon::decode(record.as_bytes()).unwrap())).unwrap();
        node.kind = kind;
        node.ascendancy = ascendancy.map(Into::into);
        node.art.overlay = own;
        node
    }

    #[test]
    fn of_node_without_its_own_frames_takes_its_kinds() {
        let frames = frames(DEFAULTS).unwrap();
        let normal = overlay("N");
        let socket = overlay("S");
        let cases = [
            (NodeKind::Normal, Some(NodeFrame::ByState(&normal))),
            (NodeKind::JewelSocket, Some(NodeFrame::ByState(&socket))),
            (NodeKind::Notable, None),
        ];
        for (kind, want) in cases {
            assert_eq!(frames.of(&node(kind, None, None)), want, "{kind:?}");
        }
    }

    #[test]
    fn of_node_with_its_own_frames_keeps_them() {
        let frames = frames(DEFAULTS).unwrap();
        let own = node(NodeKind::Normal, Some("Deadeye"), Some(overlay("O")));
        assert_eq!(frames.of(&own), Some(NodeFrame::ByState(&overlay("O"))));
    }

    #[test]
    fn of_start_and_image_nodes_ignores_every_overlay() {
        let frames = frames(DEFAULTS).unwrap();
        let cases = [
            (NodeKind::ClassStart, None),
            (NodeKind::ImageOnly, None),
            (
                NodeKind::AscendancyStart,
                Some(NodeFrame::Fixed("AscendancyMiddle")),
            ),
        ];
        for (kind, want) in cases {
            let own = node(kind, Some("Deadeye"), Some(overlay("O")));
            assert_eq!(frames.of(&own), want, "{kind:?}");
        }
    }

    #[test]
    fn of_secondary_ascendancy_start_is_the_azmeri_middle() {
        let frames = frames(&format!(
            r#"{DEFAULTS},"secondaryAscendNameMap":{{"Wildwood":{{"id":"x"}}}}"#
        ))
        .unwrap();
        let starts = [Some("Wildwood"), Some("Deadeye"), None]
            .map(|name| node(NodeKind::AscendancyStart, name, None));
        assert_eq!(
            starts.each_ref().map(|start| frames.of(start)),
            [
                Some(NodeFrame::Fixed("AzmeriAscendancyMiddle")),
                Some(NodeFrame::Fixed("AscendancyMiddle")),
                Some(NodeFrame::Fixed("AscendancyMiddle")),
            ]
        );
    }

    #[test]
    fn read_frames_of_an_unknown_kind_or_without_a_table_is_a_problem() {
        let cases = [
            (
                r#""nodeOverlay":{"Mastery":{"alloc":"A","path":"P","unalloc":"U"}}"#,
                "/nodeOverlay/Mastery unknown node type",
            ),
            (
                r#""nodeOverlay":{"Normal":{"alloc":"A","path":"P"}}"#,
                "/nodeOverlay/Normal/unalloc missing field",
            ),
            (r#""scaleImage":1"#, "/nodeOverlay missing field"),
        ];
        for (fields, want) in cases {
            let Problem { path, problem } = frames(fields).unwrap_err();
            assert_eq!(format!("{path} {problem}"), want);
        }
    }
}
