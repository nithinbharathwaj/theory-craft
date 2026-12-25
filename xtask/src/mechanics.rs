//! `cargo xtask mechanics <discover [--check] | check>`: the pin-specific mechanic discovery
//! manifest `tests/crosscheck/meta/mechanic_discovery.toml`, and the check that maps every entry
//! of it in `tests/crosscheck/meta/mechanics.toml` (PLAN M5-01).

mod check;
mod discover;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

pub use check::{Findings, check, player_outputs_differ};

/// The generated manifest, relative to the repository root.
const MANIFEST: &str = "tests/crosscheck/meta/mechanic_discovery.toml";
/// The manifest's schema name.
const SCHEMA: &str = "mechanic-discovery.v1";
const USAGE: &str = "cargo xtask mechanics <discover [--check] | check>";

/// Runs `cargo xtask mechanics`: `discover` writes the manifest (or with `--check` compares it
/// with the committed one), `check` fails unless every entry is mapped exactly once and every
/// supported mechanic's cases differ from their controls in PoB.
///
/// # Errors
///
/// Fails on unknown arguments, and as [`check`] and the discovery fail.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    match args {
        ["discover", rest @ ..] => discover::run(root, rest),
        ["check"] => report(&check(root)?),
        _ => bail!("usage: {USAGE}"),
    }
}

/// Prints `findings`, and fails unless they are clean.
fn report(findings: &Findings) -> Result<()> {
    for problem in &findings.problems {
        println!("mechanics check: {problem}");
    }
    for entry in &findings.unmapped {
        println!("mechanics check: unmapped {entry}");
    }
    ensure!(
        findings.problems.is_empty() && findings.unmapped.is_empty(),
        "{} problem(s) and {} unmapped entries in {MANIFEST}",
        findings.problems.len(),
        findings.unmapped.len()
    );
    println!("mechanics check: every entry of {MANIFEST} is mapped");
    Ok(())
}

/// What a discovered entry is; an entry id is `<kind>:<name>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    ConfigOption,
    SkillType,
    ModName,
    Flag,
    Condition,
    Multiplier,
    DynamicFlag,
    DynamicCondition,
    DynamicMultiplier,
    OutputWriter,
    ParserSection,
}

impl Kind {
    const ALL: [Self; 11] = [
        Self::ConfigOption,
        Self::SkillType,
        Self::ModName,
        Self::Flag,
        Self::Condition,
        Self::Multiplier,
        Self::DynamicFlag,
        Self::DynamicCondition,
        Self::DynamicMultiplier,
        Self::OutputWriter,
        Self::ParserSection,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::ConfigOption => "config_option",
            Self::SkillType => "skill_type",
            Self::ModName => "mod_name",
            Self::Flag => "flag",
            Self::Condition => "condition",
            Self::Multiplier => "multiplier",
            Self::DynamicFlag => "dynamic_flag",
            Self::DynamicCondition => "dynamic_condition",
            Self::DynamicMultiplier => "dynamic_multiplier",
            Self::OutputWriter => "output_writer",
            Self::ParserSection => "parser_section",
        }
    }
}

/// `mechanic_discovery.toml`: the names of each kind PoB holds at the pin.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: String,
    pob_commit: String,
    config_option: BTreeSet<String>,
    skill_type: BTreeSet<String>,
    mod_name: BTreeSet<String>,
    flag: BTreeSet<String>,
    condition: BTreeSet<String>,
    multiplier: BTreeSet<String>,
    dynamic_flag: BTreeSet<String>,
    dynamic_condition: BTreeSet<String>,
    dynamic_multiplier: BTreeSet<String>,
    output_writer: BTreeSet<String>,
    parser_section: BTreeSet<String>,
}

impl Manifest {
    fn names(&self, kind: Kind) -> &BTreeSet<String> {
        match kind {
            Kind::ConfigOption => &self.config_option,
            Kind::SkillType => &self.skill_type,
            Kind::ModName => &self.mod_name,
            Kind::Flag => &self.flag,
            Kind::Condition => &self.condition,
            Kind::Multiplier => &self.multiplier,
            Kind::DynamicFlag => &self.dynamic_flag,
            Kind::DynamicCondition => &self.dynamic_condition,
            Kind::DynamicMultiplier => &self.dynamic_multiplier,
            Kind::OutputWriter => &self.output_writer,
            Kind::ParserSection => &self.parser_section,
        }
    }

    /// Every entry id, by kind in [`Kind::ALL`] order, then by name.
    fn entries(&self) -> Vec<String> {
        Kind::ALL
            .iter()
            .flat_map(|kind| {
                self.names(*kind)
                    .iter()
                    .map(move |name| format!("{}:{name}", kind.as_str()))
            })
            .collect()
    }

    /// The committed manifest of the repository at `root`, which must be at `commit`.
    fn load(root: &Path, commit: &str) -> Result<Self> {
        let text = fs::read_to_string(root.join(MANIFEST))
            .with_context(|| format!("reading {MANIFEST}; run `cargo xtask mechanics discover`"))?;
        let manifest: Self =
            toml::from_str(&text).with_context(|| format!("parsing {MANIFEST}"))?;
        ensure!(
            manifest.schema == SCHEMA,
            "{MANIFEST}: schema is {:?}, expected {SCHEMA:?}",
            manifest.schema
        );
        ensure!(
            manifest.pob_commit == commit,
            "{MANIFEST} is at {}, the pin is {commit}; run `cargo xtask mechanics discover`",
            manifest.pob_commit
        );
        Ok(manifest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_kind_prefixed_in_kind_order_then_by_name() {
        let manifest = Manifest {
            flag: ["Onslaught".to_owned(), "Blind".to_owned()].into(),
            config_option: ["usePowerCharges".to_owned()].into(),
            mod_name: ["Condition:Foo".to_owned()].into(),
            ..Manifest::default()
        };
        assert_eq!(
            manifest.entries(),
            [
                "config_option:usePowerCharges",
                "mod_name:Condition:Foo",
                "flag:Blind",
                "flag:Onslaught"
            ]
        );
    }

    #[test]
    fn run_rejects_unknown_arguments() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for args in [&[][..], &["check", "x"], &["map"]] {
            assert!(run(&root, args).is_err(), "{args:?}");
        }
    }
}
