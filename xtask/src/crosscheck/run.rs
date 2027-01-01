//! `cargo xtask crosscheck run [--base <rev>] --kind l0-numerics|l0-helpers|l0-moddb|l0-luapat|l1-parser|l3-items [--target wasm32]`: the
//! non-gating acceptance check of an eval kind before it joins the protected inventory
//! (docs/design/crosscheck.md §14.5).
//!
//! `l0-numerics` and `l0-helpers` read the numerics corpus in `.cache/harness/gen_numerics/`:
//! `l0-numerics` scores the Lua primitives and operators, `l0-helpers` the helpers PoB defines.
//! They print one line per function of the kind; any failed case, or an unimplemented helper,
//! fails the run. `l0-moddb` replays the L0 ModDB corpus in `.cache/harness/gen_l0/` and prints
//! one line per slice group; any failed record fails the run. `l0-luapat` replays the luapat
//! corpus in `.cache/harness/gen_luapat/` natively and prints one line per source; any failed
//! record fails the run. `l1-parser` parses the L1 corpora in `.cache/harness/gen_l1/` and
//! `.cache/harness/gen_l1_synth/` natively with the cold parser over the committed parser tables,
//! prints the scores overall and by origin, form, handler group and synthetic case, and fails
//! when a line is answered other than as its record allows, or its request fails, as when the
//! budget runs out ([`l1_parser::score`]). `l3-items` reads the L3 item corpus in `.cache/harness/gen_l3/` with
//! `tc-item` and the bases of the committed game data, prints one line per source, and fails
//! when the scores fall short of the committed baseline [`l3_items::BASELINE`], or that baseline
//! allows more than its copy at the merge base of `HEAD` and `--base` (`origin/main` by default)
//! ([`l3_items::check`]). With `--target wasm32` the scoring
//! runs as WebAssembly: the kind's binary of `tc-crosscheck` (`l0-numerics` or `l0-moddb`) is
//! built for `wasm32-wasip1` and run by Node's built-in WASI, with the repository preopened
//! read-only as `/repo`.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use tc_crosscheck::data::{load_dir, load_rules};
use tc_crosscheck::numerics::{self, Kind};
use tc_crosscheck::{l0_luapat, l0_moddb, l1_parser, l3_items};

use crate::flags::Flags;
use crate::git;

/// Where the repository appears inside the WASI sandbox.
const GUEST_ROOT: &str = "/repo";

/// The eval kind of the L0 ModDB corpus.
const MODDB: &str = "l0-moddb";

/// The eval kind of the L0 luapat corpus.
const LUAPAT: &str = "l0-luapat";

/// The eval kind of the L1 corpora in parser mode.
const L1_PARSER: &str = "l1-parser";

/// The eval kind of the L3 item corpus.
const L3_ITEMS: &str = "l3-items";

/// Runs the binary `name.wasm` (argv 1, 2) under WASI with `root` (argv 3) preopened as
/// `/repo` (argv 4) and the binary's further arguments, and exits with its exit code.
const WASI_RUNNER: &str = r"
const { WASI } = require('node:wasi');
const { readFileSync } = require('node:fs');
const [name, wasm, root, guest, ...rest] = process.argv.slice(1);
const wasi = new WASI({ version: 'preview1', args: [name, guest, ...rest],
  preopens: { [guest]: root }, returnOnExit: true });
WebAssembly.instantiate(readFileSync(wasm), wasi.getImportObject())
  .then(({ instance }) => { process.exitCode = wasi.start(instance); });
";

/// Where to run the scoring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// In this process.
    Native,
    /// As `wasm32-wasip1` under Node.
    Wasm32,
}

impl Target {
    /// The target a `--target` value names.
    pub fn parse(text: &str) -> Result<Self> {
        match text {
            "native" => Ok(Self::Native),
            "wasm32" => Ok(Self::Wasm32),
            _ => bail!("--target is native or wasm32, not {text:?}"),
        }
    }
}

/// Runs `cargo xtask crosscheck run` with the flags after `run`: optionally `--base` first, then
/// `--kind`, and optionally `--target`.
pub fn command(root: &Path, args: &[&str]) -> Result<()> {
    let (base, args) = match args {
        ["--base", base, rest @ ..] => (*base, rest),
        _ => (DEFAULT_BASE, args),
    };
    if let ["--kind", kind] = args {
        return run(root, kind, Target::Native, base);
    }
    let flags = Flags::parse(args, &["kind", "target"])?;
    run(
        root,
        flags.get("kind")?,
        Target::parse(flags.get("target")?)?,
        base,
    )
}

/// The revision whose merge base with `HEAD` holds the baseline `l3-items` starts from.
const DEFAULT_BASE: &str = "origin/main";

/// Runs the acceptance check of eval kind `kind` on `target`; `l3-items` also holds its baseline
/// to the one at the merge base of `HEAD` and `base`.
pub fn run(root: &Path, kind: &str, target: Target, base: &str) -> Result<()> {
    if kind == MODDB {
        return match target {
            Target::Native => run_moddb(root),
            Target::Wasm32 => run_wasm(root, MODDB, &[]),
        };
    }
    if kind == LUAPAT {
        ensure!(target == Target::Native, "{LUAPAT} runs natively only");
        return run_luapat(root);
    }
    if kind == L1_PARSER {
        ensure!(target == Target::Native, "{L1_PARSER} runs natively only");
        return run_l1_parser(root);
    }
    if kind == L3_ITEMS {
        ensure!(target == Target::Native, "{L3_ITEMS} runs natively only");
        return run_l3_items(root, base);
    }
    let Some(kind) = Kind::parse(kind) else {
        bail!(
            "crosscheck run supports --kind l0-numerics, l0-helpers, l0-moddb, l0-luapat, \
             l1-parser or l3-items, not {kind:?}"
        );
    };
    let name = kind.name();
    match target {
        Target::Native => {
            let scores = numerics::score_repo(root, kind).with_context(
                || "scoring the numerics corpus; run `cargo xtask harness run gen_numerics` first",
            )?;
            print!("{}", numerics::report(&scores));
            let failed = numerics::failed(&scores);
            ensure!(
                failed == 0,
                "{failed} {name} case(s) failed or unimplemented"
            );
            Ok(())
        }
        Target::Wasm32 => run_wasm(root, "l0-numerics", &[name]),
    }
}

fn run_moddb(root: &Path) -> Result<()> {
    let scores = l0_moddb::score_repo(root).with_context(|| {
        "scoring the L0 ModDB corpus; run `cargo xtask harness run gen_l0` and `dump_data` first"
    })?;
    print!("{}", l0_moddb::report(&scores));
    let failed = l0_moddb::failed(&scores);
    ensure!(failed == 0, "{failed} {MODDB} record(s) failed");
    Ok(())
}

fn run_luapat(root: &Path) -> Result<()> {
    let scores = l0_luapat::score_repo(root)
        .context("scoring the L0 luapat corpus; run `cargo xtask harness run gen_luapat` first")?;
    print!("{}", l0_luapat::report(&scores));
    let failed = l0_luapat::failed(&scores);
    ensure!(failed == 0, "{failed} {LUAPAT} record(s) failed");
    Ok(())
}

/// The one generated data directory under `data/`.
pub(crate) fn data_dir(root: &Path) -> Result<PathBuf> {
    let dirs = crate::data::generated_dirs(&root.join("data"))?;
    let [dir] = dirs.as_slice() else {
        bail!("data/ holds {} generated directories, not one", dirs.len());
    };
    Ok(root.join("data").join(dir))
}

fn run_l1_parser(root: &Path) -> Result<()> {
    let dir = data_dir(root)?;
    let data = load_dir(&dir).with_context(|| format!("loading {}", dir.display()))?;
    let rules = load_rules(&dir, &data)
        .with_context(|| format!("loading the parser tables of {}", dir.display()))?;
    let scores = l1_parser::score_repo(root, &rules).context(
        "scoring the L1 corpora; run `cargo xtask harness run gen_l1 L4` and \
         `cargo xtask harness run gen_l1_synth` first",
    )?;
    print!("{}", l1_parser::report(&scores));
    let wrong = l1_parser::wrong(&scores);
    ensure!(wrong == 0, "{wrong} {L1_PARSER} line(s) answered wrongly");
    let errored = l1_parser::errored(&scores);
    ensure!(errored == 0, "{errored} {L1_PARSER} request(s) failed");
    Ok(())
}

fn run_l3_items(root: &Path, base: &str) -> Result<()> {
    let dir = data_dir(root)?;
    let data = load_dir(&dir).with_context(|| format!("loading {}", dir.display()))?;
    let scores = l3_items::score_repo(root, &data).context(
        "scoring the L3 item corpus; run `cargo xtask harness run gen_l3 L4 L3/paste.jsonl` first",
    )?;
    print!("{}", l3_items::report(&scores));
    let path = root.join(l3_items::BASELINE);
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let base = base_baseline(root, base)?;
    let failures = l3_items::check(&scores, &l3_items::Baseline::parse(&text)?, base.as_ref());
    for failure in &failures {
        eprintln!("{L3_ITEMS}: {failure}");
    }
    ensure!(
        failures.is_empty(),
        "{L3_ITEMS}: {} shortfall(s) against {}",
        failures.len(),
        l3_items::BASELINE
    );
    Ok(())
}

/// The `l3-items` baseline at the merge base of `HEAD` and `base`, or `None` when it has none.
fn base_baseline(root: &Path, base: &str) -> Result<Option<l3_items::Baseline>> {
    /// Git output above this is not a commit id or a baseline.
    const CAP: u64 = 1 << 20;
    let commit = git::output(root, &["merge-base", "HEAD", base], CAP)
        .with_context(|| format!("finding the merge base of HEAD and {base}"))?;
    let commit = String::from_utf8(commit)?.trim().to_owned();
    let listed = git::output(
        root,
        &["ls-tree", "--name-only", &commit, "--", l3_items::BASELINE],
        CAP,
    )?;
    if listed.is_empty() {
        println!("{L3_ITEMS}: no baseline at {commit}, so none to hold this one to");
        return Ok(None);
    }
    let spec = format!("{commit}:{}", l3_items::BASELINE);
    let text = String::from_utf8(git::output(root, &["show", &spec], CAP)?)?;
    l3_items::Baseline::parse(&text)
        .map(Some)
        .with_context(|| format!("reading the baseline at {commit}"))
}

/// Builds `tc-crosscheck`'s binary `bin` for `wasm32-wasip1` and runs it under Node's WASI with
/// the repository and `args`.
fn run_wasm(root: &Path, bin: &str, args: &[&str]) -> Result<()> {
    let wasm = build_wasm(root, bin)?;
    let status = Command::new("node")
        .args(["--no-warnings", "-e", WASI_RUNNER, bin])
        .arg(&wasm)
        .arg(root)
        .arg(GUEST_ROOT)
        .args(args)
        .status()
        .context("starting node")?;
    ensure!(
        status.success(),
        "{bin} under wasm32-wasip1 failed: {status}"
    );
    Ok(())
}

/// Builds `tc-crosscheck`'s binary `bin` for `wasm32-wasip1` (release) and returns its path.
fn build_wasm(root: &Path, bin: &str) -> Result<PathBuf> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(cargo)
        .current_dir(root)
        .args(["build", "--release", "-p", "tc-crosscheck", "--bin", bin])
        .args([
            "--target",
            "wasm32-wasip1",
            "--message-format=json-render-diagnostics",
        ])
        .output()
        .context("running cargo build for wasm32-wasip1")?;
    ensure!(
        output.status.success(),
        "cargo build for wasm32-wasip1 failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).context("cargo output is not UTF-8")?;
    stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|message| message["target"]["name"] == bin)
        .find_map(|message| message["executable"].as_str().map(PathBuf::from))
        .with_context(|| format!("cargo build reported no {bin} executable"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_rejects_bad_flags_kinds_and_targets() {
        let root = Path::new("/nonexistent");
        for args in [
            &[][..],
            &["--kind"],
            &["--target", "wasm32"],
            &["--kind", "l1-parser", "--target", "wasm32"],
            &["--kind", "l2-parser"],
            &["--kind", "l0-numerics", "--target", "x86"],
            &["--kind", "l0-helpers", "--target", "arm"],
            &["--kind", "l0-moddb", "--target", "x86"],
            &["--kind", "l0-luapat", "--target", "wasm32"],
            &["--kind", "l3-items", "--target", "wasm32"],
            &["--kind", "l0-numerics", "--extra", "1"],
        ] {
            assert!(command(root, args).is_err(), "{args:?}");
        }
    }
}
