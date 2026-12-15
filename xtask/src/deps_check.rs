//! `cargo xtask deps-check`: asserts the crate dependency rules of ADR-0005 §1 and
//! `docs/standards/architecture.md` on the resolved `cargo tree`.
//!
//! Only production edges are checked: normal and build dependencies, with all features and all
//! targets. Dev edges are left to the `cargo deny` bans (`docs/standards/architecture.md`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};

/// A dependency rule that `cargo tree` can decide.
enum Rule {
    /// `.0` reaches no `tc-` crate but those in `.1`.
    InternalDepsOnly(&'static str, &'static [&'static str]),
    /// `.0` does not reach `.1`, directly or transitively.
    MustNotReach(&'static str, &'static str),
    /// Only the crates in `.1` depend directly on `.0`.
    OnlyUsedBy(&'static str, &'static [&'static str]),
}

const RULES: &[Rule] = &[
    Rule::InternalDepsOnly("tc-canon", &[]),
    Rule::InternalDepsOnly("tc-core", &["tc-canon"]),
    Rule::InternalDepsOnly("tc-judge", &["tc-canon"]),
    Rule::InternalDepsOnly("tc-gate", &["tc-judge", "tc-canon"]),
    Rule::MustNotReach("tc-engine", "tc-modparser"),
    Rule::MustNotReach("tc-item", "tc-modparser"),
    Rule::OnlyUsedBy("tc-modparser", &["tc-wasm", "tc-cli", "tc-crosscheck"]),
    Rule::InternalDepsOnly(
        "tc-modparser",
        &["tc-core", "tc-canon", "tc-data", "tc-luapat"],
    ),
    Rule::OnlyUsedBy("tc-luapat", &["tc-modparser", "tc-crosscheck"]),
    Rule::MustNotReach("tc-moddb", "tc-engine"),
    Rule::MustNotReach("tc-data", "tc-engine"),
    Rule::MustNotReach("tc-build", "tc-engine"),
];

/// Runs `cargo tree` on the workspace and fails if any rule is violated.
pub fn run(root: &Path) -> Result<()> {
    let violations = violations_in(root)?;
    if violations.is_empty() {
        println!("deps-check: {} rules hold", RULES.len());
        return Ok(());
    }
    for violation in &violations {
        eprintln!("deps-check: {violation}");
    }
    bail!("{} dependency rule violation(s)", violations.len())
}

/// Returns one message per rule violated by the workspace at `root`.
pub fn violations_in(root: &Path) -> Result<Vec<String>> {
    Ok(check(&DepGraph::parse(&cargo_tree(root)?)?, RULES))
}

fn cargo_tree(root: &Path) -> Result<String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(cargo)
        .current_dir(root)
        .args([
            "tree",
            "--workspace",
            "--edges",
            "normal,build",
            "--target",
            "all",
            "--all-features",
        ])
        .args(["--prefix", "depth", "--format", "{p}"])
        .output()
        .context("running cargo tree")?;
    ensure!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).context("cargo tree output is not UTF-8")
}

/// Dependency edges keyed by package name (all versions of a package share one node).
#[derive(Debug, Default)]
struct DepGraph {
    deps: BTreeMap<String, BTreeSet<String>>,
}

impl DepGraph {
    /// Parses `cargo tree --prefix depth --format {p}` output; lines read `<depth><name> v<ver> …`.
    fn parse(tree: &str) -> Result<Self> {
        let mut graph = Self::default();
        let mut path: Vec<String> = Vec::new();
        for line in tree.lines().filter(|line| !line.trim().is_empty()) {
            let (depth, name) =
                parse_line(line).with_context(|| format!("unexpected cargo tree line: {line}"))?;
            path.truncate(depth);
            ensure!(path.len() == depth, "cargo tree line skips a level: {line}");
            graph.deps.entry(name.clone()).or_default();
            if let Some(parent) = path.last() {
                graph
                    .deps
                    .entry(parent.clone())
                    .or_default()
                    .insert(name.clone());
            }
            path.push(name);
        }
        Ok(graph)
    }

    fn contains(&self, krate: &str) -> bool {
        self.deps.contains_key(krate)
    }

    /// Every package `krate` depends on, directly or transitively.
    fn reachable(&self, krate: &str) -> BTreeSet<&str> {
        let mut seen = BTreeSet::new();
        let mut pending = vec![krate];
        while let Some(next) = pending.pop() {
            for dep in self.deps.get(next).into_iter().flatten() {
                if seen.insert(dep.as_str()) {
                    pending.push(dep);
                }
            }
        }
        seen
    }

    /// Packages that depend directly on `krate`.
    fn dependents(&self, krate: &str) -> impl Iterator<Item = &str> {
        self.deps
            .iter()
            .filter(move |(_, deps)| deps.contains(krate))
            .map(|(name, _)| name.as_str())
    }
}

fn parse_line(line: &str) -> Option<(usize, String)> {
    let digits = line.find(|c: char| !c.is_ascii_digit())?;
    let depth = line.get(..digits)?.parse().ok()?;
    let name = line.get(digits..)?.split_whitespace().next()?;
    Some((depth, name.to_owned()))
}

/// Returns one message per violated rule.
fn check(graph: &DepGraph, rules: &[Rule]) -> Vec<String> {
    rules
        .iter()
        .flat_map(|rule| violations(graph, rule))
        .collect()
}

fn violations(graph: &DepGraph, rule: &Rule) -> Vec<String> {
    let (Rule::InternalDepsOnly(krate, _)
    | Rule::MustNotReach(krate, _)
    | Rule::OnlyUsedBy(krate, _)) = rule;
    if !graph.contains(krate) {
        return vec![format!(
            "{krate} is named in a rule but is not in the workspace"
        )];
    }
    match rule {
        Rule::InternalDepsOnly(_, allowed) => graph
            .reachable(krate)
            .into_iter()
            .filter(|dep| dep.starts_with("tc-") && !allowed.contains(dep))
            .map(|dep| format!("{krate} must not depend on {dep}"))
            .collect(),
        Rule::MustNotReach(_, banned) => graph
            .reachable(krate)
            .contains(banned)
            .then(|| format!("{krate} must not depend on {banned}"))
            .into_iter()
            .collect(),
        Rule::OnlyUsedBy(_, users) => graph
            .dependents(krate)
            .filter(|user| !users.contains(user))
            .map(|user| format!("{user} must not depend on {krate} (allowed: {users:?})"))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The skeleton's real shape: every rule crate present, parser used only by composition roots.
    const CLEAN: &str = "\
0tc-build v0.0.0 (/w/crates/build)

0tc-cli v0.0.0 (/w/crates/cli)
1tc-modparser v0.0.0 (/w/crates/modparser)
2tc-luapat v0.0.0 (/w/crates/luapat)

0tc-canon v0.0.0 (/w/crates/canon)
0tc-core v0.0.0 (/w/crates/core)
1tc-canon v0.0.0 (/w/crates/canon)
0tc-data v0.0.0 (/w/crates/data)
0tc-engine v0.0.0 (/w/crates/engine)
1tc-core v0.0.0 (/w/crates/core)
0tc-gate v0.0.0 (/w/crates/gate)
1tc-judge v0.0.0 (/w/crates/judge)
2tc-canon v0.0.0 (/w/crates/canon)
0tc-item v0.0.0 (/w/crates/item)
0tc-judge v0.0.0 (/w/crates/judge)
1tc-canon v0.0.0 (/w/crates/canon)
0tc-moddb v0.0.0 (/w/crates/moddb)
0tc-wasm v0.0.0 (/w/crates/wasm)
1tc-modparser v0.0.0 (/w/crates/modparser) (*)
";

    fn check_tree(tree: &str) -> Vec<String> {
        check(&DepGraph::parse(tree).unwrap(), RULES)
    }

    #[test]
    fn clean_tree_passes() {
        assert_eq!(check_tree(CLEAN), Vec::<String>::new());
    }

    #[test]
    fn planted_engine_to_modparser_edge_fails() {
        let tree = format!("{CLEAN}0tc-engine v0.0.0\n1tc-modparser v0.0.0 (*)\n");
        let found = check_tree(&tree);
        // Both the ADR-0005 tree rule and the parser's allowed-users rule fire.
        let [tree_rule, users_rule] = &found[..] else {
            panic!("expected 2 violations: {found:?}")
        };
        assert_eq!(tree_rule, "tc-engine must not depend on tc-modparser");
        assert!(users_rule.starts_with("tc-engine must not depend on tc-modparser (allowed:"));
    }

    #[test]
    fn transitive_item_to_modparser_edge_fails() {
        let tree = format!("{CLEAN}0tc-item v0.0.0\n1helper v1.0.0\n2tc-modparser v0.0.0 (*)\n");
        assert!(check_tree(&tree).contains(&"tc-item must not depend on tc-modparser".to_owned()));
    }

    #[test]
    fn luapat_outside_modparser_fails() {
        let tree = format!("{CLEAN}0tc-data v0.0.0\n1tc-luapat v0.0.0\n");
        let found = check_tree(&tree);
        let [only] = &found[..] else {
            panic!("expected 1 violation: {found:?}")
        };
        assert!(only.starts_with("tc-data must not depend on tc-luapat"));
    }

    #[test]
    fn modparser_reaching_moddb_fails() {
        let tree = format!("{CLEAN}0tc-modparser v0.0.0\n1tc-moddb v0.0.0\n");
        assert_eq!(
            check_tree(&tree),
            vec!["tc-modparser must not depend on tc-moddb"]
        );
    }

    #[test]
    fn core_depending_on_workspace_crate_fails() {
        let tree = format!("{CLEAN}0tc-core v0.0.0\n1serde v1.0.0\n2tc-moddb v0.0.0\n");
        let found = check_tree(&tree);
        assert_eq!(found, vec!["tc-core must not depend on tc-moddb"]);
    }

    #[test]
    fn missing_rule_crate_fails() {
        let tree = CLEAN.replace("0tc-moddb v0.0.0 (/w/crates/moddb)\n", "");
        let found = check_tree(&tree);
        assert_eq!(
            found,
            vec!["tc-moddb is named in a rule but is not in the workspace"]
        );
    }

    #[test]
    fn malformed_tree_is_rejected() {
        assert!(DepGraph::parse("tc-core v0.0.0\n").is_err());
        assert!(DepGraph::parse("0tc-core v0.0.0\n2serde v1.0.0\n").is_err());
        assert!(DepGraph::parse("7\n").is_err());
    }
}
