//! Repository automation, run as `cargo xtask <command>`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use xtask::{deps_check, doc_examples};

const USAGE: &str = "usage: cargo xtask <deps-check | doc-examples>";

fn main() -> Result<()> {
    let root = workspace_root()?;
    match std::env::args().nth(1).as_deref() {
        Some("deps-check") => deps_check::run(&root),
        Some("doc-examples") => doc_examples::run(&root),
        _ => bail!("{USAGE}"),
    }
}

fn workspace_root() -> Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .context("xtask manifest directory has no parent")
}
