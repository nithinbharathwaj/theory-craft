//! `cargo xtask coverage-check <summary.json>`: applies the per-crate line coverage floors of
//! ADR-0005 §3 to a `cargo llvm-cov --json --summary-only` report.
//!
//! A floored crate with no instrumented lines (a stub with no executable code) is reported as
//! "no code" and passes. Its floor applies from the first PR that adds executable code.
//!
//! Not enforced here yet: the 90% floor for the `modparser` driver and scan (PLAN M2-07), and the
//! 0.5 pp maximum drop versus base, which needs a trusted BASE baseline (PLAN M0-03).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

/// Line coverage floors in percent, keyed by directory under `crates/`. Crates not listed (engine,
/// data, datagen, wasm, cli) are reported but not floored.
const FLOORS: &[(&str, f64)] = &[
    ("core", 90.0),
    ("moddb", 90.0),
    ("luapat", 90.0),
    ("crosscheck", 90.0),
    ("build", 90.0),
    ("modparser", 85.0),
    ("item", 85.0),
];

/// Reads the report at `report` and fails if any floored crate with code is below its floor.
pub fn run(root: &Path, report: &Path) -> Result<()> {
    let text = fs::read_to_string(report)
        .with_context(|| format!("reading coverage report {}", report.display()))?;
    let report: Report = serde_json::from_str(&text).context("parsing llvm-cov JSON report")?;
    let failures = check(&lines_per_crate(root, &report), FLOORS);
    for failure in &failures {
        eprintln!("coverage-check: {failure}");
    }
    ensure!(
        failures.is_empty(),
        "{} crate(s) below their coverage floor",
        failures.len()
    );
    Ok(())
}

#[derive(Deserialize)]
struct Report {
    data: Vec<Export>,
}

#[derive(Deserialize)]
struct Export {
    files: Vec<File>,
}

#[derive(Deserialize)]
struct File {
    filename: String,
    summary: Summary,
}

#[derive(Deserialize)]
struct Summary {
    lines: Lines,
}

/// Instrumented and covered line counts.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
struct Lines {
    count: u64,
    covered: u64,
}

/// Sums line counts per `crates/<dir>`; files outside `crates/` are ignored.
fn lines_per_crate(root: &Path, report: &Report) -> BTreeMap<String, Lines> {
    let mut totals = BTreeMap::<String, Lines>::new();
    for file in report.data.iter().flat_map(|export| &export.files) {
        let Ok(relative) = Path::new(&file.filename).strip_prefix(root) else {
            continue;
        };
        let mut parts = relative.components();
        let (Some(Component::Normal(top)), Some(Component::Normal(dir))) =
            (parts.next(), parts.next())
        else {
            continue;
        };
        if top != "crates" {
            continue;
        }
        let total = totals
            .entry(dir.to_string_lossy().into_owned())
            .or_default();
        total.count += file.summary.lines.count;
        total.covered += file.summary.lines.covered;
    }
    totals
}

/// Prints one line per crate and returns one message per floored crate below its floor.
fn check(totals: &BTreeMap<String, Lines>, floors: &[(&str, f64)]) -> Vec<String> {
    let floor_of = |dir: &str| floors.iter().find(|(d, _)| *d == dir).map(|(_, f)| *f);
    let mut dirs: Vec<&str> = totals.keys().map(String::as_str).collect();
    dirs.extend(
        floors
            .iter()
            .map(|(d, _)| *d)
            .filter(|d| !totals.contains_key(*d)),
    );
    dirs.sort_unstable();

    let mut failures = Vec::new();
    for dir in dirs {
        let lines = totals.get(dir).copied().unwrap_or_default();
        let floor = floor_of(dir);
        let floor_text = floor.map_or_else(|| "not floored".to_owned(), |f| format!("floor {f}%"));
        if lines.count == 0 {
            println!("coverage-check: {dir}: no code ({floor_text})");
            continue;
        }
        let percent = lines.covered as f64 * 100.0 / lines.count as f64;
        println!(
            "coverage-check: {dir}: {percent:.2}% of {} lines ({floor_text})",
            lines.count
        );
        if let Some(floor) = floor.filter(|f| percent < *f) {
            failures.push(format!("{dir}: {percent:.2}% is below the {floor}% floor"));
        }
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(files: &[(&str, u64, u64)]) -> Report {
        let files = files
            .iter()
            .map(|(name, count, covered)| File {
                filename: (*name).to_owned(),
                summary: Summary {
                    lines: Lines {
                        count: *count,
                        covered: *covered,
                    },
                },
            })
            .collect();
        Report {
            data: vec![Export { files }],
        }
    }

    fn failures(files: &[(&str, u64, u64)]) -> Vec<String> {
        check(
            &lines_per_crate(Path::new("/ws"), &report(files)),
            &[("core", 90.0), ("item", 85.0)],
        )
    }

    #[test]
    fn sums_files_per_crate_and_ignores_other_paths() {
        let totals = lines_per_crate(
            Path::new("/ws"),
            &report(&[
                ("/ws/crates/core/src/a.rs", 10, 9),
                ("/ws/crates/core/src/b/c.rs", 30, 20),
                ("/ws/xtask/src/main.rs", 5, 0),
                ("/elsewhere/crates/core/src/x.rs", 5, 0),
            ]),
        );
        let expected = Lines {
            count: 40,
            covered: 29,
        };
        assert_eq!(totals, BTreeMap::from([("core".to_owned(), expected)]));
    }

    #[test]
    fn crates_without_code_pass() {
        assert!(failures(&[]).is_empty());
        assert!(failures(&[("/ws/crates/core/src/lib.rs", 0, 0)]).is_empty());
    }

    #[test]
    fn floor_is_inclusive() {
        assert!(failures(&[("/ws/crates/core/src/lib.rs", 10, 9)]).is_empty());
        assert!(failures(&[("/ws/crates/item/src/lib.rs", 20, 17)]).is_empty());
    }

    #[test]
    fn crate_below_floor_fails() {
        let found = failures(&[
            ("/ws/crates/core/src/lib.rs", 100, 89),
            ("/ws/crates/item/src/lib.rs", 100, 90),
        ]);
        assert_eq!(found, ["core: 89.00% is below the 90% floor"]);
    }

    #[test]
    fn unfloored_crate_never_fails() {
        assert!(failures(&[("/ws/crates/engine/src/lib.rs", 100, 0)]).is_empty());
    }
}
