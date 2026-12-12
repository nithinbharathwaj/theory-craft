//! `score.json`: pass counts per mode and level for one commit, the line the scoreboard appends
//! to `history.jsonl` (docs/design/crosscheck.md §9.8, ADR-0003 §10).

use std::collections::{BTreeMap, BTreeSet};

use serde::ser::SerializeMap as _;
use serde::{Deserialize, Serialize};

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
    items: usize,
    items_passing: usize,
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
        type Items<'a> = (BTreeSet<&'a str>, BTreeSet<&'a str>);
        let mut groups: BTreeMap<_, (BTreeMap<Status, usize>, Items<'_>)> = BTreeMap::new();
        for (key, status) in records.iter() {
            if key.mode == Mode::Production {
                continue;
            }
            let (statuses, (items, failing)) = groups.entry((key.mode, key.level)).or_default();
            let count = statuses.entry(status).or_default();
            *count = count.saturating_add(1);
            items.insert(key.item.as_str());
            if is_failure(status) {
                failing.insert(key.item.as_str());
            }
        }
        let groups = (groups.into_iter())
            .map(|(at, (statuses, (items, failing)))| {
                let group = Group {
                    statuses,
                    items: items.len(),
                    items_passing: items.len().saturating_sub(failing.len()),
                };
                (at, group)
            })
            .collect();
        Ok(Self {
            commit: commit.to_owned(),
            comparator,
            groups,
        })
    }

    /// The score a `score.json` line holds, as [`Score::to_json`] writes it: `score.v1`, no
    /// unknown field, every status of every group counted once, groups in order and none of
    /// mode `production`, and counts that agree.
    ///
    /// Spec: crosscheck.md §9.8.
    ///
    /// # Errors
    ///
    /// [`Error::Schema`] for a line that does not parse as `score.v1`, [`Error::Invalid`] for a
    /// field outside its form or counts that disagree.
    pub fn parse(line: &str) -> Result<Self, Error> {
        let schema = |source: serde_json::Error| Error::Schema {
            what: "score.json",
            source: Box::new(source),
        };
        let parsed: Parsed = serde_json::from_str(line).map_err(schema)?;
        if parsed.schema != "score.v1" {
            return Err(Error::invalid("schema", &parsed.schema));
        }
        check_hex("commit", &parsed.commit, 40)?;
        let comparator: Sha256 = parsed.comparator.parse()?;
        let mut groups = BTreeMap::new();
        for group in parsed.groups {
            let at: (Mode, Level) = (group.mode.parse()?, group.level.parse()?);
            if at.0 == Mode::Production {
                return Err(Error::invalid("mode", &group.mode));
            }
            if groups.last_key_value().is_some_and(|(last, _)| *last >= at) {
                return Err(Error::invalid("group order", &group.mode));
            }
            let mut statuses = BTreeMap::new();
            for (name, count) in group.statuses {
                statuses.insert(name.parse::<Status>()?, count);
            }
            let sum = statuses
                .values()
                .try_fold(0_usize, |sum, n| sum.checked_add(*n));
            if statuses.len() != Status::ALL.len()
                || sum != Some(group.records)
                || group.items_passing > group.items
            {
                return Err(Error::invalid("group counts", &group.mode));
            }
            statuses.retain(|_, count| *count > 0);
            let group = Group {
                statuses,
                items: group.items,
                items_passing: group.items_passing,
            };
            groups.insert(at, group);
        }
        Ok(Self {
            commit: parsed.commit,
            comparator,
            groups,
        })
    }

    /// The commit the score is of.
    #[must_use]
    pub fn commit(&self) -> &str {
        &self.commit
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
                items: group.items,
                items_passing: group.items_passing,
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Parsed {
    schema: String,
    commit: String,
    comparator: String,
    groups: Vec<ParsedGroup>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ParsedGroup {
    mode: String,
    level: String,
    records: usize,
    statuses: BTreeMap<String, usize>,
    items: usize,
    items_passing: usize,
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
    fn parse_reads_back_what_to_json_writes_and_nothing_else() {
        let mut records = Records::default();
        for (item, status) in [
            ("a", Status::Pass),
            ("b", Status::Fail),
            ("b", Status::Skip),
        ] {
            let assertion = if status == Status::Skip {
                "/Mana"
            } else {
                "/Life"
            };
            let key = crate::records::RecordKey {
                mode: Mode::Oracle,
                level: Level::L4,
                item: item.parse().unwrap(),
                actor: crate::records::Actor::Player,
                assertion: assertion.parse().unwrap(),
            };
            records.insert(key, status).unwrap();
        }
        let score = Score::new(&"d".repeat(40), Sha256::of(b"comparator"), &records).unwrap();
        let line = score.to_json();
        let parsed = Score::parse(&line).unwrap();
        assert_eq!(parsed, score);
        assert_eq!(parsed.to_json(), line);
        assert_eq!(parsed.commit(), "d".repeat(40));
        let bad = [
            line.replace("score.v1", "score.v2"),
            line.replace("\"groups\"", "\"extra\":1,\"groups\""),
            line.replace("\"items_passing\":1", "\"items_passing\":1,\"x\":0"),
            line.replace("\"records\":3", "\"records\":4"),
            line.replace("\"items_passing\":1", "\"items_passing\":3"),
            line.replace(",\"ERROR\":0", ""),
            line.replace("\"oracle\"", "\"production\""),
            line.replace(&"d".repeat(40), "D"),
        ];
        for bad in bad {
            assert_ne!(bad, line);
            assert!(Score::parse(&bad).is_err(), "{bad}");
        }
        let group = line
            .split("\"groups\":[")
            .nth(1)
            .unwrap()
            .trim_end()
            .trim_end_matches("]}");
        let twice = line.replace(group, &format!("{group},{group}"));
        assert!(Score::parse(&twice).is_err(), "{twice}");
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
