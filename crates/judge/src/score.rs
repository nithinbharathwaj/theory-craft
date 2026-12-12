//! `score.json`: pass counts per mode and level for one commit, the line the scoreboard appends
//! to `history.jsonl` (docs/design/crosscheck.md §9.8, ADR-0003 §10).

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde::ser::SerializeMap as _;

use crate::Error;
use crate::driver::check_hex;
use crate::inventory::Sha256;
use crate::records::{Level, Mode, Records, Status};

/// Whether a record with `status` is a failure to work on: anything but `PASS`, `SKIP` and
/// `EXCLUDED`.
#[must_use]
pub fn is_failure(status: Status) -> bool {
    !matches!(status, Status::Pass | Status::Skip | Status::Excluded)
}

/// The score of one commit's records, by mode and level. `production` records are never a pass
/// metric and are left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Score {
    commit: String,
    comparator: Sha256,
    groups: BTreeMap<(Mode, Level), Group>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Group {
    statuses: BTreeMap<Status, usize>,
    items: BTreeSet<String>,
    failing_items: BTreeSet<String>,
}

impl Score {
    /// Scores `records` of commit `commit`, 40 lowercase hex digits, judged by the comparator
    /// build whose hash is `comparator`.
    ///
    /// Spec: crosscheck.md §9.8.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] for a commit that is not 40 lowercase hex digits.
    pub fn new(commit: &str, comparator: Sha256, records: &Records) -> Result<Self, Error> {
        check_hex("commit", commit, 40)?;
        let mut groups: BTreeMap<_, Group> = BTreeMap::new();
        for (key, status) in records.iter() {
            if key.mode == Mode::Production {
                continue;
            }
            let group = groups.entry((key.mode, key.level)).or_default();
            let count = group.statuses.entry(status).or_default();
            *count = count.saturating_add(1);
            group.items.insert(key.item.as_str().to_owned());
            if is_failure(status) {
                group.failing_items.insert(key.item.as_str().to_owned());
            }
        }
        Ok(Self {
            commit: commit.to_owned(),
            comparator,
            groups,
        })
    }

    /// `score.json`: one compact JSON line ending in a line feed, every status counted, zeros
    /// included, in [`Status::ALL`] order.
    ///
    /// Spec: crosscheck.md §9.8.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "the score holds only strings, numbers and sequences"
    )]
    pub fn to_json(&self) -> String {
        let groups = (self.groups.iter())
            .map(|((mode, level), group)| GroupJson {
                mode: mode.as_str(),
                level: level.as_str(),
                records: group.statuses.values().sum(),
                statuses: Counts(&group.statuses),
                items: group.items.len(),
                items_passing: group.items.len().saturating_sub(group.failing_items.len()),
            })
            .collect();
        let json = Json {
            schema: "score.v1",
            commit: &self.commit,
            comparator: self.comparator.to_string(),
            groups,
        };
        // INVARIANT: strings, numbers, sequences and structs of them always serialize.
        let mut line = serde_json::to_string(&json).expect("the score serializes");
        line.push('\n');
        line
    }
}

#[derive(Serialize)]
struct Json<'a> {
    schema: &'static str,
    commit: &'a str,
    comparator: String,
    groups: Vec<GroupJson<'a>>,
}

#[derive(Serialize)]
struct GroupJson<'a> {
    mode: &'static str,
    level: &'static str,
    records: usize,
    statuses: Counts<'a>,
    items: usize,
    items_passing: usize,
}

/// A count per status, every status in [`Status::ALL`] order.
struct Counts<'a>(&'a BTreeMap<Status, usize>);

impl Serialize for Counts<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(Status::ALL.len()))?;
        for status in Status::ALL {
            map.serialize_entry(status.as_str(), &self.0.get(status).copied().unwrap_or(0))?;
        }
        map.end()
    }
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

    #[test]
    fn the_commit_must_be_a_full_lowercase_sha() {
        let digest = Sha256::of(b"comparator");
        let records = Records::default();
        assert!(Score::new(&"0".repeat(40), digest, &records).is_ok());
        for bad in ["0".repeat(39), "A".repeat(40), String::new()] {
            assert!(Score::new(&bad, digest, &records).is_err(), "{bad:?}");
        }
    }
}
