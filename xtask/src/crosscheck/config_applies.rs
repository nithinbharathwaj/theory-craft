//! `cargo xtask config-applies install`: checks the config option apply oracle that
//! `gen_config_applies` writes and copies it into the goldens (PLAN M5-23). `crosscheck manifest`
//! then records it.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;

use super::GOLDEN_DIR;
use super::regen::write_new;
use crate::harness::check_destination;

const CACHE: &str = ".cache/harness/gen_config_applies";

/// One line of `applies.jsonl`: the mods the apply of `key` adds for `value`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    key: String,
    value: Value,
    player: Vec<Value>,
    enemy: Vec<Value>,
}

/// `summary.json`: the counts of records, of options and of records adding no mod.
#[derive(Debug, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    records: usize,
    options: usize,
    empty: usize,
}

/// Copies the cached `applies.jsonl` into the goldens once it matches `summary.json`.
///
/// Errors when a cache file is missing, a record is malformed or the counts differ.
pub(super) fn install(root: &Path) -> Result<()> {
    let cache = root.join(CACHE);
    let read = |name: &str| {
        let path = cache.join(name);
        fs::read_to_string(&path).with_context(|| {
            format!(
                "reading {} (run `cargo xtask harness run gen_config_applies` first)",
                path.display()
            )
        })
    };
    let records = read("applies.jsonl")?;
    let summary: Summary = serde_json::from_str(&read("summary.json")?)
        .context("reading the config applies summary")?;
    ensure!(
        tally(&records)? == summary,
        "applies.jsonl does not hold the counts of summary.json"
    );
    let dest = format!("{GOLDEN_DIR}/config/applies.jsonl");
    check_destination(root, &dest)?;
    write_new(root, &dest, records.as_bytes())
}

/// The counts of the records `text`. Each id must be `<key>|<value>` and unique, and each key's
/// records must be consecutive.
fn tally(text: &str) -> Result<Summary> {
    let mut summary = Summary::default();
    let (mut ids, mut keys) = (BTreeSet::new(), BTreeSet::new());
    let mut last: Option<String> = None;
    for (n, line) in (1..).zip(text.lines()) {
        let record: Record =
            serde_json::from_str(line).with_context(|| format!("applies.jsonl:{n}"))?;
        let id = format!("{}|{}", record.key, record.value);
        ensure!(record.id == id, "applies.jsonl:{n}: id is not {id:?}");
        ensure!(ids.insert(record.id), "applies.jsonl:{n}: {id} is repeated");
        if last.as_deref() != Some(&*record.key) {
            ensure!(
                keys.insert(record.key.clone()),
                "applies.jsonl:{n}: the records of {} are apart",
                record.key
            );
            last = Some(record.key);
        }
        summary.records += 1;
        summary.empty += usize::from(record.player.is_empty() && record.enemy.is_empty());
    }
    summary.options = keys.len();
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A1: &str = r#"{"id":"a|1","key":"a","value":1,"player":[{"name":"X"}],"enemy":[]}"#;
    const A2: &str = r#"{"id":"a|2","key":"a","value":2,"player":[],"enemy":[]}"#;
    const B: &str = r#"{"id":"b|true","key":"b","value":true,"player":[],"enemy":[{}]}"#;

    #[test]
    fn tally_counts_records_options_and_empty_records() {
        let want = Summary {
            records: 3,
            options: 2,
            empty: 1,
        };
        assert_eq!(tally(&format!("{A1}\n{A2}\n{B}\n")).unwrap(), want);
    }

    #[test]
    fn tally_rejects_bad_ids_repeats_split_options_and_unknown_fields() {
        let cases = [
            (A1.replace("\"a|1\"", "\"a|2\""), "id is not"),
            (format!("{A1}\n{A1}\n"), "repeated"),
            (format!("{A1}\n{B}\n{A2}\n"), "apart"),
            (
                A1.replace(r#""enemy":[]"#, r#""enemy":[],"x":1"#),
                "applies.jsonl:1",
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
        let records = format!("{A1}\n{B}\n");
        fs::write(cache.join("applies.jsonl"), &records).unwrap();
        let summary = r#"{"empty":0,"options":2,"records":2}"#;
        fs::write(cache.join("summary.json"), summary).unwrap();
        install(dir.path()).unwrap();
        let installed = dir.path().join(GOLDEN_DIR).join("config/applies.jsonl");
        assert_eq!(fs::read_to_string(installed).unwrap(), records);
        fs::write(
            cache.join("summary.json"),
            summary.replace("\"empty\":0", "\"empty\":1"),
        )
        .unwrap();
        assert!(install(dir.path()).is_err());
    }
}
