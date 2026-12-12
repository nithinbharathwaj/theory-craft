//! Runs the `tc` binary in a directory and reads what it printed.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The fixture the command tests run on.
pub const FIXTURE: &str = "empty-warrior-l1";

/// The repository root.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// Runs `tc args` in `dir`.
pub fn tc(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tc"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

/// What the command printed on standard output.
pub fn stdout(out: &Output) -> &str {
    std::str::from_utf8(&out.stdout).unwrap()
}

/// What the command printed on standard error.
pub fn stderr(out: &Output) -> &str {
    std::str::from_utf8(&out.stderr).unwrap()
}

/// Checks that each `(dir, args, message)` case exits with failure, prints `message` on
/// standard error and nothing on standard output.
pub fn assert_failures(cases: &[(&Path, &[&str], &str)]) {
    for (dir, args, message) in cases {
        let out = tc(dir, args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert_eq!(stderr(&out), *message, "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
}
