//! `cargo xtask coverage-check <summary.json>`: applies the per-crate line coverage floors of
//! ADR-0005 §3 to a `cargo llvm-cov --json --summary-only` report.
//!
//! A floored crate with no instrumented lines (a stub with no executable code) is reported as
//! "no code" and passes. Its floor applies from the first PR that adds executable code.
//!
//! The 0.5 pp maximum drop versus BASE is applied by the `crosscheck-gate` workflow's `evaluate`
//! job ([`deltas`]), which measures BASE itself. Not enforced yet: the 90% floor for the
//! `modparser` driver and scan (PLAN M2-07).

use std::collections::BTreeMap;
use std::fs::{self, File as FsFile};
use std::path::{Component, Path};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use tc_crosscheck::driver::read_capped;

/// The largest coverage report [`read`] accepts.
pub const REPORT_CAP: u64 = 32 << 20;

/// The largest per-crate line count [`read`] accepts, which keeps [`Delta::dropped`] exact.
const MAX_CRATE_LINES: u64 = 1 << 32;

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
    let failures = check(&lines_per_crate(root, &report)?, FLOORS);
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
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Lines {
    /// Instrumented lines.
    pub count: u64,
    /// Instrumented lines that ran.
    pub covered: u64,
}

impl Lines {
    /// Line coverage in hundredths of a percent, rounded down; `None` with no instrumented line.
    fn basis_points(self) -> Option<u128> {
        (self.count > 0).then(|| u128::from(self.covered) * 10_000 / u128::from(self.count))
    }
}

/// A floored crate's line coverage at BASE and in the PR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delta {
    /// The crate's directory under `crates/`.
    pub dir: &'static str,
    /// Line counts at BASE.
    pub base: Lines,
    /// Line counts in the PR.
    pub candidate: Lines,
}

impl Delta {
    /// Whether line coverage dropped by more than 0.5 percentage points. A drop of exactly
    /// 0.5 pp passes. Computed in integers, `cc/cn < bc/bn - 1/200` being
    /// `200·bc·cn > 200·cc·bn + bn·cn`; exact for the counts [`read`] accepts.
    #[must_use]
    pub fn dropped(&self) -> bool {
        let (base, candidate) = (self.base, self.candidate);
        let [bc, bn, cc, cn] =
            [base.covered, base.count, candidate.covered, candidate.count].map(u128::from);
        let product = |a: u128, b: u128| a.saturating_mul(b).saturating_mul(200);
        product(bc, cn) > product(cc, bn).saturating_add(bn.saturating_mul(cn))
    }

    /// `"<base>% → <PR>%"`, each to two decimals, or `no code`.
    #[must_use]
    pub fn describe(&self) -> String {
        let percent = |lines: Lines| {
            lines.basis_points().map_or_else(
                || "no code".to_owned(),
                |p| format!("{}.{:02}%", p / 100, p % 100),
            )
        };
        format!("{} → {}", percent(self.base), percent(self.candidate))
    }
}

/// Reads the `cargo llvm-cov --json --summary-only` report at `path` (at most [`REPORT_CAP`]
/// bytes) and sums its lines per crate. Rejects a file with more covered than instrumented
/// lines, and a crate total above 2^32 lines.
pub fn read(root: &Path, path: &Path) -> Result<BTreeMap<String, Lines>> {
    let file = FsFile::open(path).with_context(|| format!("opening {}", path.display()))?;
    let bytes = read_capped("coverage report", file, REPORT_CAP)?;
    let report: Report = serde_json::from_slice(&bytes).context("parsing llvm-cov JSON report")?;
    lines_per_crate(root, &report)
}

/// The floored crates that have code at BASE, with their counts at BASE and in the PR. A crate
/// absent from `candidate` has no code there.
#[must_use]
pub fn deltas(base: &BTreeMap<String, Lines>, candidate: &BTreeMap<String, Lines>) -> Vec<Delta> {
    FLOORS
        .iter()
        .filter_map(|(dir, _)| {
            let base = base.get(*dir).copied().filter(|lines| lines.count > 0)?;
            let candidate = candidate.get(*dir).copied().unwrap_or_default();
            Some(Delta {
                dir,
                base,
                candidate,
            })
        })
        .collect()
}

/// Sums line counts per `crates/<dir>`; files outside `crates/` are ignored.
fn lines_per_crate(root: &Path, report: &Report) -> Result<BTreeMap<String, Lines>> {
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
        let lines = file.summary.lines;
        ensure!(
            lines.covered <= lines.count,
            "a file has {} covered of {} lines",
            lines.covered,
            lines.count
        );
        let total = totals
            .entry(dir.to_string_lossy().into_owned())
            .or_default();
        total.count = total.count.saturating_add(lines.count);
        total.covered = total.covered.saturating_add(lines.covered);
        ensure!(
            total.count <= MAX_CRATE_LINES,
            "a crate has more than {MAX_CRATE_LINES} lines"
        );
    }
    Ok(totals)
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
            &lines_per_crate(Path::new("/ws"), &report(files)).unwrap(),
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
        )
        .unwrap();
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

    fn lines(count: u64, covered: u64) -> Lines {
        Lines { count, covered }
    }

    fn delta(base: Lines, candidate: Lines) -> Delta {
        Delta {
            dir: "core",
            base,
            candidate,
        }
    }

    #[test]
    fn delta_dropped_fails_only_above_half_a_point() {
        let base = lines(1000, 950);
        let cases = [
            ("same coverage", lines(1000, 950), false),
            ("exactly 0.5 pp lower", lines(1000, 945), false),
            ("0.6 pp lower", lines(1000, 944), true),
            (
                "just over 0.5 pp lower at another count",
                lines(2001, 1890),
                true,
            ),
            (
                "just under 0.5 pp lower at another count",
                lines(2000, 1891),
                false,
            ),
            ("higher coverage", lines(10, 10), false),
            ("no code left", lines(0, 0), false),
        ];
        for (name, candidate, dropped) in cases {
            assert_eq!(delta(base, candidate).dropped(), dropped, "{name}");
        }
    }

    #[test]
    fn delta_describe_shows_both_sides_to_two_decimals() {
        assert_eq!(
            delta(lines(3, 2), lines(0, 0)).describe(),
            "66.66% → no code"
        );
        assert_eq!(
            delta(lines(1000, 950), lines(1000, 944)).describe(),
            "95.00% → 94.40%"
        );
    }

    #[test]
    fn deltas_cover_floored_crates_with_code_at_base() {
        let base = BTreeMap::from([
            ("core".to_owned(), lines(10, 9)),
            ("item".to_owned(), lines(0, 0)),
            ("engine".to_owned(), lines(10, 9)),
            ("moddb".to_owned(), lines(4, 4)),
        ]);
        let candidate = BTreeMap::from([("core".to_owned(), lines(10, 8))]);
        assert_eq!(
            deltas(&base, &candidate),
            [
                delta(lines(10, 9), lines(10, 8)),
                Delta {
                    dir: "moddb",
                    base: lines(4, 4),
                    candidate: lines(0, 0),
                },
            ]
        );
    }

    #[test]
    fn read_rejects_impossible_counts_and_oversized_crates() {
        let tmp = crate::git::tests::scratch("coverage-read");
        let path = tmp.path().join("summary.json");
        let write = |files: &[(&str, u64, u64)]| {
            let files: Vec<_> = files
                .iter()
                .map(|(name, count, covered)| {
                    serde_json::json!({
                        "filename": name,
                        "summary": { "lines": { "count": count, "covered": covered } },
                    })
                })
                .collect();
            let report = serde_json::json!({ "data": [{ "files": files }] });
            fs::write(&path, report.to_string()).unwrap();
        };
        let root = Path::new("/ws");
        write(&[("/ws/crates/core/src/a.rs", 4, 3)]);
        let totals = read(root, &path).unwrap();
        assert_eq!(totals, BTreeMap::from([("core".to_owned(), lines(4, 3))]));
        write(&[("/ws/crates/core/src/a.rs", 3, 4)]);
        assert!(read(root, &path).is_err());
        let half = MAX_CRATE_LINES / 2 + 1;
        write(&[
            ("/ws/crates/core/src/a.rs", half, 0),
            ("/ws/crates/core/src/b.rs", half, 0),
        ]);
        assert!(read(root, &path).is_err());
        fs::write(&path, b"{").unwrap();
        assert!(read(root, &path).is_err());
    }
}
