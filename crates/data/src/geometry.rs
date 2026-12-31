//! The passive tree's geometry: where PoB places each node, and the line or arc it draws for
//! each connection, bit for bit.
//!
//! Positions and angles are in PoB's tree space: `x` grows to the right, `y` grows down, and an
//! angle is in radians clockwise from straight up, so a node at angle `a` on an orbit of radius
//! `r` sits at `centre + r * (sin a, -cos a)`. Angles are not normalised.

// Behaviour reference: Classes/PassiveTree.lua PassiveTreeClass:PassiveTree § connectors,
// ProcessNode § true position, BuildConnector @ 868135ae

use std::collections::BTreeMap;
use std::f64::consts::PI;

use tc_core::calc::pob_math::lua::{atan2, cos, sin, sqrt};
use tc_core::canon::CanonKey;

use crate::error::RecordProblem;
use crate::node::{Node, NodeId, NodeKind};
use crate::read::{At, Problem};

/// A point of the tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// Rightwards.
    pub x: f64,
    /// Downwards.
    pub y: f64,
}

/// Where PoB places a node, its `node.x`, `node.y` and `node.angle`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodePosition {
    /// The node.
    pub node: NodeId,
    /// Its position.
    pub point: Point,
    /// Its angle on its orbit, around its group's centre.
    pub angle: f64,
    /// Its group, the tree's `group`.
    pub group: u32,
}

/// A group of the tree and where PoB places its centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Group {
    /// The group's id, its key in the tree's `groups`.
    pub id: u32,
    /// Its centre, scaled.
    pub centre: Point,
}

/// A connection PoB draws between two nodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    /// The node whose connections list the edge.
    pub from: NodeId,
    /// The node it connects to.
    pub to: NodeId,
    /// How PoB draws it.
    pub shape: EdgeShape,
}

/// How PoB draws an [`Edge`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EdgeShape {
    /// A straight line between the two nodes.
    Line,
    /// An arc of an orbit.
    Arc(OrbitArc),
}

/// An arc PoB draws between two nodes, the shorter way round its circle.
///
/// PoB's art covers at most 90 degrees, so it draws an arc with a `sweep` over `pi / 2` as two
/// quads, each over half the arc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitArc {
    /// The orbit whose radius and art the arc has.
    pub orbit: u32,
    /// The centre of the arc's circle.
    pub centre: Point,
    /// The orbit's radius.
    pub radius: f64,
    /// Where the arc starts.
    pub start: f64,
    /// How far it runs clockwise from `start`, at most `pi`.
    pub sweep: f64,
}

/// Every node position and edge of the tree, as PoB computes them when it loads the tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeGeometry {
    positions: Box<[NodePosition]>,
    groups: Box<[Group]>,
    edges: Box<[Edge]>,
}

impl TreeGeometry {
    /// The position of every node that is in a group of the tree, ascending by node.
    #[must_use]
    pub fn positions(&self) -> &[NodePosition] {
        &self.positions
    }

    /// Every group of the tree, ascending by id.
    #[must_use]
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// Every edge PoB draws, ascending by `from`, then `to`.
    ///
    /// PoB draws none from or to an image-only node, a class start, a node that hides its
    /// connections, or a node of another
    /// ascendancy (or of the main tree when one end is in an ascendancy), nor from a node to
    /// itself or to a node the tree does not have, and this has none either; nor does it have
    /// one from or to a node with no position.
    #[must_use]
    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    /// The geometry of `nodes`, which ascend by id, each with the links read from its record.
    pub(crate) fn new(layout: &Layout, nodes: &[Node], links: &[NodeLinks]) -> Self {
        let placed: Vec<_> = nodes.iter().zip(links).collect();
        let find = |id: NodeId| {
            placed
                .binary_search_by_key(&id, |(node, _)| node.id)
                .ok()
                .and_then(|i| placed.get(i))
        };
        let mut edges = Vec::new();
        for &(node, link) in &placed {
            for connection in &link.connections {
                let Some(&(other, other_link)) = find(connection.node) else {
                    continue;
                };
                if !draws_between(node, other) {
                    continue;
                }
                let (Some(from), Some(to)) = (link.end(), other_link.end()) else {
                    continue;
                };
                edges.push(Edge {
                    from: node.id,
                    to: other.id,
                    shape: layout.shape(&from, &to, connection.orbit),
                });
            }
        }
        edges.sort_by_key(|edge| (edge.from, edge.to));
        let positions = placed
            .iter()
            .filter_map(|(node, link)| {
                let (point, angle) = link.position?;
                Some(NodePosition {
                    node: node.id,
                    point,
                    angle,
                    group: link.placement?.group,
                })
            })
            .collect();
        Self {
            positions,
            groups: layout.groups().collect(),
            edges: edges.into_boxed_slice(),
        }
    }
}

// Behaviour reference: Classes/PassiveTreeView.lua PassiveTreeViewClass:Draw § renderConnector
// (lines 811-817) @ 60e8e7c4b
/// Whether PoB draws a connector between `a` and `b`.
fn draws_between(a: &Node, b: &Node) -> bool {
    let shown = |node: &Node| {
        !node.hides_connections && !matches!(node.kind, NodeKind::ImageOnly | NodeKind::ClassStart)
    };
    shown(a) && shown(b) && a.id != b.id && a.ascendancy == b.ascendancy
}

/// The tree's orbits, groups and scale, from the tree file.
pub(crate) struct Layout {
    scale: f64,
    radii: Box<[f64]>,
    angles: Box<[Box<[f64]>]>,
    groups: BTreeMap<u32, Point>,
}

impl Layout {
    /// Reads the tree record's `constants`, `groups` and `scaleImage`.
    pub(crate) fn read(tree: &At<'_>) -> Result<Self, Problem> {
        let constants = tree.field("constants")?;
        let groups = tree.field("groups")?;
        let keyed = match groups.entries() {
            Ok(entries) => entries
                .into_iter()
                .map(|(key, group)| match key {
                    CanonKey::Int(id) => u32::try_from(id.get())
                        .map(|id| (id, group))
                        .or_else(|_| groups.fail(RecordProblem::WrongType)),
                    CanonKey::Str(_) => groups.fail(RecordProblem::WrongType),
                })
                .collect::<Result<Vec<_>, _>>()?,
            Err(_) => (1..).zip(groups.items()?).collect(),
        };
        let point = |group: &At<'_>| -> Result<Point, Problem> {
            Ok(Point {
                x: group.field("x")?.f64()?,
                y: group.field("y")?.f64()?,
            })
        };
        Ok(Self {
            scale: tree.field("scaleImage")?.f64()?,
            radii: constants.field("orbitRadii")?.list(At::f64)?,
            angles: constants
                .field("orbitAnglesByOrbit")?
                .list(|orbit| orbit.list(At::f64))?,
            groups: keyed
                .iter()
                .map(|(id, group)| Ok((*id, point(group)?)))
                .collect::<Result<_, Problem>>()?,
        })
    }

    /// The radius of orbit `orbit`, scaled; `None` for an orbit the tree does not have.
    fn radius(&self, orbit: u32) -> Option<f64> {
        let radius = self.radii.get(usize::try_from(orbit).ok()?)?;
        Some(radius * self.scale)
    }

    /// Every group, ascending by id, with its centre scaled.
    fn groups(&self) -> impl Iterator<Item = Group> {
        self.groups.iter().map(|(&id, &centre)| Group {
            id,
            centre: self.scaled(centre),
        })
    }

    /// The centre of group `group`, scaled.
    fn centre(&self, group: u32) -> Option<Point> {
        self.groups.get(&group).map(|&centre| self.scaled(centre))
    }

    fn scaled(&self, point: Point) -> Point {
        Point {
            x: point.x * self.scale,
            y: point.y * self.scale,
        }
    }

    /// PoB's position and angle for a node at `placement`; `None` when its group is not in the
    /// tree, as PoB then leaves the node unplaced.
    fn position(&self, placement: Placement) -> Result<Option<(Point, f64)>, RecordProblem> {
        let Some(centre) = self.centre(placement.group) else {
            return Ok(None);
        };
        let angle = usize::try_from(placement.orbit)
            .ok()
            .and_then(|orbit| self.angles.get(orbit))
            .zip(usize::try_from(placement.index).ok())
            .and_then(|(angles, index)| angles.get(index));
        let (Some(&angle), Some(radius)) = (angle, self.radius(placement.orbit)) else {
            return Err(RecordProblem::UnknownOrbit);
        };
        let point = Point {
            x: centre.x + sin(angle) * radius,
            y: centre.y - cos(angle) * radius,
        };
        Ok(Some((point, angle)))
    }

    /// How PoB draws a connection of orbit `orbit` from `from` to `to`: an arc of that orbit's
    /// radius when the orbit is not 0 and the nodes are close enough, an arc of their own orbit
    /// when the orbit is 0 and they share a group and an orbit, and otherwise a line.
    fn shape(&self, from: &End, to: &End, orbit: i32) -> EdgeShape {
        let arc = if orbit != 0
            && let Some(radius) = self.radius(orbit.unsigned_abs())
        {
            through(from.point, to.point, radius, orbit)
        } else if from.placement.group == to.placement.group
            && from.placement.orbit == to.placement.orbit
            && orbit == 0
        {
            self.along(from, to)
        } else {
            None
        };
        arc.map_or(EdgeShape::Line, EdgeShape::Arc)
    }

    /// The arc between two nodes of one group and orbit, around the group's centre.
    fn along(&self, from: &End, to: &End) -> Option<OrbitArc> {
        let (start, sweep) = shorter_arc(from.angle, to.angle)?;
        Some(OrbitArc {
            orbit: from.placement.orbit,
            centre: self.centre(from.placement.group)?,
            radius: self.radius(from.placement.orbit)?,
            start,
            sweep,
        })
    }
}

/// The arc of radius `radius` through `a` and `b`, its centre on the right of the way from `a`
/// to `b` for a positive `orbit` and on the left for a negative one; `None` when the points are
/// too far apart for it.
fn through(a: Point, b: Point, radius: f64, orbit: i32) -> Option<OrbitArc> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let dist = sqrt(dx * dx + dy * dy);
    if dist < radius * 2.0 {
        let side = if orbit > 0 { 1.0 } else { -1.0 };
        let perp = sqrt(radius * radius - (dist * dist) / 4.0) * side;
        let centre = Point {
            x: a.x + dx / 2.0 + perp * (dy / dist),
            y: a.y + dy / 2.0 - perp * (dx / dist),
        };
        let angle_a = atan2(a.y - centre.y, a.x - centre.x);
        let angle_b = atan2(b.y - centre.y, b.x - centre.x);
        let (start, sweep) = shorter_arc(angle_a, angle_b)?;
        return Some(OrbitArc {
            orbit: orbit.unsigned_abs(),
            centre,
            radius,
            start: start + PI / 2.0,
            sweep,
        });
    }
    None
}

/// The start and the sweep of the shorter way between the angles `a` and `b`, as PoB orders
/// them; `None` when one is NaN.
fn shorter_arc(a: f64, b: f64) -> Option<(f64, f64)> {
    let (low, high) = if a > b { (b, a) } else { (a, b) };
    let sweep = high - low;
    let (start, sweep) = if sweep >= PI {
        (high, PI * 2.0 - sweep)
    } else {
        (low, sweep)
    };
    (sweep <= PI).then_some((start, sweep))
}

/// A node's group, orbit and index on that orbit, the tree's `group`, `orbit` and `orbitIndex`.
#[derive(Clone, Copy)]
struct Placement {
    group: u32,
    orbit: u32,
    index: u32,
}

/// A connection of a node, the tree's `connections` entry.
struct Connection {
    node: NodeId,
    orbit: i32,
}

/// What a node record gives the geometry: where the node is, and its connections.
pub(crate) struct NodeLinks {
    placement: Option<Placement>,
    position: Option<(Point, f64)>,
    connections: Box<[Connection]>,
}

/// One end of a connection, placed.
struct End {
    placement: Placement,
    point: Point,
    angle: f64,
}

impl NodeLinks {
    /// Reads the links of a node record and places the node in `layout`.
    pub(crate) fn read(node: &At<'_>, layout: &Layout) -> Result<Self, Problem> {
        let tree = node.field("tree")?;
        let placement = match tree.opt_field("group")? {
            Some(group) => Some(Placement {
                group: group.u32()?,
                orbit: tree.field("orbit")?.u32()?,
                index: tree.field("orbitIndex")?.u32()?,
            }),
            None => None,
        };
        let position = match placement {
            Some(placement) => layout
                .position(placement)
                .or_else(|problem| tree.fail(problem))?,
            None => None,
        };
        let connections = match tree.opt_field("connections")? {
            Some(connections) => connections.list(|connection| {
                Ok(Connection {
                    node: NodeId::new(connection.field("id")?.u32()?),
                    orbit: connection.field("orbit")?.i32()?,
                })
            })?,
            None => Box::default(),
        };
        Ok(Self {
            placement,
            position,
            connections,
        })
    }

    /// The node as an end of a connection; `None` when it is not placed.
    fn end(&self) -> Option<End> {
        let (point, angle) = self.position?;
        Some(End {
            placement: self.placement?,
            point,
            angle,
        })
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    /// Groups at (100, -50) and (106, -50), (0, 0) under key 7, orbits of radius 0, 5 and 3, and
    /// a scale of 2 for the first; the angles of orbit 1 are 0, 1.5 and 4.5.
    const TREE: &str = r##"{"constants":{"orbitAnglesByOrbit":[[0],[0,1.5,4.5],[0]],"orbitRadii":[0,5,3]},"groups":{"#1":{"x":100,"y":-50},"#2":{"x":106,"y":-50},"#7":{"x":0,"y":0}},"scaleImage":2}"##;

    fn layout(tree: &str) -> Result<Layout, Problem> {
        Layout::read(&At::root(&canon::decode(tree.as_bytes()).unwrap()))
    }

    /// A node record: `id`, PoB's `type`, and the extra fields of its tree entry.
    fn record(id: u32, kind: &str, tree: &str) -> String {
        format!(
            r#"{{"id":{id},"linkedId":{{"$t":"empty"}},"modList":{{"$t":"empty"}},"sd":{{"$t":"empty"}},"tree":{{"name":"n"{tree}}},"type":"{kind}"}}"#
        )
    }

    fn geometry(tree: &str, records: &[String]) -> Result<TreeGeometry, Problem> {
        let layout = layout(tree)?;
        let values: Vec<_> = records
            .iter()
            .map(|text| canon::decode(text.as_bytes()).unwrap())
            .collect();
        let mut nodes = Vec::new();
        let mut links = Vec::new();
        for value in &values {
            nodes.push(Node::read(&At::root(value))?);
            links.push(NodeLinks::read(&At::root(value), &layout)?);
        }
        Ok(TreeGeometry::new(&layout, &nodes, &links))
    }

    /// Two normal nodes placed `a` and `b`, the first connected to the second with `orbit`.
    fn pair(a: &str, b: &str, orbit: i32) -> TreeGeometry {
        let connection = format!(r#","connections":[{{"id":2,"orbit":{orbit}}}]"#);
        let records = [
            record(1, "Normal", &format!("{a}{connection}")),
            record(2, "Normal", b),
        ];
        geometry(TREE, &records).unwrap()
    }

    fn at(group: u32, orbit: u32, index: u32) -> String {
        format!(r#","group":{group},"orbit":{orbit},"orbitIndex":{index}"#)
    }

    fn shape(geometry: &TreeGeometry) -> EdgeShape {
        let [edge] = geometry.edges() else {
            panic!("{:?}", geometry.edges());
        };
        assert_eq!((edge.from, edge.to), (NodeId::new(1), NodeId::new(2)));
        edge.shape
    }

    fn arc(geometry: &TreeGeometry) -> OrbitArc {
        let EdgeShape::Arc(arc) = shape(geometry) else {
            panic!("{:?}", geometry.edges());
        };
        arc
    }

    #[test]
    fn positions_place_a_node_on_its_scaled_orbit_around_its_scaled_group() {
        let geometry = pair(&at(1, 1, 0), &at(9, 1, 0), 0);
        let want = NodePosition {
            node: NodeId::new(1),
            point: Point {
                x: 200.0,
                y: -110.0,
            },
            angle: 0.0,
            group: 1,
        };
        assert_eq!(geometry.positions(), [want]);
        assert!(geometry.edges().is_empty());
    }

    #[test]
    fn groups_list_every_group_by_id_with_its_scaled_centre() {
        let geometry = pair(&at(1, 1, 0), &at(9, 1, 0), 0);
        let group = |id, x, y| Group {
            id,
            centre: Point { x, y },
        };
        let want = [
            group(1, 200.0, -100.0),
            group(2, 212.0, -100.0),
            group(7, 0.0, 0.0),
        ];
        assert_eq!(geometry.groups(), want);
    }

    #[test]
    fn layout_reads_groups_given_as_a_sequence() {
        let tree = TREE.replace(r##"{"#1":"##, "[").replace(r##","#2":"##, ",");
        let tree = tree.replace(r##","#7":{"x":0,"y":0}}"##, "]");
        let layout = layout(&tree).unwrap();
        assert_eq!(
            layout.centre(2),
            Some(Point {
                x: 212.0,
                y: -100.0
            })
        );
        assert_eq!(layout.centre(3), None);
    }

    #[test]
    fn node_on_an_orbit_or_index_the_tree_lacks_is_an_error() {
        for placement in [at(1, 3, 0), at(1, 1, 3), at(1, 2, 0)] {
            let records = [record(1, "Normal", &placement)];
            let problem = geometry(&TREE.replace("[0,5,3]", "[0,5]"), &records).unwrap_err();
            assert!(
                matches!(problem.problem, RecordProblem::UnknownOrbit),
                "{placement}: {problem:?}"
            );
        }
    }

    #[test]
    fn same_group_and_orbit_with_orbit_0_is_the_shorter_arc_round_the_group() {
        let arc = arc_of(&at(1, 1, 0), &at(1, 1, 2));
        let want = OrbitArc {
            orbit: 1,
            centre: Point {
                x: 200.0,
                y: -100.0,
            },
            radius: 10.0,
            start: 4.5,
            sweep: PI * 2.0 - 4.5,
        };
        assert_eq!(arc, want);
        assert_eq!(arc_of(&at(1, 1, 2), &at(1, 1, 0)), want);
        let short = arc_of(&at(1, 1, 1), &at(1, 1, 0));
        assert_eq!((short.start, short.sweep), (0.0, 1.5));
    }

    fn arc_of(a: &str, b: &str) -> OrbitArc {
        arc(&pair(a, b, 0))
    }

    #[test]
    fn orbit_0_between_other_orbits_or_groups_is_a_line() {
        assert_eq!(shape(&pair(&at(1, 1, 0), &at(1, 0, 0), 0)), EdgeShape::Line);
        assert_eq!(shape(&pair(&at(1, 1, 0), &at(2, 1, 0), 0)), EdgeShape::Line);
    }

    #[test]
    fn non_zero_orbit_is_an_arc_of_its_radius_with_its_centre_on_the_orbits_side() {
        let tree = TREE.replace(r#""scaleImage":2"#, r#""scaleImage":1"#);
        let tree = tree.replace(r##""#2":{"x":106,"y":-50}"##, r##""#2":{"x":6,"y":0}"##);
        let tree = tree.replace(r##""#1":{"x":100,"y":-50}"##, r##""#1":{"x":0,"y":0}"##);
        let edge = |orbit: i32| {
            let connection = format!(r#","connections":[{{"id":2,"orbit":{orbit}}}]"#);
            let records = [
                record(1, "Normal", &format!("{}{connection}", at(1, 0, 0))),
                record(2, "Normal", &at(2, 0, 0)),
            ];
            shape(&geometry(&tree, &records).unwrap())
        };
        let EdgeShape::Arc(right) = edge(1) else {
            panic!("orbit 1 is not an arc");
        };
        assert_eq!((right.orbit, right.radius), (1, 5.0));
        assert_eq!(right.centre, Point { x: 3.0, y: -4.0 });
        assert!(right.sweep > 0.0 && right.sweep < PI, "{right:?}");
        let EdgeShape::Arc(left) = edge(-1) else {
            panic!("orbit -1 is not an arc");
        };
        assert_eq!(left.centre, Point { x: 3.0, y: 4.0 });
        assert_eq!(
            edge(2),
            EdgeShape::Line,
            "6 apart is not under twice radius 3"
        );
        assert_eq!(edge(3), EdgeShape::Line, "orbit 3 is not in the tree");
    }

    #[test]
    fn edges_skip_the_connections_pob_draws_no_connector_for() {
        let to = |ids: &[u32]| {
            let list: Vec<String> = ids
                .iter()
                .map(|id| format!(r#"{{"id":{id},"orbit":0}}"#))
                .collect();
            format!(r#"{},"connections":[{}]"#, at(1, 1, 0), list.join(","))
        };
        let records = [
            record(1, "Normal", &to(&[1, 2, 3, 4, 5, 6, 7, 8])),
            record(2, "OnlyImage", &at(1, 1, 1)),
            record(3, "ClassStart", &at(1, 1, 1)),
            record(
                4,
                "Normal",
                &format!(r#","ascendancyName":"A"{}"#, at(1, 1, 1)),
            ),
            record(5, "Normal", &at(9, 1, 1)),
            record(6, "Normal", &at(1, 1, 1)),
            record(
                7,
                "Notable",
                &format!(r#","isHideConnection":true{}"#, at(1, 1, 1)),
            ),
        ];
        let geometry = geometry(TREE, &records).unwrap();
        let ends: Vec<_> = geometry.edges().iter().map(|e| (e.from, e.to)).collect();
        assert_eq!(ends, [(NodeId::new(1), NodeId::new(6))]);
    }
}
