//! The tree geometry as JSON, for the tree renderer (PLAN M4-02).

use tc_data::{Edge, EdgeShape, TreeGeometry};

/// `geometry` as `{"nodes":[…],"edges":[…]}`.
///
/// A node is `{"id","x","y","angle"}`, ascending by id. An edge is `{"from","to","shape":"line"}`
/// or `{"from","to","shape":"arc","orbit","centre":[x,y],"radius","start","sweep"}`, ascending by
/// `from`, then `to`. Numbers are written in their shortest form that reads back as the same
/// double, so JavaScript sees PoB's values bit for bit; angles are in radians clockwise from up.
#[must_use]
pub fn tree_geometry_json(geometry: &TreeGeometry) -> String {
    let mut out = String::from("{\"nodes\":[");
    for (i, position) in geometry.positions().iter().enumerate() {
        out.push_str(&format!(
            "{}{{\"id\":{},\"x\":{},\"y\":{},\"angle\":{}}}",
            separator(i),
            position.node,
            number(position.point.x),
            number(position.point.y),
            number(position.angle),
        ));
    }
    out.push_str("],\"edges\":");
    push_edges(&mut out, geometry.edges());
    out.push('}');
    out
}

/// `edges` as a JSON list, each edge as [`tree_geometry_json`] writes it.
pub(crate) fn push_edges(out: &mut String, edges: &[Edge]) {
    out.push('[');
    for (i, edge) in edges.iter().enumerate() {
        out.push_str(&format!(
            "{}{{\"from\":{},\"to\":{},",
            separator(i),
            edge.from,
            edge.to
        ));
        out.push_str(&match edge.shape {
            EdgeShape::Line => "\"shape\":\"line\"}".to_owned(),
            EdgeShape::Arc(arc) => format!(
                "\"shape\":\"arc\",\"orbit\":{},\"centre\":[{},{}],\"radius\":{},\"start\":{},\
                 \"sweep\":{}}}",
                arc.orbit,
                number(arc.centre.x),
                number(arc.centre.y),
                number(arc.radius),
                number(arc.start),
                number(arc.sweep),
            ),
        });
    }
    out.push(']');
}

pub(crate) fn separator(i: usize) -> &'static str {
    if i == 0 { "" } else { "," }
}

/// `x` as a JSON number: the shortest text that reads back as `x`, or `null` when `x` is not
/// finite, which JSON cannot hold.
pub(crate) fn number(x: f64) -> String {
    if x.is_finite() {
        x.to_string()
    } else {
        "null".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_round_trips_and_writes_null_for_non_finite() {
        assert_eq!(number(0.1), "0.1");
        assert_eq!(number(-0.0), "-0");
        assert_eq!(number(2.0), "2");
        assert_eq!(number(f64::NAN), "null");
        assert_eq!(number(f64::NEG_INFINITY), "null");
    }

    #[test]
    fn tree_geometry_json_of_no_nodes_has_empty_lists() {
        let json = tree_geometry_json(&TreeGeometry::default());
        assert_eq!(json, r#"{"nodes":[],"edges":[]}"#);
    }
}
