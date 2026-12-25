//! The engine's implementations of the functions PoB's data embeds, by stable key (ADR-0002 §4,
//! design note 0008 §3).
//!
//! A key with no implementation is listed in `crates/engine/known-unported.toml`; a skill that
//! reaches one is reported as `Unsupported { mechanic: "skill.embedded_function" }`.

/// An implementation of an embedded function. The first, `PreDamage`, comes with the active
/// skill state it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmbeddedHook {}

/// Every implemented function, ascending by key.
const HOOKS: [(&str, EmbeddedHook); 0] = [];

/// The engine's implementation of the embedded function `key`, if it has one.
#[must_use]
pub fn embedded_hook(key: &str) -> Option<EmbeddedHook> {
    let index = HOOKS.binary_search_by(|(at, _)| (*at).cmp(key)).ok()?;
    HOOKS.get(index).map(|(_, hook)| *hook)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};

    use tc_data::{EmbeddedFunction, FileName, Manifest};

    use super::*;

    fn data_dir() -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("pob-")
            })
            .unwrap()
    }

    /// The committed functions file: each key with its site.
    fn functions() -> BTreeMap<String, String> {
        let dir = data_dir();
        let manifest = Manifest::parse(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        let entry = manifest.file(FileName::Functions).unwrap();
        fs::read_to_string(dir.join(&entry.path))
            .unwrap()
            .lines()
            .map(|line| {
                let function: EmbeddedFunction = serde_json::from_str(line).unwrap();
                (function.key.into(), function.site.into())
            })
            .collect()
    }

    /// The keys `known-unported.toml` lists, with their sites, in file order.
    fn unported() -> Vec<(String, String)> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("known-unported.toml");
        let table: toml::Table = fs::read_to_string(path).unwrap().parse().unwrap();
        assert_eq!(table["schema"].as_str(), Some("known-unported.v1"));
        table["function"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| {
                let field = |name: &str| entry[name].as_str().unwrap().to_owned();
                assert_eq!(entry.as_table().unwrap().len(), 2, "{entry}");
                (field("key"), field("site"))
            })
            .collect()
    }

    fn known_kind(key: &str) -> bool {
        if let Some(rest) = key.strip_prefix("configOption:") {
            return rest.rsplit_once('/').is_some_and(|(var, member)| {
                !var.is_empty() && ["apply", "tooltip", "tooltipFunc"].contains(&member)
            });
        }
        ["skill:", "parser:", "local:"]
            .iter()
            .any(|kind| key.starts_with(kind))
    }

    #[test]
    fn known_kind_accepts_config_option_members_only() {
        assert!(known_kind("configOption:ActiveBrands/apply"));
        assert!(known_kind(
            "configOption:conditionEnemyExitedPresenceRecently#2/apply"
        ));
        assert!(known_kind("configOption:conditionFullLife/tooltip"));
        assert!(known_kind("configOption:presetBossSkills/tooltipFunc"));
        assert!(!known_kind("configOption:ActiveBrands/other"));
        assert!(!known_kind("configOption:/apply"));
        assert!(!known_kind("configOption:ActiveBrands"));
        assert!(!known_kind("config:ActiveBrands/apply"));
    }

    #[test]
    fn hooks_ascend_by_key() {
        assert!(HOOKS.is_sorted_by(|(a, _), (b, _)| a < b));
    }

    #[test]
    fn known_unported_lists_exactly_the_skill_functions_without_a_hook() {
        let functions = functions();
        let unported = unported();
        let keys: Vec<&str> = unported.iter().map(|(key, _)| key.as_str()).collect();
        assert!(
            keys.is_sorted_by(|a, b| a < b),
            "keys are not ascending and unique"
        );
        for (key, site) in &unported {
            assert_eq!(
                functions.get(key),
                Some(site),
                "{key} is not in the data at this site"
            );
            assert!(key.starts_with("skill:"), "{key} is not a skill function");
            assert_eq!(embedded_hook(key), None, "{key} is implemented");
        }
        let missing: Vec<&str> = functions
            .keys()
            .filter(|key| key.starts_with("skill:"))
            .filter(|key| embedded_hook(key).is_none() && !keys.contains(&key.as_str()))
            .map(String::as_str)
            .collect();
        assert_eq!(
            missing,
            Vec::<&str>::new(),
            "neither implemented nor listed"
        );
        let foreign: Vec<&String> = functions.keys().filter(|key| !known_kind(key)).collect();
        assert_eq!(
            foreign,
            Vec::<&String>::new(),
            "keys of no known record kind"
        );
    }
}
