//! The support compatibility oracle (docs/design/crosscheck.md §8.3): the support gems PoB's gem
//! selector offers an active skill beside linked supports, which `harness/lua/gen_supports.lua`
//! records and `cargo xtask supports install` commits.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::Error;

/// The corpus, relative to the repository root.
pub const CORPUS: &str = "tests/crosscheck/golden/supports/compat.jsonl";

/// One case of the corpus, with the support gems PoB offers in full.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    /// The record's id, `<skill>|<linked joined by +>`.
    pub id: String,
    /// The active skill's id.
    pub skill: String,
    /// The skill ids of the linked supports, in group order.
    pub linked: Vec<String>,
    /// The ids of the support gems PoB offers, ascending.
    pub supports: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    skill: String,
    linked: Vec<String>,
    added: Vec<String>,
    removed: Vec<String>,
}

/// The cases of the corpus text `text`, in its order: a record with linked supports offers what
/// its skill's record alone offers, plus `added` and less `removed`.
///
/// # Errors
///
/// [`Error::Schema`] for a line that is no record, and [`Error::Invalid`] for a linked record
/// whose skill has no record alone.
pub fn cases(text: &str) -> Result<Vec<Case>, Error> {
    let records = text
        .lines()
        .map(|line| {
            serde_json::from_str::<Record>(line).map_err(|err| Error::Schema {
                what: "supports/compat.jsonl",
                source: err.into(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let alone: BTreeMap<&str, &[String]> = records
        .iter()
        .filter(|record| record.linked.is_empty())
        .map(|record| (record.skill.as_str(), record.added.as_slice()))
        .collect();
    records
        .iter()
        .map(|record| {
            let base = if record.linked.is_empty() {
                &[][..]
            } else {
                alone
                    .get(record.skill.as_str())
                    .ok_or_else(|| Error::Invalid {
                        field: "skill",
                        value: record.skill.clone(),
                    })?
            };
            let mut supports: BTreeSet<&String> = base.iter().chain(&record.added).collect();
            for gem in &record.removed {
                supports.remove(gem);
            }
            Ok(Case {
                id: record.id.clone(),
                skill: record.skill.clone(),
                linked: record.linked.clone(),
                supports: supports.into_iter().cloned().collect(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cases_resolve_a_linked_record_against_its_skill_alone() {
        let text = concat!(
            r#"{"id":"A|","skill":"A","linked":[],"added":["G1","G2"],"removed":[]}"#,
            "\n",
            r#"{"id":"A|S","skill":"A","linked":["S"],"added":["G3"],"removed":["G1"]}"#,
        );
        let cases = cases(text).unwrap();
        let supports: Vec<&[String]> = cases.iter().map(|c| c.supports.as_slice()).collect();
        assert_eq!(supports, [&["G1", "G2"][..], &["G2", "G3"][..]]);
        assert_eq!(cases[1].linked, ["S"]);
    }

    #[test]
    fn cases_reject_an_orphan_or_a_malformed_record() {
        let orphan = r#"{"id":"A|S","skill":"A","linked":["S"],"added":[],"removed":[]}"#;
        assert!(matches!(
            cases(orphan),
            Err(Error::Invalid { field: "skill", .. })
        ));
        let extra = r#"{"id":"A|","skill":"A","linked":[],"added":[],"removed":[],"x":1}"#;
        assert!(matches!(cases(extra), Err(Error::Schema { .. })));
    }
}
