//! Repository automation, run as `cargo xtask <command>`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use xtask::{coverage_check, deps_check, doc_examples};

const USAGE: &str = "usage: cargo xtask <deps-check | doc-examples | \
                     coverage-check <summary.json> | gate <plan | collect | evaluate> ... | \
                     guard --base <sha> --head <sha>>";

fn main() -> Result<()> {
    let root = workspace_root()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["deps-check"] => deps_check::run(&root),
        ["doc-examples"] => doc_examples::run(&root),
        ["coverage-check", report] => coverage_check::run(&root, Path::new(report)),
        ["guard", rest @ ..] => xtask::guard::run(&root, rest),
        #[cfg(unix)]
        ["gate", rest @ ..] => xtask::gate::run(&root, rest),
        _ => bail!("{USAGE}"),
    }
}

fn workspace_root() -> Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .context("xtask manifest directory has no parent")
}
