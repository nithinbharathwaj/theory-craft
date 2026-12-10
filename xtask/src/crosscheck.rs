//! `cargo xtask crosscheck regen --level L4 | install --level L4 | manifest`: regenerates and
//! installs the L4 goldens and their manifest (docs/design/crosscheck.md §5.4).

mod inventory;
mod manifest;
mod regen;

use std::path::Path;

use anyhow::{Result, bail, ensure};

use crate::flags::Flags;

/// The golden directory, relative to the repository root.
const GOLDEN_DIR: &str = "tests/crosscheck/golden";

/// Runs one `crosscheck` subcommand.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    match args {
        [command @ ("regen" | "install"), rest @ ..] => {
            let flags = Flags::parse(rest, &["level"])?;
            let level = flags.get("level")?;
            ensure!(
                level == "L4",
                "{command} supports --level L4 only, not {level:?}"
            );
            if *command == "regen" {
                regen::run(root)
            } else {
                regen::install_from_cache(root)
            }
        }
        ["manifest"] => manifest::write(root),
        _ => bail!(
            "usage: cargo xtask crosscheck <regen --level L4 | install --level L4 | manifest>"
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn run_rejects_unknown_subcommands_and_levels() {
        let root = Path::new("/nonexistent");
        for args in [
            &[][..],
            &["regen"],
            &["regen", "--level", "L5"],
            &["install"],
            &["install", "--level", "L5"],
            &["manifest", "x"],
            &["repro"],
        ] {
            assert!(run(root, args).is_err(), "{args:?}");
        }
    }

    fn table(root: &Path, rel: &str) -> toml::Table {
        toml::from_str(&fs::read_to_string(root.join(rel)).unwrap()).unwrap()
    }

    #[test]
    fn producers_list_the_golden_script_and_the_manifest_command() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let producers = table(&root, "harness/producers.toml");
        let entries = producers["producer"].as_array().unwrap();
        let named = |name: &str| {
            entries
                .iter()
                .find(|entry| entry["name"].as_str() == Some(name))
                .unwrap()
        };
        assert_eq!(named("golden")["script"].as_str(), Some("golden"));
        assert_eq!(
            named("golden")["outputs"],
            toml::Value::from(vec![".cache/harness/golden/"])
        );
        assert_eq!(
            named("golden-regen")["command"].as_str(),
            Some("crosscheck install --level L4")
        );
        assert_eq!(
            named("golden-regen")["outputs"],
            toml::Value::from(vec!["tests/crosscheck/golden/L4/"])
        );
        assert_eq!(
            named("golden-manifest")["command"].as_str(),
            Some("crosscheck manifest")
        );
        assert_eq!(
            named("golden-manifest")["outputs"],
            toml::Value::from(vec!["tests/crosscheck/golden/MANIFEST.json"])
        );
    }

    #[test]
    fn container_producer_outputs_lie_under_their_script_outputs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let scripts = table(&root, "harness/scripts.toml");
        let producers = table(&root, "harness/producers.toml");
        let containers = producers["producer"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["kind"].as_str() == Some("container"));
        for producer in containers {
            let script = producer["script"].as_str().unwrap();
            let allowed: Vec<&str> = scripts["scripts"][script]["outputs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|prefix| prefix.as_str().unwrap())
                .collect();
            for output in producer["outputs"].as_array().unwrap() {
                let output = output.as_str().unwrap().trim_end_matches('/');
                assert!(
                    allowed.iter().any(
                        |prefix| output == *prefix || output.starts_with(&format!("{prefix}/"))
                    ),
                    "{script}: {output} is not under {allowed:?}"
                );
            }
        }
    }
}
