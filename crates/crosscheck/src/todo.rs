//! `todo.jsonl`: the failing records grouped into clusters by where attribution places them,
//! ranked by how many records each holds (docs/design/crosscheck.md §9.8, ADR-0003 §10).

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::attribution::{Attribution, Name};
use crate::inventory::ItemRef;
use crate::records::{Actor, Assertion, Mode, RecordKey, Records, Status};
use crate::report::Attributions;

/// The most example records one cluster line lists.
pub const EXAMPLES: usize = 5;

/// Where a failing record is attributed.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    /// Its fixture's first divergence, of the record's actor: our checkpoint and its stages.
    Checkpoint {
        /// Our checkpoint.
        checkpoint: Name,
        /// The row's stages.
        stages: Vec<Name>,
    },
    /// Candidate stages: of a diverging candidate pair, or of the key's declared writers.
    Candidates(Vec<Name>),
    /// No attribution places it.
    Unattributed,
}

/// The failing records that share a [`Target`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cluster {
    /// Where its records are attributed.
    pub target: Target,
    /// Its records, in key order.
    pub records: BTreeSet<RecordKey>,
}

/// Whether a record with `status` is a failure to work on: anything but `PASS`, `SKIP` and
/// `EXCLUDED`.
#[must_use]
pub fn is_failure(status: Status) -> bool {
    !matches!(status, Status::Pass | Status::Skip | Status::Excluded)
}

/// The clusters of the failing records of `records`, `production` ones excepted, ranked by
/// record count, most first, ties in [`Target`] order.
///
/// Spec: crosscheck.md §9.8.
#[must_use]
pub fn clusters(records: &Records, attributions: &Attributions) -> Vec<Cluster> {
    let mut groups: BTreeMap<Target, BTreeSet<RecordKey>> = BTreeMap::new();
    let failing = records
        .iter()
        .filter(|(key, status)| key.mode != Mode::Production && is_failure(*status));
    for (key, _) in failing {
        let item = ItemRef {
            level: key.level,
            id: key.item.clone(),
        };
        let target = attributions
            .get(&(key.mode, item))
            .map_or(Target::Unattributed, |a| {
                target(a, key.actor, &key.assertion)
            });
        groups.entry(target).or_default().insert(key.clone());
    }
    let mut clusters: Vec<Cluster> = groups
        .into_iter()
        .map(|(target, records)| Cluster { target, records })
        .collect();
    clusters.sort_by_key(|cluster| std::cmp::Reverse(cluster.records.len()));
    clusters
}

fn target(attribution: &Attribution, actor: Actor, assertion: &Assertion) -> Target {
    if let Some(first) = attribution.first.as_ref().filter(|d| d.actor == actor) {
        return Target::Checkpoint {
            checkpoint: first.ours.point.clone(),
            stages: first.stages.clone(),
        };
    }
    let Assertion::Path(path) = assertion else {
        return Target::Unattributed;
    };
    let diverging = (attribution.candidates.iter())
        .find(|d| d.actor == actor && d.paths.contains_key(path))
        .map(|d| d.stages.clone());
    let declared = (attribution.unmapped.iter())
        .find(|c| c.actor == actor && c.path == *path && !c.stages.is_empty())
        .map(|c| c.stages.clone());
    diverging
        .or(declared)
        .map_or(Target::Unattributed, Target::Candidates)
}

/// `todo.jsonl`: one compact JSON line per cluster, in rank order, each ending in a line feed.
///
/// Spec: crosscheck.md §9.8.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "a line holds only strings, numbers and sequences"
)]
pub fn to_jsonl(clusters: &[Cluster]) -> String {
    let mut out = String::new();
    for (index, cluster) in clusters.iter().enumerate() {
        let (target, checkpoint, stages) = match &cluster.target {
            Target::Checkpoint { checkpoint, stages } => {
                ("checkpoint", Some(checkpoint.as_str()), names(stages))
            }
            Target::Candidates(stages) => ("candidates", None, names(stages)),
            Target::Unattributed => ("unattributed", None, Vec::new()),
        };
        let items: BTreeSet<(&str, &str, &str)> = (cluster.records.iter())
            .map(|key| (key.mode.as_str(), key.level.as_str(), key.item.as_str()))
            .collect();
        let line = Line {
            rank: index.saturating_add(1),
            target,
            checkpoint,
            stages,
            records: cluster.records.len(),
            items: items.len(),
            examples: (cluster.records.iter().take(EXAMPLES))
                .map(crate::report::record)
                .collect(),
        };
        // INVARIANT: strings, numbers, sequences and structs of them always serialize.
        out.push_str(&serde_json::to_string(&line).expect("a cluster line serializes"));
        out.push('\n');
    }
    out
}

fn names(names: &[Name]) -> Vec<&str> {
    names.iter().map(Name::as_str).collect()
}

#[derive(Serialize)]
struct Line<'a> {
    rank: usize,
    target: &'static str,
    checkpoint: Option<&'a str>,
    stages: Vec<&'a str>,
    records: usize,
    items: usize,
    examples: Vec<crate::report::RecordJson<'a>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pass_skip_and_excluded_are_not_failures() {
        for status in Status::ALL {
            let expected = !matches!(status, Status::Pass | Status::Skip | Status::Excluded);
            assert_eq!(is_failure(*status), expected, "{status}");
        }
    }
}
