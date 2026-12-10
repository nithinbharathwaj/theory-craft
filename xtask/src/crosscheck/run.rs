//! `cargo xtask crosscheck run --kind l0-numerics|l0-helpers [--target wasm32]`: the non-gating
//! acceptance check of an eval kind before it joins the protected inventory
//! (docs/design/crosscheck.md §14.5).
//!
//! Both kinds read the numerics corpus in `.cache/harness/gen_numerics/`: `l0-numerics` scores
//! the Lua primitives and operators, `l0-helpers` the helpers PoB defines. It prints one line per
//! function of the kind; any failed case, or an unimplemented helper, fails the run. With
//! `--target wasm32` the scoring runs as WebAssembly: the `l0-numerics` binary of
//! `tc-crosscheck` is built for `wasm32-wasip1` and run by Node's built-in WASI, with the
//! repository preopened read-only as `/repo`.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use tc_crosscheck::numerics::{self, Kind};

use crate::flags::Flags;

/// Where the repository appears inside the WASI sandbox.
const GUEST_ROOT: &str = "/repo";

/// Runs `l0-numerics.wasm` (argv 1) under WASI with `root` (argv 2) preopened as `/repo`
/// (argv 3) and the eval kind (argv 4), and exits with its exit code.
const WASI_RUNNER: &str = r"
const { WASI } = require('node:wasi');
const { readFileSync } = require('node:fs');
const [wasm, root, guest, kind] = process.argv.slice(1);
const wasi = new WASI({ version: 'preview1', args: ['l0-numerics', guest, kind],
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

/// Runs `cargo xtask crosscheck run` with the flags after `run`: `--kind`, and optionally
/// `--target`.
pub fn command(root: &Path, args: &[&str]) -> Result<()> {
    if let ["--kind", kind] = args {
        return run(root, kind, Target::Native);
    }
    let flags = Flags::parse(args, &["kind", "target"])?;
    run(
        root,
        flags.get("kind")?,
        Target::parse(flags.get("target")?)?,
    )
}

/// Runs the acceptance check of eval kind `kind` on `target`.
pub fn run(root: &Path, kind: &str, target: Target) -> Result<()> {
    let Some(kind) = Kind::parse(kind) else {
        bail!("crosscheck run supports --kind l0-numerics or l0-helpers, not {kind:?}");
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
        Target::Wasm32 => {
            let wasm = build_wasm(root)?;
            let status = Command::new("node")
                .args(["--no-warnings", "-e", WASI_RUNNER])
                .arg(&wasm)
                .arg(root)
                .arg(GUEST_ROOT)
                .arg(name)
                .status()
                .context("starting node")?;
            ensure!(
                status.success(),
                "{name} under wasm32-wasip1 failed: {status}"
            );
            Ok(())
        }
    }
}

/// Builds the `l0-numerics` binary for `wasm32-wasip1` (release) and returns its path.
fn build_wasm(root: &Path) -> Result<PathBuf> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(cargo)
        .current_dir(root)
        .args([
            "build",
            "--release",
            "-p",
            "tc-crosscheck",
            "--bin",
            "l0-numerics",
        ])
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
        .filter(|message| message["target"]["name"] == "l0-numerics")
        .find_map(|message| message["executable"].as_str().map(PathBuf::from))
        .context("cargo build reported no l0-numerics executable")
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
            &["--kind", "l1-parser"],
            &["--kind", "l0-numerics", "--target", "x86"],
            &["--kind", "l0-helpers", "--target", "arm"],
            &["--kind", "l0-numerics", "--extra", "1"],
        ] {
            assert!(command(root, args).is_err(), "{args:?}");
        }
    }
}
