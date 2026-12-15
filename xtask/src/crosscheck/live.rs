//! `cargo xtask crosscheck live`: asks the live oracle (docs/design/crosscheck.md §11) to build
//! every active L4 fixture and compares the golden files it answers with the committed ones, byte
//! for byte. A request the oracle fails is recorded for its fixture and the run goes on.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use anyhow::{Context, Result, ensure};

use super::{GOLDEN_DIR, Inventory};
use crate::harness::oracle::{Answer, BuildFiles, Oracle};
use crate::harness::{INPUT_ROOT, read_fixture};

const USAGE: &str = "usage: cargo xtask crosscheck live";

/// How a fixture's live build compares with its committed goldens.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Every golden file is the oracle's, byte for byte.
    Match,
    /// The named golden files differ from the oracle's or are missing.
    Drift(Vec<&'static str>),
    /// The oracle answered the request with an error.
    Refused(String),
    /// The oracle failed the request on every container it was tried on.
    Failed(String),
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Match => f.write_str("match"),
            Self::Drift(files) => write!(f, "drift in {}", files.join(", ")),
            Self::Refused(err) => write!(f, "refused: {err}"),
            Self::Failed(err) => write!(f, "failed: {err}"),
        }
    }
}

/// Runs `cargo xtask crosscheck live` on the repository at `root`: prints each active L4
/// fixture's verdict and fails unless every one matches.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    ensure!(args.is_empty(), "{USAGE}");
    let inventory = Inventory::load(root)?;
    let ids = inventory.active_l4();
    let mut oracle = Oracle::start(root)?;
    let mut differing = 0_usize;
    for id in &ids {
        let verdict = verify(root, &mut oracle, id)?;
        println!(
            "{id}: {}",
            crate::harness::printable(verdict.to_string().as_bytes())
        );
        differing += usize::from(verdict != Verdict::Match);
    }
    ensure!(
        differing == 0,
        "{differing} of {} fixtures do not match their goldens",
        ids.len()
    );
    Ok(())
}

/// The verdict on the L4 fixture `id`. A fixture or golden that cannot be read is an error.
pub(crate) fn verify(root: &Path, oracle: &mut Oracle, id: &str) -> Result<Verdict> {
    let rel = Path::new("L4").join(format!("{id}.toml"));
    let fixture = read_fixture(root, &root.join(INPUT_ROOT), &rel)?;
    let files = match oracle.scenario(fixture.json()) {
        Ok(Answer::Served(files)) => files,
        Ok(Answer::Refused(err)) => return Ok(Verdict::Refused(err)),
        Err(err) => return Ok(Verdict::Failed(format!("{err:#}"))),
    };
    compare(&root.join(GOLDEN_DIR).join("L4").join(id), &files)
}

/// Compares `files` with the golden files in `dir`.
fn compare(dir: &Path, files: &BuildFiles) -> Result<Verdict> {
    let mut drift = Vec::new();
    for (name, live) in [
        ("build.xml", &files.build_xml),
        ("golden.json", &files.golden),
        ("mods.json", &files.mods),
    ] {
        let path = dir.join(name);
        let same = match fs::read(&path) {
            Ok(committed) => committed == live.as_bytes(),
            Err(err) if err.kind() == io::ErrorKind::NotFound => false,
            Err(err) => return Err(err).with_context(|| format!("reading {}", path.display())),
        };
        if !same {
            drift.push(name);
        }
    }
    Ok(if drift.is_empty() {
        Verdict::Match
    } else {
        Verdict::Drift(drift)
    })
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn files() -> BuildFiles {
        BuildFiles {
            build_xml: "<x/>".to_owned(),
            golden: "{\"g\":1}".to_owned(),
            mods: "{\"m\":1}".to_owned(),
        }
    }

    fn committed(files: &BuildFiles) -> TempDir {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("build.xml"), &files.build_xml).unwrap();
        fs::write(dir.path().join("golden.json"), &files.golden).unwrap();
        fs::write(dir.path().join("mods.json"), &files.mods).unwrap();
        dir
    }

    #[test]
    fn identical_files_match() {
        let dir = committed(&files());
        assert_eq!(compare(dir.path(), &files()).unwrap(), Verdict::Match);
    }

    #[test]
    fn a_changed_or_missing_file_is_drift_in_that_file() {
        let dir = committed(&files());
        let mut live = files();
        live.golden.push('\n');
        assert_eq!(
            compare(dir.path(), &live).unwrap(),
            Verdict::Drift(vec!["golden.json"])
        );
        fs::remove_file(dir.path().join("build.xml")).unwrap();
        assert_eq!(
            compare(dir.path(), &live).unwrap(),
            Verdict::Drift(vec!["build.xml", "golden.json"])
        );
    }

    #[test]
    fn an_unreadable_golden_is_an_error() {
        let dir = committed(&files());
        fs::remove_file(dir.path().join("mods.json")).unwrap();
        fs::create_dir(dir.path().join("mods.json")).unwrap();
        assert!(compare(dir.path(), &files()).is_err());
    }

    #[test]
    fn verdicts_name_the_differing_files() {
        let drift = Verdict::Drift(vec!["build.xml", "mods.json"]);
        assert_eq!(drift.to_string(), "drift in build.xml, mods.json");
        assert_eq!(Verdict::Match.to_string(), "match");
    }

    #[test]
    fn extra_arguments_are_a_usage_error() {
        let err = run(Path::new("."), &["--all"]).unwrap_err();
        assert_eq!(err.to_string(), USAGE);
    }
}
