//! `cargo xtask guard`: the path and size rules the `plan` job enforces on a PR
//! (ADR-0005 §3; docs/design/crosscheck.md §14.2).
//!
//! - A change to a protected path (the CODEOWNERS paths of ADR-0005 §3) needs an inventory
//!   approval bound to the exact head SHA.
//! - No symlink or submodule may be added or changed anywhere: either could later reach protected
//!   content through a path that matches no rule.
//! - Binary changes are allowed only for screenshots (images under `__screenshots__/`), the
//!   self-hosted web fonts (`.woff2` and `.ttf` files under `apps/web/public/fonts/`, committed so
//!   the web build fetches nothing) and the root `data/`, since git counts no lines for them.
//! - The PR may change at most 1,000 lines outside generated paths, and gets a warning above 600.
//! - A pin bump (a change to `harness/pob.lock.toml`) is scoped to the pin, `data/` and
//!   `tests/crosscheck/`. Each path it changes outside that scope is an error unless the head
//!   carries an inventory approval; with one, it is a warning, so a reviewer still sees it.
//!
//! Paths are PR-controlled text: they are printed only as excerpts, after fixed text.

mod diff;

use std::path::Path;

use anyhow::{Result, bail};
use tc_judge::driver::excerpt;

pub use diff::{Change, Lines, changes};

use crate::flags::Flags;
use crate::gate::approval;
use crate::gate::github::{Api, GhCli};
use crate::git;

/// Above this many changed lines the guard warns.
pub const WARN_LINES: u64 = 600;
/// Above this many changed lines the guard fails.
pub const MAX_LINES: u64 = 1000;

/// Where approved L5 builds live: only `<id>.xml` files may change there.
const L5: &str = "tests/crosscheck/fixtures/L5/";

/// The pin whose change makes a PR a pin bump.
const PIN: &str = "harness/pob.lock.toml";

/// A path rule: a directory prefix ending in `/`, or one exact path.
#[derive(Debug, Clone, Copy)]
enum Pattern {
    Under(&'static str),
    Exactly(&'static str),
}

impl Pattern {
    fn text(self) -> &'static str {
        match self {
            Self::Under(text) | Self::Exactly(text) => text,
        }
    }

    fn matches(self, path: &str) -> bool {
        match self {
            Self::Under(prefix) => path.starts_with(prefix),
            Self::Exactly(exact) => path == exact,
        }
    }
}

/// The protected paths: exactly the CODEOWNERS list of ADR-0005 §3. It covers, whole, every
/// crate linked into the `tc-gate` binary (each forbids unsafe code; a test derives that set from
/// the crate graph), the workspace manifest and toolchain that build them, the workflows, the
/// candidate's eval entry point, and the expected results.
const PROTECTED: &[Pattern] = &[
    Pattern::Under(".github/"),
    Pattern::Under("crates/gate/"),
    Pattern::Under("crates/judge/"),
    Pattern::Under("crates/canon/"),
    Pattern::Exactly("crates/cli/src/eval.rs"),
    Pattern::Under("tests/crosscheck/schema/"),
    Pattern::Under("tests/crosscheck/meta/"),
    Pattern::Under("tests/crosscheck/fixtures-inventory/"),
    Pattern::Under("tests/crosscheck/golden/"),
    Pattern::Under("tests/crosscheck/selftest/"),
    Pattern::Under("tests/crosscheck/acceptance/"),
    Pattern::Under("tests/crosscheck/fixtures/L3/"),
    Pattern::Exactly("tests/crosscheck/tolerance.toml"),
    Pattern::Exactly("tests/crosscheck/known-divergences.toml"),
    Pattern::Exactly("tests/crosscheck/numerics-exceptions.toml"),
    Pattern::Under("data/"),
    Pattern::Exactly(PIN),
    Pattern::Exactly("harness/scripts.toml"),
    Pattern::Exactly("harness/producers.toml"),
    Pattern::Under("docs/standards/"),
    Pattern::Exactly("Cargo.toml"),
    Pattern::Under(".cargo/"),
    Pattern::Exactly("rust-toolchain.toml"),
    Pattern::Exactly("rust-toolchain"),
];

/// Generated directories and files excluded from the size count (ADR-0005 §3); `*.snap`,
/// `__screenshots__/` at any depth and lockfiles are excluded by [`is_generated`].
const GENERATED: &[Pattern] = &[
    Pattern::Under("data/"),
    Pattern::Under("tests/crosscheck/golden/"),
    Pattern::Under("tests/crosscheck/baseline/"),
    Pattern::Exactly("tests/crosscheck/meta/writers.toml"),
    Pattern::Exactly("tests/crosscheck/meta/dispatch.toml"),
    Pattern::Exactly("tests/crosscheck/meta/stages.static.toml"),
    Pattern::Exactly("tests/crosscheck/meta/headline_keys.toml"),
    Pattern::Exactly("tests/crosscheck/meta/parser_sections.toml"),
    Pattern::Exactly("tests/crosscheck/meta/mechanic_discovery.toml"),
    Pattern::Exactly("crates/core/src/stats/generated.rs"),
];

/// What a pin bump may change.
const PIN_BUMP_SCOPE: &[Pattern] = &[
    Pattern::Exactly(PIN),
    Pattern::Under("data/"),
    Pattern::Under("tests/crosscheck/"),
];

/// Extensions of the images a binary change may have.
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "avif", "ico"];

/// Where the self-hosted web fonts live.
const FONTS: &str = "apps/web/public/fonts/";

/// Extensions of the fonts a binary change under [`FONTS`] may have.
const FONT_EXTENSIONS: &[&str] = &["woff2", "ttf"];

/// The guard's findings for one PR.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Assessment {
    /// Changed protected paths.
    pub protected: Vec<String>,
    /// Paths that are now a symlink or a submodule.
    pub links: Vec<String>,
    /// Binary changes outside the binary allowlist.
    pub binaries: Vec<String>,
    /// Changed lines outside generated paths.
    pub lines: u64,
    /// Paths a pin bump changed outside its scope.
    pub outside_pin_bump: Vec<String>,
    /// Paths under [`L5`] that are not `<id>.xml`.
    pub not_l5_builds: Vec<String>,
}

impl Assessment {
    /// Applies the rules to `changes`.
    #[must_use]
    pub fn of(changes: &[Change]) -> Self {
        let any = |patterns: &[Pattern], path: &str| patterns.iter().any(|p| p.matches(path));
        let pin_bump = changes.iter().any(|change| change.path == PIN);
        let paths = |keep: &dyn Fn(&Change) -> bool| -> Vec<String> {
            changes
                .iter()
                .filter(|change| keep(change))
                .map(|change| change.path.clone())
                .collect()
        };
        Self {
            protected: paths(&|change| is_protected(&change.path)),
            links: paths(&|change| change.link),
            binaries: paths(&|change| {
                change.lines == Lines::Binary && !is_allowed_binary(&change.path)
            }),
            lines: changes
                .iter()
                .filter(|change| !is_generated(&change.path))
                .map(|change| match change.lines {
                    Lines::Text(lines) => lines,
                    Lines::Binary => 0,
                })
                .fold(0, u64::saturating_add),
            outside_pin_bump: paths(&|change| pin_bump && !any(PIN_BUMP_SCOPE, &change.path)),
            not_l5_builds: paths(&|change| is_not_l5_build(&change.path)),
        }
    }

    /// The findings as log lines, each marked [`Severity::Warning`] or [`Severity::Error`].
    /// `inventory_approved` says whether the head carries the inventory approval, which clears
    /// the protected-path changes and turns a pin bump's out-of-scope paths into warnings.
    #[must_use]
    pub fn findings(&self, inventory_approved: bool) -> Vec<(Severity, String)> {
        let mut found = Vec::new();
        let mut each = |severity: Severity, paths: &[String], what: &str| {
            for path in paths {
                found.push((severity, format!("{what}: {}", excerpt(path))));
            }
        };
        if !inventory_approved {
            each(
                Severity::Error,
                &self.protected,
                "protected path changed without an inventory approval",
            );
        }
        each(
            Severity::Error,
            &self.links,
            "symlink or submodule added or changed",
        );
        each(
            Severity::Error,
            &self.binaries,
            "binary change outside screenshots, web fonts and data/",
        );
        each(
            Severity::Error,
            &self.not_l5_builds,
            "only sanitised <id>.xml builds may change under tests/crosscheck/fixtures/L5/",
        );
        if inventory_approved {
            each(
                Severity::Warning,
                &self.outside_pin_bump,
                "pin bump changes a path outside its scope (approved)",
            );
        } else {
            each(
                Severity::Error,
                &self.outside_pin_bump,
                "pin bump changes a path outside its scope",
            );
        }
        let lines = self.lines;
        if lines > MAX_LINES {
            let text = format!("{lines} changed lines, over the limit of {MAX_LINES}");
            found.push((Severity::Error, text));
        } else if lines > WARN_LINES {
            let text = format!("{lines} changed lines, over {WARN_LINES}");
            found.push((Severity::Warning, text));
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

/// Whether `path` is protected, or is an ancestor of a protected path: a file, symlink or
/// submodule at `harness` would otherwise stand in for the protected `harness/` entries.
fn is_protected(path: &str) -> bool {
    let ancestor = format!("{path}/");
    PROTECTED
        .iter()
        .any(|p| p.matches(path) || p.text().starts_with(&ancestor))
}

/// Whether `path` is under [`L5`] but not a fixture's `<id>.xml` directly in it.
fn is_not_l5_build(path: &str) -> bool {
    path.strip_prefix(L5)
        .is_some_and(|rest| !rest.strip_suffix(".xml").is_some_and(is_fixture_id))
}

/// Whether `text` is a fixture id: up to 64 lowercase letters, digits, `.`, `_` and `-`, starting
/// with a letter or digit.
fn is_fixture_id(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && text.len() <= 64
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

/// The last component of `path`.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether `path` is a screenshot: an image file under a `__screenshots__` directory. Anything
/// else there is ordinary content.
fn is_screenshot(path: &str) -> bool {
    path.split('/').any(|part| part == "__screenshots__") && has_extension(path, IMAGE_EXTENSIONS)
}

/// Whether `path` is a self-hosted web font: a font file under [`FONTS`].
fn is_web_font(path: &str) -> bool {
    path.starts_with(FONTS) && has_extension(path, FONT_EXTENSIONS)
}

/// Whether the file name of `path` ends in one of `extensions`, ignoring case.
fn has_extension(path: &str, extensions: &[&str]) -> bool {
    file_name(path)
        .rsplit_once('.')
        .is_some_and(|(_, ext)| extensions.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Whether `path` is generated and so excluded from the size count.
fn is_generated(path: &str) -> bool {
    GENERATED.iter().any(|p| p.matches(path))
        || path.ends_with(".snap")
        || is_screenshot(path)
        || matches!(file_name(path), "Cargo.lock" | "pnpm-lock.yaml")
}

/// Whether a binary change at `path` is allowed: data under the root `data/`, a screenshot, or a
/// web font. An image or font extension alone is not enough, since `include!` compiles any file.
fn is_allowed_binary(path: &str) -> bool {
    path.starts_with("data/") || is_screenshot(path) || is_web_font(path)
}

/// `cargo xtask guard --base <sha> --head <sha> --repository <owner/name> --pr <n>`: diffs
/// `base...head` in `root` and fails on any error finding. Approvals are read through `gh`.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    check(&GhCli, root, args)
}

/// [`run`], reading the approvals on the head through `api`, and only when a protected path
/// changed.
pub(crate) fn check(api: &impl Api, root: &Path, args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, &["base", "head", "repository", "pr"])?;
    let base = git::commit(root, flags.get("base")?)?;
    let head = git::commit(root, flags.get("head")?)?;
    let assessment = Assessment::of(&changes(root, &base, &head)?);
    let inventory_approved = !assessment.protected.is_empty()
        && approval::read(
            api,
            flags.get("repository")?,
            flags.parse_value("pr")?,
            &head,
        )?
        .inventory;
    let findings = assessment.findings(inventory_approved);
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
mod tests;
