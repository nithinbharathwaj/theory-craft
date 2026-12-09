//! `cargo xtask gate <plan | collect | evaluate>`: the BASE-code jobs of the `crosscheck-gate` workflow
//! (docs/design/crosscheck.md §14.2), built on the driver in `tc_crosscheck::driver`.
//!
//! Nothing here builds or executes PR code: PR files are read as data, and the candidate runs
//! only inside the sandbox.

pub mod collect;
pub mod evaluate;
pub mod github;
pub mod plan;
pub mod report;

use std::fs::File;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, bail};

const USAGE: &str = "usage: cargo xtask gate <plan | collect | evaluate> --<flag> <value>...";

/// Runs the gate subcommand named by `args[0]` with the flags that follow.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    match args {
        ["plan", flags @ ..] => plan::run(root, flags),
        ["collect", flags @ ..] => collect::run(flags),
        ["evaluate", flags @ ..] => evaluate::run(flags),
        _ => bail!("{USAGE}"),
    }
}

/// Reads the regular file at `path`, failing if it holds more than `cap` bytes.
pub(crate) fn read_capped(path: &Path, cap: u64) -> Result<Vec<u8>> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(cap + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("reading {}", path.display()))?;
    if bytes.len() as u64 > cap {
        bail!("{} is over the cap of {cap} bytes", path.display());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::scratch;

    #[test]
    fn read_capped_accepts_the_cap_and_rejects_one_byte_more() {
        let dir = scratch("read-capped");
        let path = dir.join("f");
        std::fs::write(&path, b"1234").unwrap();
        assert_eq!(read_capped(&path, 4).unwrap(), b"1234");
        assert!(read_capped(&path, 3).is_err());
        assert!(read_capped(&dir.join("missing"), 3).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn run_unknown_subcommand_is_a_usage_error() {
        let err = run(Path::new("."), &["publish"]).unwrap_err();
        assert!(err.to_string().starts_with("usage:"), "{err}");
    }
}
