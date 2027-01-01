//! `cargo xtask codegen [--check]`: generates the typed outputs of `tc-core`
//! (`crates/core/src/stats/generated.rs`) from `crates/core/stats/outputs.toml` (PLAN M1-03).
//! With `--check` it compares the committed file instead of writing it.

mod emit;
mod spec;

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use crate::freshness::{self, Mode, Rendered};

/// The specification, relative to the repository root.
const SPEC: &str = "crates/core/stats/outputs.toml";
/// The generated file, relative to the repository root.
pub const GENERATED: &str = "crates/core/src/stats/generated.rs";
/// The command line, for messages.
const COMMAND: &str = "codegen";

/// Runs `cargo xtask codegen`: writes the generated file, or with `--check` (`args`) compares it
/// with the committed one and writes nothing.
///
/// # Errors
///
/// Fails on other arguments; if the specification is missing or invalid (see `outputs.toml`);
/// on an I/O error; and with `--check`, if the committed file differs.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let mode = Mode::parse(args, "cargo xtask codegen [--check]")?;
    let text = fs::read_to_string(root.join(SPEC)).with_context(|| format!("reading {SPEC}"))?;
    let spec = spec::parse(&text).with_context(|| SPEC.to_owned())?;
    let rendered = Rendered {
        path: GENERATED.to_owned(),
        text: emit::render(&spec, SPEC),
    };
    freshness::apply(root, &[rendered], mode, COMMAND)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    #[test]
    fn committed_generated_code_is_current() {
        run(&root(), &["--check"]).unwrap();
    }

    #[test]
    fn run_rejects_other_arguments() {
        for args in [&["--write"][..], &["--check", "x"]] {
            let err = run(&root(), args).unwrap_err();
            assert!(format!("{err}").contains("usage"), "{args:?}");
        }
    }
}
