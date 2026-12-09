//! `cargo xtask guard`: the path and size rules the `plan` job enforces on a PR
//! (docs/design/crosscheck.md §1 and §14.2; ADR-0005 §3).
//!
//! - A change to a locked path (§1) needs an inventory approval bound to the exact head SHA.
//! - The PR may change at most 1,000 lines outside generated paths, and gets a warning above 600.
//! - A pin bump (a change to `harness/pob.lock.toml`) may change only the pin, `data/` and
//!   `tests/crosscheck/`, so it cannot change engine code.
//!
//! Paths are PR-controlled text: they are printed only as excerpts, after fixed text.

mod diff;

use std::path::Path;

use anyhow::{Result, bail};
use tc_crosscheck::driver::excerpt;

pub use diff::{Change, changes};

use crate::flags::Flags;
use crate::git;

/// Above this many changed lines the guard warns.
pub const WARN_LINES: u64 = 600;
/// Above this many changed lines the guard fails.
pub const MAX_LINES: u64 = 1000;

/// The pin whose change makes a PR a pin bump.
const PIN: &str = "harness/pob.lock.toml";

/// A path rule: a directory prefix ending in `/`, or one exact path.
#[derive(Debug, Clone, Copy)]
enum Pattern {
    Under(&'static str),
    Exactly(&'static str),
}

impl Pattern {
    fn matches(self, path: &str) -> bool {
        match self {
            Self::Under(prefix) => path.starts_with(prefix),
            Self::Exactly(exact) => path == exact,
        }
    }
}

/// The locked paths of design note §1.
const LOCKED: &[Pattern] = &[
    Pattern::Under("tests/crosscheck/golden/"),
    Pattern::Under("tests/crosscheck/fixtures-inventory/"),
    Pattern::Exactly("tests/crosscheck/meta/capture_points.toml"),
    Pattern::Exactly("tests/crosscheck/meta/checkpoint_map.toml"),
    Pattern::Exactly("tests/crosscheck/meta/mechanics.toml"),
    Pattern::Under("tests/crosscheck/selftest/"),
    Pattern::Under("tests/crosscheck/schema/"),
    Pattern::Exactly("crates/crosscheck/src/driver/kinds.toml"),
    Pattern::Exactly("tests/crosscheck/tolerance.toml"),
    Pattern::Exactly("tests/crosscheck/known-divergences.toml"),
    Pattern::Exactly("tests/crosscheck/numerics-exceptions.toml"),
    Pattern::Exactly(PIN),
    Pattern::Exactly("harness/scripts.toml"),
    Pattern::Exactly("harness/producers.toml"),
];

/// Generated directories excluded from the size count (ADR-0005 §3); `*.snap`,
/// `__screenshots__/` at any depth and lockfiles are excluded by [`is_generated`].
const GENERATED: &[Pattern] = &[
    Pattern::Under("data/"),
    Pattern::Under("tests/crosscheck/golden/"),
    Pattern::Under("tests/crosscheck/baseline/"),
];

/// What a pin bump may change.
const PIN_BUMP_SCOPE: &[Pattern] = &[
    Pattern::Exactly(PIN),
    Pattern::Under("data/"),
    Pattern::Under("tests/crosscheck/"),
];

/// The guard's findings for one PR.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Assessment {
    /// Changed locked paths.
    pub locked: Vec<String>,
    /// Changed lines outside generated paths.
    pub lines: u64,
    /// Paths a pin bump changed outside its scope.
    pub outside_pin_bump: Vec<String>,
}

impl Assessment {
    /// Applies the rules to `changes`.
    #[must_use]
    pub fn of(changes: &[Change]) -> Self {
        let any = |patterns: &[Pattern], path: &str| patterns.iter().any(|p| p.matches(path));
        let paths = || changes.iter().map(|change| change.path.as_str());
        let pin_bump = paths().any(|path| path == PIN);
        Self {
            locked: paths()
                .filter(|path| any(LOCKED, path))
                .map(str::to_owned)
                .collect(),
            lines: changes
                .iter()
                .filter(|change| !is_generated(&change.path))
                .fold(0, |sum, change| sum.saturating_add(change.lines)),
            outside_pin_bump: paths()
                .filter(|path| pin_bump && !any(PIN_BUMP_SCOPE, path))
                .map(str::to_owned)
                .collect(),
        }
    }

    /// The findings as log lines, each marked `warning` or `error`. `inventory_approved` says
    /// whether the locked-path changes are approved.
    #[must_use]
    pub fn findings(&self, inventory_approved: bool) -> Vec<(Severity, String)> {
        let mut found = Vec::new();
        if !inventory_approved {
            for path in &self.locked {
                let text = format!(
                    "locked path changed without an inventory approval: {}",
                    excerpt(path)
                );
                found.push((Severity::Error, text));
            }
        }
        for path in &self.outside_pin_bump {
            let text = format!(
                "pin bump changes a path outside its scope: {}",
                excerpt(path)
            );
            found.push((Severity::Error, text));
        }
        let lines = self.lines;
        if lines > MAX_LINES {
            found.push((
                Severity::Error,
                format!("{lines} changed lines, over the limit of {MAX_LINES}"),
            ));
        } else if lines > WARN_LINES {
            found.push((
                Severity::Warning,
                format!("{lines} changed lines, over {WARN_LINES}"),
            ));
        }
        found
    }
}

/// How serious a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Reported; the guard still passes.
    Warning,
    /// The guard fails.
    Error,
}

/// Whether `path` is generated and so excluded from the size count.
fn is_generated(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    GENERATED.iter().any(|p| p.matches(path))
        || path.ends_with(".snap")
        || path.split('/').any(|part| part == "__screenshots__")
        || matches!(name, "Cargo.lock" | "pnpm-lock.yaml")
}

/// Whether a maintainer approved the inventory change at exactly `head_sha`. Approval statuses
/// arrive with PLAN M0-21; until then there is never one.
fn inventory_approved(_head_sha: &str) -> bool {
    false
}

/// `cargo xtask guard --base <sha> --head <sha>`: diffs `base...head` in `root` and fails on any
/// error finding.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, &["base", "head"])?;
    let base = git::commit(root, flags.get("base")?)?;
    let head = git::commit(root, flags.get("head")?)?;
    let assessment = Assessment::of(&changes(root, &base, &head)?);
    let findings = assessment.findings(inventory_approved(&head));
    for (severity, text) in &findings {
        let label = match severity {
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        println!("guard: {label}: {text}");
    }
    let errors = findings
        .iter()
        .filter(|(s, _)| *s == Severity::Error)
        .count();
    if errors > 0 {
        bail!("guard: {errors} error(s)");
    }
    println!("guard: ok, {} changed lines", assessment.lines);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, lines: u64) -> Change {
        Change {
            path: path.to_owned(),
            lines,
        }
    }

    #[test]
    fn assessment_flags_every_locked_pattern_and_nothing_near_it() {
        let locked = [
            "tests/crosscheck/golden/L4/a/golden.json",
            "tests/crosscheck/fixtures-inventory/fixtures.toml",
            "tests/crosscheck/meta/capture_points.toml",
            "tests/crosscheck/meta/checkpoint_map.toml",
            "tests/crosscheck/meta/mechanics.toml",
            "tests/crosscheck/selftest/a.json",
            "tests/crosscheck/schema/landed.toml",
            "crates/crosscheck/src/driver/kinds.toml",
            "tests/crosscheck/tolerance.toml",
            "tests/crosscheck/known-divergences.toml",
            "tests/crosscheck/numerics-exceptions.toml",
            "harness/scripts.toml",
            "harness/producers.toml",
        ];
        let free = [
            "tests/crosscheck/meta/writers.toml",
            "tests/crosscheck/golden",
            "tests/crosscheck/schema.md",
            "crates/crosscheck/src/driver/kinds.rs",
            "x/tests/crosscheck/tolerance.toml",
        ];
        let changes: Vec<Change> = locked.iter().chain(&free).map(|p| change(p, 1)).collect();
        assert_eq!(Assessment::of(&changes).locked, locked);
    }

    #[test]
    fn assessment_counts_lines_outside_generated_paths_only() {
        let changes = [
            change("crates/core/src/lib.rs", 10),
            change("data/pob-1/tree.json", 5000),
            change("tests/crosscheck/golden/L0/x.jsonl", 5000),
            change("tests/crosscheck/baseline/oracle/L0.tsv", 5000),
            change("crates/core/src/snapshots/a.snap", 5000),
            change("apps/web/__screenshots__/a.png", 5000),
            change("Cargo.lock", 5000),
            change("xtask/tests/fixtures/p/Cargo.lock", 5000),
            change("apps/web/pnpm-lock.yaml", 5000),
            change("database/x.rs", 7),
            change("snap.rs", 3),
        ];
        assert_eq!(Assessment::of(&changes).lines, 20);
    }

    #[test]
    fn findings_size_limits_warn_above_600_and_fail_above_1000() {
        let at = |lines| Assessment {
            lines,
            ..Assessment::default()
        };
        assert!(at(WARN_LINES).findings(false).is_empty());
        assert_eq!(at(WARN_LINES + 1).findings(false)[0].0, Severity::Warning);
        assert_eq!(at(MAX_LINES).findings(false)[0].0, Severity::Warning);
        assert_eq!(at(MAX_LINES + 1).findings(false)[0].0, Severity::Error);
    }

    #[test]
    fn findings_locked_paths_fail_unless_approved_and_print_as_excerpts() {
        let assessment = Assessment::of(&[change("tests/crosscheck/golden/::error::<x>\n", 1)]);
        let findings = assessment.findings(false);
        assert_eq!(
            findings,
            [(
                Severity::Error,
                "locked path changed without an inventory approval: \
                 tests/crosscheck/golden/::error::?x??"
                    .to_owned()
            )]
        );
        assert!(assessment.findings(true).is_empty());
        assert!(!inventory_approved(&"a".repeat(40)));
    }

    #[test]
    fn run_passes_an_ordinary_pr_and_fails_one_touching_a_locked_path() {
        use crate::git::tests::{commit_files, repo};
        let (dir, base) = repo("guard-run", &[("a.txt", "a\n")]);
        let ordinary = commit_files(&dir, &[("a.txt", "b\n")]);
        run(&dir, &["--base", &base, "--head", &ordinary]).unwrap();
        let locked = commit_files(&dir, &[("tests/crosscheck/tolerance.toml", "x\n")]);
        let err = run(&dir, &["--base", &base, "--head", &locked]).unwrap_err();
        assert_eq!(err.to_string(), "guard: 1 error(s)");
        assert!(run(&dir, &["--base", &base, "--head", "nope"]).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn assessment_pin_bump_may_change_only_pin_data_and_crosscheck_tests() {
        let bump = [
            change(PIN, 2),
            change("data/pob-2/tree.json", 1),
            change("tests/crosscheck/meta/writers.toml", 1),
        ];
        assert!(Assessment::of(&bump).outside_pin_bump.is_empty());
        let mut with_engine = bump.to_vec();
        with_engine.push(change("crates/engine/src/lib.rs", 1));
        with_engine.push(change("Cargo.toml", 1));
        let assessment = Assessment::of(&with_engine);
        assert_eq!(
            assessment.outside_pin_bump,
            ["crates/engine/src/lib.rs", "Cargo.toml"]
        );
        let findings = assessment.findings(true);
        assert!(findings.iter().all(|(s, _)| *s == Severity::Error));
        assert_eq!(findings.len(), 2);
        let not_a_bump = [change("crates/engine/src/lib.rs", 1)];
        assert!(Assessment::of(&not_a_bump).outside_pin_bump.is_empty());
    }
}
