//! `cargo xtask gate plan`: the BASE-code jobs of the `crosscheck-gate` workflow
//! (docs/design/crosscheck.md §14.2), built on the driver in `tc_crosscheck::driver`.
//!
//! Nothing here builds or executes PR code: PR files are read as data, and the candidate runs
//! only inside the sandbox.

pub mod plan;

use std::path::Path;

use anyhow::{Result, bail};

const USAGE: &str = "usage: cargo xtask gate plan --<flag> <value>...";

/// Runs the gate subcommand named by `args[0]` with the flags that follow.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    match args {
        ["plan", flags @ ..] => plan::run(root, flags),
        _ => bail!("{USAGE}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_unknown_subcommand_is_a_usage_error() {
        let err = run(Path::new("."), &["publish"]).unwrap_err();
        assert!(err.to_string().starts_with("usage:"), "{err}");
    }
}
