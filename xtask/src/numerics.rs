//! `cargo xtask numerics-scan [--check]`: reads PoB's calc and item sources and `Classes/PassiveTree.lua` at the pin as data,
//! builds the inventory of numeric primitives they use, checks that the corpus written by
//! `harness/lua/gen_numerics.lua` covers it (docs/design/crosscheck.md §8.1), and only then writes
//! `tests/crosscheck/meta/numerics_inventory.toml`. With `--check` it writes nothing and fails if
//! the committed inventory differs.

mod corpus;
mod inventory;
pub(crate) mod lexer;
mod operator;
mod scan;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};

use crate::pob::{self, PobLock};
use corpus::Corpus;
use inventory::Inventory;
use scan::Findings;

/// The inventory, relative to the repository root.
const INVENTORY: &str = "tests/crosscheck/meta/numerics_inventory.toml";
/// The corpus directory, relative to the repository root.
const CORPUS: &str = ".cache/harness/gen_numerics";
/// The schema every corpus line must satisfy.
const SCHEMA: &str = "tests/crosscheck/schema/l0-numerics.v1.json";
/// The sources scanned besides `Modules/Calc*.lua`, relative to PoB's `src/`.
const SOURCES: &[&str] = &[
    "Classes/Item.lua",
    "Classes/PassiveTree.lua",
    "Classes/ModDB.lua",
    "Classes/ModList.lua",
    "Classes/ModStore.lua",
    "Modules/Common.lua",
    "Modules/ItemTools.lua",
    "Modules/ModParser.lua",
    "Modules/ModTools.lua",
    "Data/Global.lua",
];

/// What the command does with the inventory once the corpus covers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Write it.
    Write,
    /// Compare it with the committed file and write nothing.
    Check,
}

/// Scans the pinned PoB checkout, checks the corpus against the inventory, then writes the
/// inventory or, with `--check`, compares it with the committed one. `args` is empty or
/// `["--check"]`.
///
/// # Errors
///
/// Fails on any other `args`; if the PoB checkout is missing or not at the pinned commit; if a
/// source cannot be read or scanned; if the corpus is missing, malformed or does not cover the
/// inventory (nothing is written then); and, with `--check`, if the committed inventory differs
/// from the scan.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let mode = match args {
        [] => Mode::Write,
        ["--check"] => Mode::Check,
        _ => bail!("usage: cargo xtask numerics-scan [--check]"),
    };
    let lock = PobLock::load(root)?;
    let checkout = lock.checkout(root);
    ensure!(
        checkout.is_dir(),
        "{} is missing; run `cargo xtask pob fetch`",
        checkout.display()
    );
    pob::verify(&checkout, &lock.commit)?;
    let src = checkout.join("src");
    let files = source_files(&src)?;
    let mut findings = Findings::default();
    let mut operators = BTreeMap::new();
    for file in &files {
        let path = src.join(file);
        let text =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let scanned = lexer::tokenize(&text).and_then(|tokens| {
            operator::count(&tokens, &mut operators);
            scan::scan_chunk(&tokens, &mut findings)
        });
        scanned.with_context(|| format!("scanning {file}"))?;
    }
    let inventory = Inventory::new(&lock.commit, files, findings, operators)?;
    let text = inventory.to_toml()?;
    let corpus = Corpus::read(&root.join(CORPUS), &root.join(SCHEMA), &inventory.names())?;
    inventory.check(&corpus)?;
    println!("numerics-scan: the corpus in {CORPUS} covers the inventory");
    match mode {
        Mode::Write => {
            fs::write(root.join(INVENTORY), text)
                .with_context(|| format!("writing {INVENTORY}"))?;
            println!("numerics-scan: wrote {INVENTORY}: {}", inventory.summary());
        }
        Mode::Check => {
            let committed = fs::read_to_string(root.join(INVENTORY))
                .with_context(|| format!("reading {INVENTORY}"))?;
            ensure!(
                committed == text,
                "{INVENTORY} differs from the scan; run `cargo xtask numerics-scan`"
            );
            println!("numerics-scan: {INVENTORY} is current");
        }
    }
    Ok(())
}

/// `Modules/Calc*.lua` in name order, then [`SOURCES`].
fn source_files(src: &Path) -> Result<Vec<String>> {
    let modules = src.join("Modules");
    let mut calc = Vec::new();
    for entry in fs::read_dir(&modules).with_context(|| format!("listing {}", modules.display()))? {
        let name = entry?.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("Calc") && name.ends_with(".lua") {
            calc.push(format!("Modules/{name}"));
        }
    }
    ensure!(
        !calc.is_empty(),
        "no Modules/Calc*.lua in {}",
        src.display()
    );
    calc.sort();
    calc.extend(SOURCES.iter().map(|s| (*s).to_owned()));
    Ok(calc)
}
