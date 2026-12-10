//! `cargo xtask crosscheck manifest`: writes the goldens' manifest (docs/design/crosscheck.md
//! §5.4).

mod manifest;

use std::path::Path;

use anyhow::{Result, bail};

/// The golden directory, relative to the repository root.
const GOLDEN_DIR: &str = "tests/crosscheck/golden";

/// Runs one `crosscheck` subcommand.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    match args {
        ["manifest"] => manifest::write(root),
        _ => bail!("usage: cargo xtask crosscheck manifest"),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn run_rejects_unknown_subcommands() {
        let root = Path::new("/nonexistent");
        for args in [&[][..], &["manifest", "x"], &["repro"]] {
            assert!(run(root, args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn producers_list_the_golden_script_and_the_manifest_command() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = fs::read_to_string(root.join("harness/producers.toml")).unwrap();
        let producers: toml::Table = toml::from_str(&text).unwrap();
        let entries = producers["producer"].as_array().unwrap();
        let named = |name: &str| {
            entries
                .iter()
                .find(|entry| entry["name"].as_str() == Some(name))
                .unwrap()
        };
        assert_eq!(named("golden")["script"].as_str(), Some("golden"));
        assert_eq!(
            named("golden-manifest")["command"].as_str(),
            Some("crosscheck manifest")
        );
        let scripts = fs::read_to_string(root.join("harness/scripts.toml")).unwrap();
        assert!(scripts.contains("[scripts.golden]"));
    }
}
