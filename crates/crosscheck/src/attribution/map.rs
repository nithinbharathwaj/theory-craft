//! The checkpoint map, `meta/checkpoint_map.toml` (docs/design/crosscheck.md §7.3).

use std::collections::BTreeSet;

use serde::Deserialize;

use super::{InstanceKey, Name};
use crate::Error;

/// Whether a mapped boundary observes the same state on both sides (crosscheck §7.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Boundary {
    /// Values are compared instance by instance, and a divergence is attributed to the row.
    Reliable,
    /// No reliable PoB boundary separates the row's stages: a divergence yields candidate stages.
    Coupled,
}

impl Boundary {
    /// The word written in the checkpoint map.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reliable => "reliable",
            Self::Coupled => "coupled",
        }
    }
}

/// One side of a checkpoint-map row: a capture point or checkpoint, an actor and a pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    /// The PoB capture point, or our checkpoint.
    pub point: Name,
    /// The actor.
    pub actor: Name,
    /// The pass.
    pub pass: Name,
}

impl Side {
    /// The key on `to` that corresponds to `key` on this side: the same skill, hand and
    /// occurrence. `None` if `key` is not on this side.
    pub(super) fn map(&self, to: &Self, key: &InstanceKey) -> Option<InstanceKey> {
        let here = key.point == self.point && key.actor == self.actor && key.pass == self.pass;
        here.then(|| InstanceKey {
            point: to.point.clone(),
            actor: to.actor.clone(),
            skill: key.skill.clone(),
            hand: key.hand.clone(),
            pass: to.pass.clone(),
            occurrence: key.occurrence,
        })
    }
}

/// One row of the checkpoint map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// PoB's side.
    pub pob: Side,
    /// Our side.
    pub ours: Side,
    /// Our stages between the previous reliable boundary and this one.
    pub stages: Vec<Name>,
    /// Whether the boundary is reliable.
    pub boundary: Boundary,
}

/// A loaded `checkpoint-map.v1` document (crosscheck §7.3): its rows, in file order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckpointMap {
    rows: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMap {
    schema: String,
    #[serde(default)]
    map: Vec<RawRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRow {
    pob: RawPob,
    ours: RawOurs,
    stages: Vec<Name>,
    boundary: Boundary,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPob {
    point: Name,
    actor: Name,
    pass: Name,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOurs {
    checkpoint: Name,
    actor: Name,
    pass: Name,
}

impl CheckpointMap {
    /// Parses a `checkpoint-map.v1` document.
    ///
    /// # Errors
    ///
    /// [`Error::Schema`] for a document of another shape, an unknown field included;
    /// [`Error::Invalid`] for another `schema`, a row without stages or with a stage listed
    /// twice, or two rows that map the same PoB side to the same side of ours.
    pub fn from_toml(text: &str) -> Result<Self, Error> {
        let raw: RawMap = toml::from_str(text).map_err(|source| Error::Schema {
            what: "checkpoint map",
            source: source.into(),
        })?;
        if raw.schema != "checkpoint-map.v1" {
            return Err(Error::invalid("checkpoint map schema", &raw.schema));
        }
        let mut rows: Vec<Row> = Vec::with_capacity(raw.map.len());
        for raw in raw.map {
            let row = Row {
                pob: Side {
                    point: raw.pob.point,
                    actor: raw.pob.actor,
                    pass: raw.pob.pass,
                },
                ours: Side {
                    point: raw.ours.checkpoint,
                    actor: raw.ours.actor,
                    pass: raw.ours.pass,
                },
                stages: raw.stages,
                boundary: raw.boundary,
            };
            let unique: BTreeSet<&Name> = row.stages.iter().collect();
            if row.stages.is_empty() || unique.len() != row.stages.len() {
                return Err(Error::invalid(
                    "checkpoint map stages",
                    row.ours.point.as_str(),
                ));
            }
            if rows.iter().any(|r| r.pob == row.pob && r.ours == row.ours) {
                return Err(Error::invalid(
                    "checkpoint map row",
                    row.ours.point.as_str(),
                ));
            }
            rows.push(row);
        }
        Ok(Self { rows })
    }

    /// The rows, in file order.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_design_example_and_the_committed_map_load() {
        let note = include_str!("../../../../docs/design/crosscheck.md");
        let marker =
            "<!-- example: id=checkpoint-map schema=checkpoint-map.v1 owner=M1-15 -->\n```toml\n";
        let start = note.find(marker).unwrap() + marker.len();
        let example = &note[start..start + note[start..].find("```").unwrap()];
        let map = CheckpointMap::from_toml(example).unwrap();
        assert_eq!(map.rows().len(), 2);
        assert_eq!(map.rows()[1].boundary, Boundary::Coupled);
        assert_eq!(map.rows()[0].ours.point.as_str(), "SetupModDb");
        let committed = include_str!("../../../../tests/crosscheck/meta/checkpoint_map.toml");
        CheckpointMap::from_toml(committed).unwrap();
    }

    #[test]
    fn every_committed_row_maps_a_committed_capture_point() {
        let points: toml::Table = toml::from_str(include_str!(
            "../../../../tests/crosscheck/meta/capture_points.toml"
        ))
        .unwrap();
        let points = points["point"].as_array().unwrap().iter();
        let ids: BTreeSet<&str> = points.map(|p| p["id"].as_str().unwrap()).collect();
        let committed = include_str!("../../../../tests/crosscheck/meta/checkpoint_map.toml");
        let map = CheckpointMap::from_toml(committed).unwrap();
        assert!(!map.rows().is_empty());
        for row in map.rows() {
            let point = row.pob.point.as_str();
            assert!(ids.contains(point), "{point} is not in capture_points.toml");
        }
    }

    #[test]
    fn malformed_checkpoint_maps_are_rejected() {
        let row = |stages: &str, extra: &str| {
            format!(
                "[[map]]\npob = {{ point = \"a\", actor = \"player\", pass = \"main\" }}\n\
                 ours = {{ checkpoint = \"A\", actor = \"player\", pass = \"main\" }}\n\
                 stages = {stages}\nboundary = \"reliable\"\n{extra}"
            )
        };
        let head = "schema = \"checkpoint-map.v1\"\n";
        let invalid = [
            (
                "schema = \"checkpoint-map.v2\"\n".to_owned(),
                "checkpoint map schema",
            ),
            (format!("{head}{}", row("[]", "")), "checkpoint map stages"),
            (
                format!("{head}{}", row("[\"s\", \"s\"]", "")),
                "checkpoint map stages",
            ),
            (
                format!("{head}{}{}", row("[\"s\"]", ""), row("[\"t\"]", "")),
                "checkpoint map row",
            ),
        ];
        for (text, field) in invalid {
            let err = CheckpointMap::from_toml(&text).unwrap_err();
            assert!(
                matches!(&err, Error::Invalid { field: f, .. } if *f == field),
                "{text}: {err}"
            );
        }
        let schema = [
            format!("{head}{}", row("[\"s\"]", "note = 1\n")),
            format!("{head}{}", row("[\"s\"]", "").replace("reliable", "exact")),
            row("[\"s\"]", ""),
            format!("{head}{}", row("[\"a b\"]", "")),
        ];
        for text in schema {
            let err = CheckpointMap::from_toml(&text).unwrap_err();
            assert!(matches!(err, Error::Schema { .. }), "{text}: {err}");
        }
    }
}
