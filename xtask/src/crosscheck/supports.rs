//! `cargo xtask supports install`: checks the support compatibility oracle that `gen_supports`
//! writes and copies it into the goldens. `crosscheck manifest` then records it.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use super::GOLDEN_DIR;
use super::regen::write_new;
use crate::harness::check_destination;

/// Where the `gen_supports` script streams its outputs, relative to the repository root.
const CACHE: &str = ".cache/harness/gen_supports";

/// One record of `compat.jsonl`, as `harness/lua/gen_supports.lua` describes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    skill: String,
    linked: Vec<String>,
    added: Vec<String>,
    removed: Vec<String>,
}

/// The counts `summary.json` holds.
#[derive(Debug, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    records: usize,
    alone: usize,
    linked: usize,
    adders: usize,
    families: usize,
}

/// Checks the cached `compat.jsonl` against its summary and installs it as
/// `tests/crosscheck/golden/supports/compat.jsonl`.
pub(super) fn install(root: &Path) -> Result<()> {
    let cache = root.join(CACHE);
    let read = |name: &str| {
        let path = cache.join(name);
        fs::read_to_string(&path).with_context(|| {
            format!(
                "reading {} (run `cargo xtask harness run gen_supports` first)",
                path.display()
            )
        })
    };
    let records = read("compat.jsonl")?;
    let summary: Summary =
        serde_json::from_str(&read("summary.json")?).context("reading the supports summary")?;
    let (counted, linked) = tally(&records)?;
    ensure!(
        (counted, linked) == (summary.records, summary.linked)
            && summary.alone + summary.linked == summary.records,
        "compat.jsonl does not hold the counts of summary.json"
    );
    let dest = format!("{GOLDEN_DIR}/supports/compat.jsonl");
    check_destination(root, &dest)?;
    write_new(root, &dest, records.as_bytes())
}

/// The number of records `text` holds and of those with linked supports. Ids must ascend
/// strictly and name their skill and linked supports; each linked record's skill must have a
/// record alone, and the lists of gem ids must ascend.
fn tally(text: &str) -> Result<(usize, usize)> {
    let mut alone = BTreeSet::new();
    let mut linked = Vec::new();
    let mut last: Option<String> = None;
    let mut count = 0;
    for (n, line) in (1..).zip(text.lines()) {
        let record: Record =
            serde_json::from_str(line).with_context(|| format!("compat.jsonl:{n}"))?;
        let id = format!("{}|{}", record.skill, record.linked.join("+"));
        ensure!(record.id == id, "compat.jsonl:{n}: id is not {id:?}");
        ensure!(
            last.as_ref().is_none_or(|last| *last < record.id),
            "compat.jsonl:{n}: record {} is out of order",
            record.id
        );
        for list in [&record.added, &record.removed] {
            ensure!(
                list.is_sorted_by(|a, b| a < b),
                "compat.jsonl:{n}: gem ids do not ascend"
            );
        }
        if record.linked.is_empty() {
            ensure!(
                record.removed.is_empty(),
                "compat.jsonl:{n}: a skill alone removes nothing"
            );
            alone.insert(record.skill);
        } else {
            linked.push((n, record.skill));
        }
        last = Some(record.id);
        count += 1;
    }
    for (n, skill) in &linked {
        ensure!(
            alone.contains(skill),
            "compat.jsonl:{n}: {skill} has no record alone"
        );
    }
    Ok((count, linked.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALONE: &str = r#"{"id":"A|","skill":"A","linked":[],"added":["G1","G2"],"removed":[]}"#;
    const LINKED: &str = r#"{"id":"A|S","skill":"A","linked":["S"],"added":[],"removed":["G1"]}"#;

    #[test]
    fn tally_counts_records_and_linked_cases() {
        assert_eq!(tally(&format!("{ALONE}\n{LINKED}\n")).unwrap(), (2, 1));
    }

    #[test]
    fn tally_rejects_bad_order_ids_lists_and_orphans() {
        let cases = [
            (format!("{LINKED}\n{ALONE}\n"), "out of order"),
            (LINKED.to_owned(), "no record alone"),
            (ALONE.replace("\"A|\"", "\"B|\""), "id is not"),
            (
                ALONE.replace(r#""G1","G2""#, r#""G2","G1""#),
                "do not ascend",
            ),
            (
                ALONE.replace(r#""removed":[]"#, r#""removed":["G3"]"#),
                "removes nothing",
            ),
            (
                ALONE.replace(r#""removed":[]"#, r#""removed":[],"x":1"#),
                "compat.jsonl:1",
            ),
        ];
        for (text, want) in cases {
            let err = format!("{:#}", tally(&text).unwrap_err());
            assert!(err.contains(want), "{err}");
        }
    }

    #[test]
    fn install_writes_the_records_its_summary_counts() {
        let dir = tempfile::TempDir::new().unwrap();
        let cache = dir.path().join(CACHE);
        fs::create_dir_all(&cache).unwrap();
        let records = format!("{ALONE}\n{LINKED}\n");
        fs::write(cache.join("compat.jsonl"), &records).unwrap();
        let summary = r#"{"adders":1,"alone":1,"families":0,"linked":1,"records":2}"#;
        fs::write(cache.join("summary.json"), summary).unwrap();
        install(dir.path()).unwrap();
        let installed = dir.path().join(GOLDEN_DIR).join("supports/compat.jsonl");
        assert_eq!(fs::read_to_string(installed).unwrap(), records);
        fs::write(
            cache.join("summary.json"),
            summary.replace("\"linked\":1", "\"linked\":2"),
        )
        .unwrap();
        assert!(install(dir.path()).is_err());
    }
}
