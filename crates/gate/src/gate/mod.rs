//! `cargo xtask gate <plan | collect | evaluate | approve | selftest | score | scoreboard
//! | live-report>`: the BASE-code jobs of the `crosscheck-gate`, `crosscheck-approve`,
//! `gate-selftest`, `crosscheck-scoreboard` and `crosscheck-live` workflows
//! (docs/design/crosscheck.md §14.2 to §14.4, §14.6), built on the driver in `tc_judge::driver`.
//!
//! Nothing here builds or executes PR code: PR files are read as data, and the candidate runs
//! only inside the sandbox.

pub mod approval;
mod base64;
pub mod collect;
pub mod corpus;
pub mod evaluate;
pub mod github;
pub mod live;
pub mod plan;
pub mod probes;
pub mod ratchet;
pub mod report;
pub mod scoreboard;
pub mod side;

use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use anyhow::{Context, Result, bail};
use tc_judge::driver::read_capped;

const USAGE: &str = "usage: cargo xtask gate <plan | collect | evaluate | approve | selftest | score \
     | scoreboard | live-report> --<flag> <value>...";

/// Runs the gate subcommand named by `args[0]` with the flags that follow.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    match args {
        ["plan", flags @ ..] => plan::run(root, flags),
        ["collect", flags @ ..] => collect::run(flags),
        ["evaluate", flags @ ..] => evaluate::run(root, flags),
        ["approve", flags @ ..] => approval::run(flags),
        ["selftest", flags @ ..] => probes::run(root, flags),
        ["score", flags @ ..] => scoreboard::run_score(root, flags),
        ["scoreboard", flags @ ..] => scoreboard::run_append(flags),
        ["live-report", flags @ ..] => live::run(root, flags),
        _ => bail!("{USAGE}"),
    }
}

/// The legacy toolchain file, which rustup reads before `rust-toolchain.toml` and which can name
/// a toolchain by path.
pub(crate) const LEGACY_TOOLCHAIN: &str = "rust-toolchain";

/// Whether the checkout at `root` may hold a legacy toolchain file: it exists, or cannot be ruled
/// out.
pub(crate) fn has_legacy_toolchain(root: &Path) -> bool {
    !matches!(
        std::fs::symlink_metadata(root.join(LEGACY_TOOLCHAIN)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound
    )
}

/// Reads the file at `path`, failing if it holds more than `cap` bytes or is a symlink.
pub(crate) fn read_file_capped(path: &Path, cap: u64) -> Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))?;
    read_capped("file", file, cap).with_context(|| format!("reading {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::scratch;

    #[test]
    fn read_file_capped_accepts_the_cap_and_rejects_one_byte_more() {
        let dir = scratch("read-capped");
        let path = dir.path().join("f");
        std::fs::write(&path, b"1234").unwrap();
        assert_eq!(read_file_capped(&path, 4).unwrap(), b"1234");
        assert!(read_file_capped(&path, 3).is_err());
        assert!(read_file_capped(&dir.path().join("missing"), 3).is_err());
    }

    #[test]
    fn read_file_capped_refuses_a_symlink() {
        let dir = scratch("read-capped-link");
        let target = dir.path().join("target");
        std::fs::write(&target, b"1234").unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(read_file_capped(&link, 4).is_err());
    }

    #[test]
    fn run_unknown_subcommand_is_a_usage_error() {
        let err = run(Path::new("."), &["publish"]).unwrap_err();
        assert!(err.to_string().starts_with("usage:"), "{err}");
    }
}
