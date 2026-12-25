//! `cargo xtask mechanics discover [--check]`: the pin-specific mechanic discovery manifest
//! `tests/crosscheck/meta/mechanic_discovery.toml` (PLAN M5-01).

mod discover;

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

/// The generated manifest, relative to the repository root.
const MANIFEST: &str = "tests/crosscheck/meta/mechanic_discovery.toml";
/// The manifest's schema name.
const SCHEMA: &str = "mechanic-discovery.v1";
const USAGE: &str = "cargo xtask mechanics discover [--check]";

/// Runs `cargo xtask mechanics`: `discover` writes the manifest, or with `--check` compares it
/// with the committed one and writes nothing.
///
/// # Errors
///
/// Fails on unknown arguments, and as the discovery fails.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    match args {
        ["discover", rest @ ..] => discover::run(root, rest),
        _ => bail!("usage: {USAGE}"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_rejects_unknown_arguments() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for args in [&[][..], &["discover", "x"], &["map"]] {
            assert!(run(&root, args).is_err(), "{args:?}");
        }
    }
}
