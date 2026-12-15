//! `cargo xtask crosscheck live`: asks the live oracle (docs/design/crosscheck.md §11) to build
//! every active L4 fixture and compares the golden files it answers with the committed ones, byte
//! for byte. A request the oracle fails is recorded for its fixture and the run goes on. With
//! `--out <file>`, a clean checkout's verdicts are also written there as `live.json`, the report
//! the `crosscheck-live` workflow's reporting job checks (§14.6).

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use tc_judge::live::{self, GoldenFile, LiveReport, Pin};

use super::{GOLDEN_DIR, Inventory};
use crate::git;
use crate::harness::oracle::{Answer, BuildFiles, Oracle};
use crate::harness::{INPUT_ROOT, read_fixture};
use crate::pob::PobLock;

const USAGE: &str = "usage: cargo xtask crosscheck live [--out <live.json>]";

/// How a fixture's live build compares with its committed goldens.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Every golden file is the oracle's, byte for byte.
    Match,
    /// The named golden files differ from the oracle's or are missing.
    Drift(Vec<GoldenFile>),
    /// The oracle answered the request with an error.
    Refused(String),
    /// The oracle failed the request on every container it was tried on.
    Failed(String),
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Match => f.write_str("match"),
            Self::Drift(files) => {
                let names: Vec<&str> = files.iter().map(|file| file.name()).collect();
                write!(f, "drift in {}", names.join(", "))
            }
            Self::Refused(err) => write!(f, "refused: {err}"),
            Self::Failed(err) => write!(f, "failed: {err}"),
        }
    }
}

impl Verdict {
    /// The verdict as the report holds it, without the oracle's error text.
    fn reported(&self) -> live::Verdict {
        match self {
            Self::Match => live::Verdict::Match,
            Self::Drift(files) => live::Verdict::Drift(files.clone()),
            Self::Refused(_) => live::Verdict::Refused,
            Self::Failed(_) => live::Verdict::Failed,
        }
    }
}

/// Runs `cargo xtask crosscheck live` on the repository at `root`: prints each active L4
/// fixture's verdict, writes the report if `--out` names a file, and fails unless every fixture
/// matches.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let out = match args {
        [] => None,
        ["--out", path] => Some(Path::new(path)),
        _ => bail!("{USAGE}"),
    };
    if out.is_some() {
        ensure!(
            git::is_clean(root)?,
            "--out needs a clean checkout: the report names its commit"
        );
    }
    let inventory = Inventory::load(root)?;
    let ids = inventory.active_l4();
    let mut oracle = Oracle::start(root)?;
    let mut fixtures = Vec::with_capacity(ids.len());
    for id in &ids {
        let verdict = verify(root, &mut oracle, id)?;
        println!(
            "{id}: {}",
            crate::harness::printable(verdict.to_string().as_bytes())
        );
        fixtures.push(live::Fixture {
            id: (*id).to_owned(),
            verdict: verdict.reported(),
        });
    }
    let differing = fixtures
        .iter()
        .filter(|fixture| fixture.verdict != live::Verdict::Match)
        .count();
    if let Some(out) = out {
        let report = LiveReport::new(&git::commit(root, "HEAD")?, pin(root)?, fixtures)?;
        fs::write(out, report.to_json()).with_context(|| format!("writing {}", out.display()))?;
    }
    ensure!(
        differing == 0,
        "{differing} of {} fixtures do not match their goldens",
        ids.len()
    );
    Ok(())
}

/// The pin of the repository at `root`, as the report names it.
fn pin(root: &Path) -> Result<Pin> {
    let lock = PobLock::load(root)?;
    Ok(Pin {
        image: lock.image_digest().to_owned(),
        commit: lock.commit,
    })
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
    for (file, live) in [
        (GoldenFile::BuildXml, &files.build_xml),
        (GoldenFile::Golden, &files.golden),
        (GoldenFile::Mods, &files.mods),
    ] {
        let path = dir.join(file.name());
        let same = match fs::read(&path) {
            Ok(committed) => committed == live.as_bytes(),
            Err(err) if err.kind() == io::ErrorKind::NotFound => false,
            Err(err) => return Err(err).with_context(|| format!("reading {}", path.display())),
        };
        if !same {
            drift.push(file);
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
            Verdict::Drift(vec![GoldenFile::Golden])
        );
        fs::remove_file(dir.path().join("build.xml")).unwrap();
        assert_eq!(
            compare(dir.path(), &live).unwrap(),
            Verdict::Drift(vec![GoldenFile::BuildXml, GoldenFile::Golden])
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
    fn reported_verdicts_keep_the_files_and_drop_the_error_text() {
        let drift = Verdict::Drift(vec![GoldenFile::Mods]);
        assert_eq!(
            drift.reported(),
            live::Verdict::Drift(vec![GoldenFile::Mods])
        );
        assert_eq!(
            Verdict::Refused("e".into()).reported(),
            live::Verdict::Refused
        );
        assert_eq!(
            Verdict::Failed("e".into()).reported(),
            live::Verdict::Failed
        );
        assert_eq!(Verdict::Match.reported(), live::Verdict::Match);
    }

    #[test]
    fn the_report_pin_is_the_lock_commit_and_image_digest() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let lock = PobLock::load(&root).unwrap();
        let pin = pin(&root).unwrap();
        assert_eq!(pin.commit, lock.commit);
        assert_eq!(pin.image, lock.image_digest());
        assert!(pin.image.starts_with("sha256:"));
    }

    #[test]
    fn verdicts_name_the_differing_files() {
        let drift = Verdict::Drift(vec![GoldenFile::BuildXml, GoldenFile::Mods]);
        assert_eq!(drift.to_string(), "drift in build.xml, mods.json");
        assert_eq!(Verdict::Match.to_string(), "match");
    }

    #[test]
    fn extra_arguments_are_a_usage_error() {
        for args in [&["--all"][..], &["--out"], &["--out", "a", "b"]] {
            let err = run(Path::new("."), args).unwrap_err();
            assert_eq!(err.to_string(), USAGE, "{args:?}");
        }
    }
}
