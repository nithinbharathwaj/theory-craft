//! `tc-gate`: the binary the `crosscheck-gate`, `crosscheck-approve`, `gate-selftest`,
//! `crosscheck-scoreboard` and `crosscheck-live` workflows build from BASE and run.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

const USAGE: &str = "usage: tc-gate <plan | collect | evaluate | approve | selftest | score \
                     | scoreboard | live-report> ... \
                     | guard --base <sha> --head <sha> --repository <owner/name> --pr <n>";

fn main() -> Result<()> {
    let root = workspace_root()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["guard", rest @ ..] => tc_gate::guard::run(&root, rest),
        #[cfg(unix)]
        [_, ..] => tc_gate::gate::run(&root, &args),
        _ => bail!("{USAGE}"),
    }
}

fn workspace_root() -> Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .map(Path::to_path_buf)
        .context("the tc-gate manifest directory is not two levels below the workspace")
}
