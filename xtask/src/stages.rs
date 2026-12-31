//! `cargo xtask stages scan [--check]`: scans PoB's calc path at the pin for assignments
//! `output.X = …` and writes `tests/crosscheck/meta/stages.static.toml`, the keys assigned there
//! that no installed trace writes, a freshness helper (docs/design/crosscheck.md §7.3). It first
//! re-checks the premise of the output proxies (§7.1): no iteration or raw access applied to an
//! output table, and fails, writing nothing, on any.

pub(crate) mod scan;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::freshness::{self, Mode, Rendered};
use crate::numerics::lexer::{self, Kind, Token};
use crate::pob::{self, PobLock};
use crate::traces;
use scan::Findings;

/// The generated file, relative to the repository root.
const STAGES: &str = "tests/crosscheck/meta/stages.static.toml";
/// The command line, for messages.
const COMMAND: &str = "stages scan";
/// The sources scanned besides `Modules/Calc*.lua` and `Data/Skills/*.lua`, relative to PoB's
/// `src/`: the rest of the code a calculation runs with an output in reach.
const SOURCES: &[&str] = &[
    "Classes/ModDB.lua",
    "Classes/ModList.lua",
    "Classes/ModStore.lua",
    "Modules/Common.lua",
];

/// A raw access over an output that cannot run during a calculation: it lies in a local function
/// that nothing references.
#[derive(Debug)]
struct Reviewed {
    /// `<file>:<line>` at the pin.
    site: &'static str,
    /// The local function holding it, which its file may name only where it defines it.
    function: &'static str,
    /// Why the function never runs.
    reason: &'static str,
}

/// The reviewed raw accesses. A pin bump that moves or removes one, or that references its
/// function, fails the scan until it is reviewed again.
const REVIEWED: &[Reviewed] = &[Reviewed {
    site: "Modules/Calcs.lua:69",
    function: "infoDump",
    reason: "prettyPrintTable(env.player.output) in a debug dump whose only call \
             (Calcs.lua:928) is commented out",
}];

// Spec: crosscheck.md §7.1, §7.3. The trace's proxies are invisible to iteration and raw access,
// so every such use over an output must be absent or reviewed as unreachable.
/// Fails on any raw access in `found` that is not in [`REVIEWED`], on a reviewed site that the
/// scan no longer finds, and on a reviewed site whose function is in `referenced`.
fn check_raw_access(found: &[String], referenced: &[&str]) -> Result<()> {
    let unreviewed: Vec<&str> = found
        .iter()
        .map(String::as_str)
        .filter(|site| !REVIEWED.iter().any(|reviewed| reviewed.site == *site))
        .collect();
    ensure!(
        unreviewed.is_empty(),
        "iteration or raw access over an output table, which the trace's proxies cannot see \
         (crosscheck.md §7.1): {}",
        unreviewed.join(", ")
    );
    let stale: Vec<&str> = REVIEWED
        .iter()
        .map(|reviewed| reviewed.site)
        .filter(|site| !found.iter().any(|f| f == site))
        .collect();
    ensure!(
        stale.is_empty(),
        "reviewed raw-access sites the scan no longer finds; review them again: {}",
        stale.join(", ")
    );
    let reachable: Vec<String> = REVIEWED
        .iter()
        .filter(|reviewed| referenced.contains(&reviewed.function))
        .map(|reviewed| {
            format!(
                "{} in {} (reviewed as: {})",
                reviewed.site, reviewed.function, reviewed.reason
            )
        })
        .collect();
    ensure!(
        reachable.is_empty(),
        "reviewed raw-access sites whose function is now referenced, so may run; review them \
         again: {}",
        reachable.join(", ")
    );
    Ok(())
}

/// The functions of [`REVIEWED`] in `file` that `tokens` names anywhere but at their
/// `local function <name>` definition.
fn referenced_functions(file: &str, tokens: &[Token<'_>]) -> Vec<&'static str> {
    let in_file = REVIEWED.iter().filter(|reviewed| {
        reviewed
            .site
            .rsplit_once(':')
            .is_some_and(|(path, _)| path == file)
    });
    in_file
        .filter(|reviewed| {
            tokens.iter().enumerate().any(|(at, token)| {
                let definition = at
                    .checked_sub(2)
                    .and_then(|before| tokens.get(before..at))
                    .is_some_and(|before| {
                        before
                            .iter()
                            .map(|t| t.kind)
                            .eq([Kind::Name("local"), Kind::Name("function")])
                    });
                token.kind == Kind::Name(reviewed.function) && !definition
            })
        })
        .map(|reviewed| reviewed.function)
        .collect()
}

/// `stages.static.toml`.
#[derive(Debug, Serialize)]
struct StagesFile<'a> {
    schema: &'static str,
    pob_commit: &'a str,
    files: &'a [String],
    /// Distinct key paths assigned by name or string literal.
    assigned_keys: usize,
    /// Assignments whose key is computed.
    dynamic_assignments: u64,
    /// Typed path of each key no trace writes → its assignment sites.
    untraced: BTreeMap<String, Vec<String>>,
}

/// Runs `cargo xtask stages scan`: writes the file, or with `--check` (`args`) compares it with
/// the committed one and writes nothing.
///
/// # Errors
///
/// Fails on other arguments; if the PoB checkout is missing or not at the pin; if a source cannot
/// be read or tokenized; if any iteration or raw access over an output is found; if an installed
/// trace is missing or invalid; on an I/O error; and with `--check`, if the committed file
/// differs.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let mode = Mode::parse(args, "cargo xtask stages scan [--check]")?;
    let lock = PobLock::load(root)?;
    let checkout = lock.checkout(root);
    ensure!(
        checkout.is_dir(),
        "{} is missing; run `cargo xtask pob fetch`",
        checkout.display()
    );
    pob::verify(&checkout, &lock.commit)?;
    let src = checkout.join("src");
    let files = source_files(&src)?;
    let mut findings = Findings::default();
    let mut referenced = Vec::new();
    for file in &files {
        let path = src.join(file);
        let text =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let tokens = lexer::tokenize(&text).with_context(|| format!("tokenizing {file}"))?;
        scan::scan_chunk(file, &tokens, &mut findings);
        referenced.extend(referenced_functions(file, &tokens));
    }
    check_raw_access(&findings.raw_access, &referenced)?;
    println!(
        "{COMMAND}: no iteration or raw access over an output in {} files, besides {} reviewed \
         unreachable site(s)",
        files.len(),
        REVIEWED.len()
    );
    let traced = traced_keys(root)?;
    let untraced = findings
        .assigned
        .iter()
        .filter(|(path, _)| !traced.contains(last_key(path)))
        .map(|(path, sites)| (path.clone(), sites.clone()))
        .collect();
    let doc = StagesFile {
        schema: "stages-static.v1",
        pob_commit: &lock.commit,
        files: &files,
        assigned_keys: findings.assigned.len(),
        dynamic_assignments: findings.dynamic,
        untraced,
    };
    let body = toml::to_string(&doc).context("serialising")?;
    let text = format!("# Generated by `cargo xtask {COMMAND}`; do not edit.\n{body}");
    let file = Rendered {
        path: STAGES.to_owned(),
        text,
    };
    freshness::apply(root, &[file], mode, COMMAND)
}

/// The last encoded key of a typed path.
fn last_key(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The last key of every path any installed trace writes, for any actor: an `output.X` alias may
/// stand for a nested record (`pass.output` is `output.MainHand`), so a key counts as traced
/// wherever it was written.
fn traced_keys(root: &Path) -> Result<BTreeSet<String>> {
    let traces = traces::load(root)?;
    Ok(traces
        .iter()
        .flat_map(|(_, trace)| &trace.writes)
        .map(|write| last_key(&write.path).to_owned())
        .collect())
}

/// `Modules/Calc*.lua` and `Data/Skills/*.lua` in name order, then [`SOURCES`].
fn source_files(src: &Path) -> Result<Vec<String>> {
    let mut files = Vec::new();
    for (dir, prefix) in [("Modules", "Calc"), ("Data/Skills", "")] {
        let mut found = Vec::new();
        let path = src.join(dir);
        for entry in fs::read_dir(&path).with_context(|| format!("listing {}", path.display()))? {
            let name = entry?.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(prefix) && name.ends_with(".lua") {
                found.push(format!("{dir}/{name}"));
            }
        }
        ensure!(
            !found.is_empty(),
            "no {dir}/{prefix}*.lua in {}",
            src.display()
        );
        found.sort();
        files.extend(found);
    }
    files.extend(SOURCES.iter().map(|s| (*s).to_owned()));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_raw_access_allows_only_the_reviewed_sites_found_and_unreferenced() {
        let reviewed: Vec<String> = REVIEWED
            .iter()
            .map(|reviewed| reviewed.site.to_owned())
            .collect();
        assert!(check_raw_access(&reviewed, &[]).is_ok());
        let err = check_raw_access(&reviewed, &["infoDump"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("now referenced"), "{err}");
        let mut extra = reviewed;
        extra.push("Modules/CalcPerform.lua:1".to_owned());
        let err = check_raw_access(&extra, &[]).unwrap_err().to_string();
        assert!(err.contains("CalcPerform.lua:1"), "{err}");
        let err = check_raw_access(&[], &[]).unwrap_err().to_string();
        assert!(err.contains("no longer finds"), "{err}");
    }

    #[test]
    fn referenced_functions_ignores_the_definition_and_comments() {
        let referenced =
            |src: &str| referenced_functions("Modules/Calcs.lua", &lexer::tokenize(src).unwrap());
        let defined = "local function infoDump(env)\nend\n-- infoDump(env)\n";
        assert!(referenced(defined).is_empty());
        assert_eq!(
            referenced(&format!("{defined}infoDump(env)\n")),
            ["infoDump"]
        );
        assert_eq!(referenced("local f = infoDump"), ["infoDump"]);
        let other = referenced_functions(
            "Modules/CalcPerform.lua",
            &lexer::tokenize("infoDump()").unwrap(),
        );
        assert!(other.is_empty());
    }

    fn at_pin(test: &str, body: fn()) {
        let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
        if let Err(drift) = known.run(&format!("{}::{test}", file!()), body) {
            panic!("{drift}");
        }
    }

    #[test]
    fn committed_stages_file_is_at_the_pin() {
        at_pin(
            "committed_stages_file_is_at_the_pin",
            committed_stages_file_is_at_the_pin_at_pin,
        );
    }

    fn committed_stages_file_is_at_the_pin_at_pin() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = fs::read_to_string(root.join(STAGES)).unwrap();
        let doc: toml::Table = toml::from_str(&text).unwrap();
        let lock = PobLock::load(&root).unwrap();
        assert_eq!(doc["pob_commit"].as_str(), Some(lock.commit.as_str()));
    }
}
