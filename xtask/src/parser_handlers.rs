//! `cargo xtask parser-handlers [--check | --list]`: writes the registry coverage report under
//! `tests/crosscheck/meta/parser_handlers/`, one file per handler group, from the committed
//! parser tables and the handlers (design note 0017). `--list` prints each function without a
//! current handler, with the fingerprint a binding of it is written against, and writes nothing.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use tc_crosscheck::data::{load_dir, load_rules};
use tc_crosscheck::l1_parser::{SECTIONS, sections};
use tc_crosscheck::parser_coverage::{DIR, listing, render};

use crate::crosscheck::run::data_dir;
use crate::freshness::{self, Mode, Rendered};

/// The command line, for messages.
const COMMAND: &str = "parser-handlers";

/// Runs `cargo xtask parser-handlers` with `args`.
///
/// # Errors
///
/// Fails on other arguments; if the data or the sections cannot be read or the parser tables do
/// not load; if a handler's function is missing from the tables; on an I/O error; and with
/// `--check`, if a committed file differs.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let list = args == ["--list"];
    let mode = if list {
        Mode::Check
    } else {
        Mode::parse(args, "cargo xtask parser-handlers [--check | --list]")?
    };
    let text =
        fs::read_to_string(root.join(SECTIONS)).with_context(|| format!("reading {SECTIONS}"))?;
    let dir = data_dir(root)?;
    let data = load_dir(&dir).with_context(|| format!("loading {}", dir.display()))?;
    let rules = load_rules(&dir, &data)
        .with_context(|| format!("loading the parser tables of {}", dir.display()))?;
    let lines = sections(&text).with_context(|| format!("parsing {SECTIONS}"))?;
    let coverage = (rules.handler_coverage(&lines)).context("binding the handlers")?;
    if list {
        print!("{}", listing(&coverage));
        return Ok(());
    }
    let files: Vec<Rendered> = render(&coverage, &text)
        .context("rendering the report")?
        .into_iter()
        .map(|file| Rendered {
            path: format!("{DIR}/{}", file.name),
            text: file.text,
        })
        .collect();
    if mode == Mode::Write {
        fs::create_dir_all(root.join(DIR)).with_context(|| format!("creating {DIR}"))?;
    }
    freshness::apply(root, &files, mode, COMMAND)
}
