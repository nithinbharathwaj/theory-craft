//! `tests/crosscheck/fixtures-inventory/fixtures.toml`: every fixture, its level and status, and
//! whether its trace captures state (docs/design/crosscheck.md §4.1).

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use crate::harness::scripts::is_id;

const PATH: &str = "tests/crosscheck/fixtures-inventory/fixtures.toml";

/// The fixture inventory.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Inventory {
    schema: String,
    #[serde(rename = "fixture", default)]
    fixtures: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    level: Level,
    status: Status,
    reason: Option<String>,
    #[serde(default)]
    trace_state: bool,
}

/// What the trace of a fixture captures at the injection points (crosscheck §4.1, §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TraceState {
    /// Output only, at every point: the trace is `trace.v1`.
    OutputOnly,
    /// The state each point lists: the trace is `trace.v2` when a point lists more than output.
    Listed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
enum Level {
    L4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Active,
    Retired,
}

impl Inventory {
    /// Reads and checks the repository's inventory.
    pub(crate) fn load(root: &Path) -> Result<Self> {
        let text =
            fs::read_to_string(root.join(PATH)).with_context(|| format!("reading {PATH}"))?;
        Self::parse(&text).with_context(|| format!("parsing {PATH}"))
    }

    fn parse(text: &str) -> Result<Self> {
        let inventory: Self = toml::from_str(text)?;
        ensure!(
            inventory.schema == "fixtures.v1",
            "unknown schema {:?}",
            inventory.schema
        );
        let mut ids = BTreeSet::new();
        for entry in &inventory.fixtures {
            let id = &entry.id;
            ensure!(is_id(id), "{id:?} is not a valid fixture id");
            ensure!(ids.insert(id), "{id} is listed twice");
            match (entry.status, &entry.reason) {
                (Status::Active, Some(_)) => bail!("{id}: an active fixture has no reason"),
                (Status::Retired, None) => bail!("{id}: a retired fixture needs a reason"),
                (Status::Retired, Some(reason)) if reason.trim().is_empty() => {
                    bail!("{id}: a retired fixture needs a reason")
                }
                _ => {}
            }
        }
        Ok(inventory)
    }

    /// The ids of the active L4 fixtures, in byte order.
    pub(crate) fn active_l4(&self) -> BTreeSet<&str> {
        self.fixtures
            .iter()
            .filter(|entry| entry.level == Level::L4 && entry.status == Status::Active)
            .map(|entry| entry.id.as_str())
            .collect()
    }

    /// What the trace of the fixture `id` captures: the listed state only if the inventory opts
    /// it in with `trace_state = true`.
    pub(crate) fn trace_state(&self, id: &str) -> TraceState {
        let listed = self
            .fixtures
            .iter()
            .any(|entry| entry.id == id && entry.trace_state);
        if listed {
            TraceState::Listed
        } else {
            TraceState::OutputOnly
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, status: &str, reason: Option<&str>) -> String {
        let reason = reason.map_or(String::new(), |r| format!("reason = {r:?}\n"));
        format!("[[fixture]]\nid = {id:?}\nlevel = \"L4\"\nstatus = {status:?}\n{reason}")
    }

    fn inventory(entries: &[String]) -> String {
        format!("schema = \"fixtures.v1\"\n{}", entries.join("\n"))
    }

    #[test]
    fn active_l4_lists_active_fixtures_in_id_order() {
        let text = inventory(&[
            entry("b-l1", "active", None),
            entry("c-l1", "retired", Some("superseded")),
            entry("a-l1", "active", None),
        ]);
        let parsed = Inventory::parse(&text).unwrap();
        assert_eq!(
            parsed.active_l4().into_iter().collect::<Vec<_>>(),
            ["a-l1", "b-l1"]
        );
    }

    #[test]
    fn trace_state_is_listed_only_for_fixtures_that_opt_in() {
        let text = inventory(&[
            format!("{}trace_state = true\n", entry("a-l1", "active", None)),
            format!("{}trace_state = false\n", entry("b-l1", "active", None)),
            entry("c-l1", "active", None),
        ]);
        let parsed = Inventory::parse(&text).unwrap();
        assert_eq!(parsed.trace_state("a-l1"), TraceState::Listed);
        for id in ["b-l1", "c-l1", "missing-l1"] {
            assert_eq!(parsed.trace_state(id), TraceState::OutputOnly, "{id}");
        }
        let wrong = format!("{}trace_state = \"yes\"\n", entry("a", "active", None));
        assert!(Inventory::parse(&inventory(&[wrong])).is_err());
    }

    #[test]
    fn parse_rejects_inconsistent_entries() {
        let cases = [
            (
                "duplicate id",
                inventory(&[entry("a", "active", None), entry("a", "active", None)]),
            ),
            (
                "retired without reason",
                inventory(&[entry("a", "retired", None)]),
            ),
            (
                "retired with blank reason",
                inventory(&[entry("a", "retired", Some(" "))]),
            ),
            (
                "active with reason",
                inventory(&[entry("a", "active", Some("x"))]),
            ),
            ("invalid id", inventory(&[entry("A/b", "active", None)])),
            ("unknown status", inventory(&[entry("a", "paused", None)])),
            (
                "unknown level",
                inventory(&[entry("a", "active", None).replace("L4", "L9")]),
            ),
            (
                "unknown field",
                inventory(&[format!("{}extra = 1\n", entry("a", "active", None))]),
            ),
            (
                "wrong schema",
                inventory(&[]).replace("fixtures.v1", "fixtures.v2"),
            ),
        ];
        for (case, text) in cases {
            assert!(Inventory::parse(&text).is_err(), "{case}");
        }
    }

    #[test]
    fn committed_inventory_lists_the_committed_l4_fixtures() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let inventory = Inventory::load(&root).unwrap();
        for id in inventory.active_l4() {
            let fixture = root.join(format!("tests/crosscheck/fixtures/L4/{id}.toml"));
            assert!(fixture.is_file(), "{id}");
        }
        assert!(inventory.active_l4().contains("empty-warrior-l1"));
        assert!(inventory.active_l4().contains("empty-sorceress-l90"));
    }
}
