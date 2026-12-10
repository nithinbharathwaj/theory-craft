//! `cargo xtask crosscheck run --kind l0-numerics`: the non-gating acceptance check of an eval
//! kind before it joins the protected inventory (docs/design/crosscheck.md §14.5).
//!
//! It scores every case of the numerics corpus in `.cache/harness/gen_numerics/` and prints one
//! line per function. Functions without an implementation are reported as unimplemented and do
//! not fail the run; any failed case does.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::flags::Flags;
use tc_crosscheck::numerics::{self, Score};

/// The corpus directory `cargo xtask harness run gen_numerics` writes.
const CORPUS_DIR: &str = ".cache/harness/gen_numerics";
/// The approved numerics exceptions.
const EXCEPTIONS: &str = "tests/crosscheck/numerics-exceptions.toml";
/// Failed ids printed per function.
const SHOWN_FAILURES: usize = 10;

/// Runs `cargo xtask crosscheck run` with the flags after `run`.
pub fn command(root: &Path, args: &[&str]) -> Result<()> {
    run(root, Flags::parse(args, &["kind"])?.get("kind")?)
}

/// Runs the acceptance check of eval kind `kind`.
pub fn run(root: &Path, kind: &str) -> Result<()> {
    if kind != "l0-numerics" {
        bail!("crosscheck run supports --kind l0-numerics only, not {kind:?}");
    }
    let scores = score_corpus(root)?;
    print!("{}", report(&scores));
    let failed: usize = scores.values().map(|score| score.failures.len()).sum();
    if failed > 0 {
        bail!("{failed} l0-numerics case(s) failed");
    }
    Ok(())
}

/// The per-function scores of every `*.jsonl` file in the corpus directory.
fn score_corpus(root: &Path) -> Result<BTreeMap<String, Score>> {
    let exceptions_path = root.join(EXCEPTIONS);
    let exceptions = numerics::parse_exceptions(
        &fs::read_to_string(&exceptions_path)
            .with_context(|| format!("reading {}", exceptions_path.display()))?,
    )?;
    let dir = root.join(CORPUS_DIR);
    let mut files: Vec<_> = fs::read_dir(&dir)
        .with_context(|| {
            format!(
                "listing {}; run `cargo xtask harness run gen_numerics`",
                dir.display()
            )
        })?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    files.retain(|path| path.extension().is_some_and(|ext| ext == "jsonl"));
    files.sort();
    let mut scores = BTreeMap::new();
    for path in files {
        let text =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        numerics::tally(&text, &exceptions, &mut scores)
            .with_context(|| format!("in {}", path.display()))?;
    }
    Ok(scores)
}

/// One line per function: cases, exact matches, excepted matches, max ULPs and failures.
fn report(scores: &BTreeMap<String, Score>) -> String {
    let mut out = format!(
        "{:<16} {:>6} {:>6} {:>8} {:>8} {:>6}  status\n",
        "fn", "cases", "exact", "excepted", "max_ulps", "failed"
    );
    for (function, score) in scores {
        let status = if score.unimplemented {
            "unimplemented".to_owned()
        } else if score.failures.is_empty() {
            "pass".to_owned()
        } else {
            let shown: Vec<&str> = score
                .failures
                .iter()
                .take(SHOWN_FAILURES)
                .map(String::as_str)
                .collect();
            format!("FAIL {}", shown.join(" "))
        };
        out.push_str(&format!(
            "{function:<16} {:>6} {:>6} {:>8} {:>8} {:>6}  {status}\n",
            score.cases,
            score.exact,
            score.excepted,
            score.max_ulps,
            score.failures.len()
        ));
    }
    out
}
