//! `cargo xtask crosscheck regen --level L4`: runs the `golden` script for every active L4
//! fixture, validates its outputs, copies them into the goldens and rewrites the manifest
//! (docs/design/crosscheck.md §5.4).

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tc_core::canon;

use super::GOLDEN_DIR;
use super::inventory::Inventory;
use super::manifest::{self, Pin};
use crate::fixture::Fixture;
use crate::harness::{self, INPUT_ROOT};
use crate::pob::PobLock;
use crate::schema::Schema;

/// Where the `golden` script streams its outputs, relative to the repository root.
const CACHE: &str = ".cache/harness/golden";
/// How every `build.xml` PoB writes begins.
const XML_HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<PathOfBuilding2>";

/// One fixture's checked golden files, as `(golden file name, bytes)`.
type Files = [(&'static str, Vec<u8>); 3];

/// What every output of this run must state.
struct Expected {
    pin: Value,
    golden: Schema,
    mods: Schema,
}

/// Regenerates the L4 goldens of the repository at `root`.
pub(super) fn run(root: &Path) -> Result<()> {
    let root = &root
        .canonicalize()
        .context("resolving the repository root")?;
    let inventory = Inventory::load(root)?;
    let ids = inventory.active_l4();
    let cache = root.join(CACHE);
    if cache.exists() {
        fs::remove_dir_all(&cache).with_context(|| format!("clearing {CACHE}"))?;
    }
    for id in &ids {
        harness::run(root, "golden", &[&format!("L4/{id}.toml")])
            .with_context(|| format!("running golden for {id}"))?;
    }
    let lock = PobLock::load(root)?;
    let expected = Expected {
        pin: serde_json::to_value(Pin::from(&lock))?,
        golden: Schema::load(root, "golden-build.v1")?,
        mods: Schema::load(root, "golden-mods.v1")?,
    };
    let mut checked = Vec::new();
    for id in &ids {
        let text = fs::read_to_string(root.join(INPUT_ROOT).join(format!("L4/{id}.toml")))
            .with_context(|| format!("reading fixture {id}"))?;
        let sha256 = Fixture::parse(root, &text, id)?.sha256();
        let files = check(&cache.join("L4").join(id), id, &sha256, &expected)
            .with_context(|| format!("golden outputs of {id}"))?;
        checked.push((*id, files));
    }
    install(&root.join(GOLDEN_DIR).join("L4"), &checked)?;
    manifest::write(root)
}

/// Reads one fixture's outputs from `dir` and checks them (§5.4 step 2).
fn check(dir: &Path, id: &str, sha256: &str, expected: &Expected) -> Result<Files> {
    let input = json!({"id": id, "level": "L4", "sha256": sha256});
    let golden = read(dir, "golden.json")?;
    let doc: Value = serde_json::from_slice(&golden).context("golden.json is not JSON")?;
    expected.golden.validate(&doc).context("golden.json")?;
    ensure!(
        doc.get("input") == Some(&input),
        "golden.json names another input"
    );
    ensure!(
        doc.get("pob") == Some(&expected.pin),
        "golden.json names another pin"
    );
    let mods = read(dir, "mods.json")?;
    let doc: Value = serde_json::from_slice(&mods).context("mods.json is not JSON")?;
    expected.mods.validate(&doc).context("mods.json")?;
    ensure!(
        doc.get("input") == Some(&input),
        "mods.json names another input"
    );
    let decoded = canon::decode(&mods).context("mods.json is not canonical")?;
    ensure!(
        canon::encode(&decoded).as_bytes() == mods,
        "mods.json is not in canonical form"
    );
    let xml = read(dir, "build.xml.txt")?;
    ensure!(
        xml.starts_with(XML_HEADER.as_bytes()),
        "build.xml.txt does not start with PoB's XML header"
    );
    Ok([
        ("build.xml", xml),
        ("golden.json", golden),
        ("mods.json", mods),
    ])
}

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    let path = dir.join(name);
    fs::read(&path).with_context(|| format!("reading {}", path.display()))
}

/// Writes every fixture's files under `dest/<id>/` and removes the directories there of fixtures
/// that are not in `checked`.
fn install(dest: &Path, checked: &[(&str, Files)]) -> Result<()> {
    fs::create_dir_all(dest).with_context(|| format!("creating {}", dest.display()))?;
    for (id, files) in checked {
        let dir = dest.join(id);
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        for (name, bytes) in files {
            let path = dir.join(name);
            fs::write(&path, bytes).with_context(|| format!("writing {}", path.display()))?;
        }
    }
    let active: BTreeSet<&str> = checked.iter().map(|(id, _)| *id).collect();
    for entry in fs::read_dir(dest).with_context(|| format!("listing {}", dest.display()))? {
        let entry = entry?;
        let path = entry.path();
        if !entry.file_type()?.is_dir() {
            bail!("{} is not a fixture directory", path.display());
        }
        let name = entry.file_name();
        if !name.to_str().is_some_and(|name| active.contains(name)) {
            fs::remove_dir_all(&path).with_context(|| format!("removing {}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    const SHA: &str = "1111111111111111111111111111111111111111111111111111111111111111";

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn expected() -> Expected {
        let lock = PobLock::load(&root()).unwrap();
        Expected {
            pin: serde_json::to_value(Pin::from(&lock)).unwrap(),
            golden: Schema::load(&root(), "golden-build.v1").unwrap(),
            mods: Schema::load(&root(), "golden-mods.v1").unwrap(),
        }
    }

    fn golden_json() -> String {
        let pin = expected().pin;
        format!(
            r#"{{"schema":"golden-build.v1","pob":{pin},"input":{{"id":"a-l1","level":"L4","sha256":"{SHA}"}},"main_skill":{{"group":1,"skill_id":null,"part":null}},"actors":{{"player":{{"output":{{"/Life":12}}}},"minion":null}}}}"#
        )
    }

    fn mods_json() -> String {
        concat!(
            r#"{"actors":{"enemy":{"layers":[{"mods":{"$t":"empty"}}],"sorted":{"$t":"empty"}},"#,
            r#""player":{"layers":[{"mods":{"Life":[{"name":"Life","source":"Base","type":"BASE","value":12}]}}],"#,
            r#""sorted":[{"name":"Life","source":"Base","type":"BASE","value":12}]}},"#,
            r#""input":{"id":"a-l1","level":"L4","sha256":"1111111111111111111111111111111111111111111111111111111111111111"},"#,
            r#""schema":"golden-mods.v1"}"#,
        )
        .to_owned()
    }

    /// A cache directory holding `golden.json`, `mods.json` and `build.xml.txt`.
    fn outputs(golden: &str, mods: &str, xml: &str) -> TempDir {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("golden.json"), golden).unwrap();
        fs::write(dir.path().join("mods.json"), mods).unwrap();
        fs::write(dir.path().join("build.xml.txt"), xml).unwrap();
        dir
    }

    fn xml() -> String {
        format!("{XML_HEADER}\n</PathOfBuilding2>\n")
    }

    #[test]
    fn check_accepts_valid_outputs_and_renames_the_xml() {
        let dir = outputs(&golden_json(), &mods_json(), &xml());
        let files = check(dir.path(), "a-l1", SHA, &expected()).unwrap();
        let names: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["build.xml", "golden.json", "mods.json"]);
        assert_eq!(files[0].1, xml().into_bytes());
    }

    #[test]
    fn check_rejects_outputs_that_break_a_rule() {
        let other_sha = "2".repeat(64);
        let (golden, mods) = (golden_json(), mods_json());
        let cases = [
            (
                golden.replace("a-l1", "b-l1"),
                mods.clone(),
                xml(),
                "golden.json names another input",
            ),
            (
                golden.replace(SHA, &other_sha),
                mods.clone(),
                xml(),
                "golden.json names another input",
            ),
            (
                golden.replace("0_5", "0_4"),
                mods.clone(),
                xml(),
                "golden.json names another pin",
            ),
            (
                golden.replace("\"group\":1", "\"group\":0"),
                mods.clone(),
                xml(),
                "invalid against golden-build.v1",
            ),
            (
                golden.clone(),
                mods.replace(SHA, &other_sha),
                xml(),
                "mods.json names another input",
            ),
            (
                golden.clone(),
                mods.replace("\"layers\"", "\"layer\""),
                xml(),
                "invalid against golden-mods.v1",
            ),
            (
                golden.clone(),
                mods.replace("{\"actors\"", "{ \"actors\""),
                xml(),
                "not in canonical form",
            ),
            (
                golden.clone(),
                mods.clone(),
                "<PathOfBuilding2/>".to_owned(),
                "XML header",
            ),
        ];
        for (golden, mods, xml, reason) in cases {
            let dir = outputs(&golden, &mods, &xml);
            let err = check(dir.path(), "a-l1", SHA, &expected()).unwrap_err();
            assert!(format!("{err:#}").contains(reason), "{reason}: {err:#}");
        }
        let missing = TempDir::new().unwrap();
        assert!(check(missing.path(), "a-l1", SHA, &expected()).is_err());
    }

    #[test]
    fn install_writes_the_files_and_removes_inactive_fixtures() {
        let dest = TempDir::new().unwrap();
        fs::create_dir_all(dest.path().join("retired-l1")).unwrap();
        fs::write(dest.path().join("retired-l1/golden.json"), "{}").unwrap();
        let files = [
            ("build.xml", b"x".to_vec()),
            ("golden.json", b"g".to_vec()),
            ("mods.json", b"m".to_vec()),
        ];
        install(dest.path(), &[("a-l1", files)]).unwrap();
        assert_eq!(
            fs::read(dest.path().join("a-l1/golden.json")).unwrap(),
            b"g"
        );
        assert!(dest.path().join("a-l1/build.xml").is_file());
        assert!(!dest.path().join("retired-l1").exists());
        fs::write(dest.path().join("stray.json"), "{}").unwrap();
        assert!(install(dest.path(), &[]).is_err());
    }
}
