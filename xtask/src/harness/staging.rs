//! The input directory mounted read-only at `/in`. It lives under the repository's
//! `.cache/staged`, so it is reachable by the container user, and path arguments are copied
//! into it from `tests/crosscheck/fixtures`; every script run also gets the pin of
//! `harness/pob.lock.toml` as `/in/pob.json`. Output files are staged next to it before they
//! move into place.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use tc_core::canon;

use super::container::with_staged;
use super::scripts::Arg;
use super::{INPUT_ROOT, META_ROOT, owner_is_dead, unique_name};
use crate::crosscheck::inventory::{Inventory, TraceState};
use crate::fixture::{self, Fixture};
use crate::pob::PobLock;
use crate::schema::{Schema, toml_to_json};

/// A fresh directory under the repository's `.cache/staged`, removed on drop and on
/// SIGINT/SIGTERM.
pub(crate) struct StagedDir(PathBuf);

impl StagedDir {
    /// Creates `<root>/.cache/staged/<kind>-<pid>-<nanos>` with `mode`, first removing
    /// directories left by processes that are gone.
    fn create(root: &Path, kind: &str, mode: u32) -> Result<Self> {
        let parent = root.join(".cache/staged");
        fs::create_dir_all(&parent).with_context(|| format!("creating {}", parent.display()))?;
        remove_stale(&parent)?;
        let dir = parent.join(unique_name(kind));
        with_staged(|dirs| {
            fs::create_dir(&dir).with_context(|| format!("creating {}", dir.display()))?;
            dirs.push(dir.clone());
            fs::set_permissions(&dir, fs::Permissions::from_mode(mode))
                .with_context(|| format!("setting permissions on {}", dir.display()))?;
            Ok(Self(dir))
        })
    }

    /// A private directory for a run's output files, on the repository's filesystem.
    pub(crate) fn output(root: &Path) -> Result<Self> {
        Self::create(root, "out", 0o700)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for StagedDir {
    fn drop(&mut self) {
        with_staged(|dirs| {
            let _ = fs::remove_dir_all(&self.0);
            dirs.retain(|dir| *dir != self.0);
        });
    }
}

/// The world-readable input directory mounted at `/in`.
pub(crate) struct StagedInput(StagedDir);

impl StagedInput {
    /// Creates `<root>/.cache/staged/in-<pid>-<nanos>`.
    pub(crate) fn create(root: &Path) -> Result<Self> {
        StagedDir::create(root, "in", 0o755).map(Self)
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }

    /// Stages an input argument from under the repository's fixture directory: a file as it
    /// is, a fixture as its JSON form (docs/design/crosscheck.md §4.1). Returns the argument the
    /// script receives.
    pub(crate) fn stage(&self, root: &Path, lock: &PobLock, arg: Arg) -> Result<String> {
        let input_root = root.join(INPUT_ROOT);
        match arg {
            Arg::Value(value) => Ok(value),
            Arg::Input(rel) => stage_input(&input_root, &rel, self.path()),
            Arg::Fixture(rel) => {
                let fixture = read_fixture(root, &input_root, &rel)?;
                let json = rel.with_extension("json");
                write_staged(self.path(), &json, &mut fixture.staged(lock).as_bytes())
            }
            Arg::Fixtures => {
                let mut lines = String::new();
                for id in Inventory::load(root)?.active_l4() {
                    let rel = PathBuf::from(format!("L4/{id}.toml"));
                    lines += &read_fixture(root, &input_root, &rel)?.staged(lock);
                    lines.push('\n');
                }
                write_staged(self.path(), Path::new("L4.jsonl"), &mut lines.as_bytes())
            }
        }
    }
}

/// Reads and validates the L4 fixture at `input_root/rel`, named `<id>.toml`.
pub(crate) fn read_fixture(root: &Path, input_root: &Path, rel: &Path) -> Result<Fixture> {
    let text = fixture::read_text(open_input(input_root, rel)?)
        .with_context(|| format!("reading {}", rel.display()))?;
    let id = rel.file_stem().and_then(|stem| stem.to_str()).unwrap_or("");
    Fixture::parse(root, &text, id).with_context(|| format!("fixture {}", rel.display()))
}

impl StagedInput {
    /// Stages the meta file `name` (`<id>.toml` in `tests/crosscheck/meta/`) as
    /// [`meta_json`] gives it for a run whose trace captures `state`, at `/in/meta/<id>.json`.
    pub(crate) fn stage_meta(
        &self,
        root: &Path,
        name: &str,
        schema: &str,
        state: TraceState,
    ) -> Result<()> {
        let json = meta_json(root, name, schema, state)?;
        let path = Path::new("meta").join(name).with_extension("json");
        write_staged(self.path(), &path, &mut json.as_bytes()).map(drop)
    }
}

/// The staged pin, `/in/pob.json`, relative to the staged directory.
const PIN: &str = "pob.json";

impl StagedInput {
    /// Stages the pin of `lock` at `/in/pob.json` as the goldens record it (§5.1), for scripts to
    /// check what they read against it. An input already staged under that name is an error.
    pub(crate) fn stage_pin(&self, lock: &PobLock) -> Result<()> {
        let dest = self.path().join(PIN);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&dest)
            .with_context(|| format!("staging the pin at /in/{PIN}"))?;
        file.write_all(canon::encode(&fixture::pin(lock)).as_bytes())
            .with_context(|| format!("staging the pin at /in/{PIN}"))
    }
}

/// The schema of the capture points, whose state a run may not capture (crosscheck §7.1).
const CAPTURE_POINTS: &str = "capture-points.v1";

/// The meta file `name` (`<id>.toml` in `tests/crosscheck/meta/`) as compact JSON with its
/// members in key order, after checking that its `schema` field is `schema` and that it satisfies
/// that schema. Capture points staged for a run whose trace captures output only list `output`
/// alone, so that run's trace stays `trace.v1`. These are the bytes a script receives, so their
/// sha256 identifies its input.
pub(crate) fn meta_json(
    root: &Path,
    name: &str,
    schema: &str,
    state: TraceState,
) -> Result<String> {
    let mut text = String::new();
    open_input(&root.join(META_ROOT), Path::new(name))?
        .read_to_string(&mut text)
        .with_context(|| format!("reading {name}"))?;
    let mut doc = toml::from_str::<toml::Table>(&text)
        .map_err(anyhow::Error::from)
        .and_then(|table| toml_to_json(toml::Value::Table(table)))
        .with_context(|| format!("parsing {name}"))?;
    let named = doc.get("schema").and_then(|schema| schema.as_str());
    ensure!(
        named == Some(schema),
        "{name} must name the schema {schema:?}, not {named:?}"
    );
    Schema::load(root, schema)?
        .validate(&doc)
        .with_context(|| format!("validating {name}"))?;
    if schema == CAPTURE_POINTS && state == TraceState::OutputOnly {
        let points = doc
            .get_mut("point")
            .and_then(serde_json::Value::as_array_mut);
        for point in points.into_iter().flatten() {
            point["state"] = serde_json::json!(["output"]);
        }
    }
    Ok(doc.to_string())
}

/// Removes `in-<pid>-<nanos>` and `out-<pid>-<nanos>` directories whose process is gone, e.g.
/// killed with SIGKILL.
fn remove_stale(parent: &Path) -> Result<()> {
    let entries = fs::read_dir(parent).with_context(|| format!("listing {}", parent.display()))?;
    for entry in entries {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let pid = name
            .strip_prefix("in-")
            .or_else(|| name.strip_prefix("out-"))
            .and_then(|rest| rest.split('-').next());
        if let Some(pid) = pid
            && owner_is_dead(pid)
        {
            fs::remove_dir_all(&path).with_context(|| format!("removing {}", path.display()))?;
        }
    }
    Ok(())
}

/// Copies `input_root/rel` to `staged/rel` and returns its container path.
fn stage_input(input_root: &Path, rel: &Path, staged: &Path) -> Result<String> {
    let mut file = open_input(input_root, rel)?;
    write_staged(staged, rel, &mut file)
}

/// Opens the input file `input_root/rel`. It must resolve inside `input_root`, and it is opened
/// without following a final symlink.
fn open_input(input_root: &Path, rel: &Path) -> Result<File> {
    let input_root = input_root
        .canonicalize()
        .with_context(|| format!("resolving {}", input_root.display()))?;
    let source = input_root
        .join(rel)
        .canonicalize()
        .with_context(|| format!("resolving input {}", rel.display()))?;
    ensure!(
        source.starts_with(&input_root),
        "input {} resolves outside {}",
        rel.display(),
        input_root.display()
    );
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&source)
        .with_context(|| format!("opening {}", source.display()))?;
    ensure!(
        file.metadata()?.is_file(),
        "input {} is not a file",
        rel.display()
    );
    Ok(file)
}

/// Writes `content` to `staged/rel` and returns its container path, `/in/<rel>`.
fn write_staged(staged: &Path, rel: &Path, content: &mut impl Read) -> Result<String> {
    let dest = staged.join(rel);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let mut copy = File::create(&dest).with_context(|| format!("creating {}", dest.display()))?;
    io::copy(content, &mut copy).with_context(|| format!("staging {}", rel.display()))?;
    Ok(format!("/in/{}", rel.display()))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn creates_a_world_readable_directory_and_removes_stale_ones() {
        let root = TempDir::new().unwrap();
        let parent = root.path().join(".cache/staged");
        let stale = parent.join(format!("in-{}-1", i32::MAX));
        let stale_out = parent.join(format!("out-{}-1", i32::MAX));
        let alive = parent.join(format!("in-{}-1", std::process::id()));
        fs::create_dir_all(&stale).unwrap();
        fs::create_dir_all(&stale_out).unwrap();
        fs::create_dir_all(&alive).unwrap();
        let staged = StagedInput::create(root.path()).unwrap();
        let mode = fs::metadata(staged.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        assert!(!stale.exists() && !stale_out.exists() && alive.exists());
        let dir = staged.path().to_path_buf();
        drop(staged);
        assert!(!dir.exists());
    }

    /// An input root holding `l4/a.toml`, plus a sibling `.git/config` outside it.
    fn inputs() -> (TempDir, PathBuf, TempDir) {
        let repo = TempDir::new().unwrap();
        let root = repo.path().join("fixtures");
        fs::create_dir_all(root.join("l4")).unwrap();
        fs::write(root.join("l4/a.toml"), "id = 1\n").unwrap();
        fs::create_dir_all(repo.path().join(".git")).unwrap();
        fs::write(repo.path().join(".git/config"), "[core]\n").unwrap();
        (repo, root, TempDir::new().unwrap())
    }

    #[test]
    fn stages_an_input_under_the_root() {
        let (_repo, root, staged) = inputs();
        let path = stage_input(&root, Path::new("l4/a.toml"), staged.path()).unwrap();
        assert_eq!(path, "/in/l4/a.toml");
        assert_eq!(
            fs::read_to_string(staged.path().join("l4/a.toml")).unwrap(),
            "id = 1\n"
        );
    }

    #[test]
    fn stages_a_fixture_as_its_json_form() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let lock = PobLock::load(&repo).unwrap();
        let cache = TempDir::new().unwrap();
        let staged = StagedInput::create(cache.path()).unwrap();
        let arg = Arg::Fixture("L4/empty-warrior-l1.toml".into());
        let path = staged.stage(&repo, &lock, arg).unwrap();
        assert_eq!(path, "/in/L4/empty-warrior-l1.json");
        let text = fs::read_to_string(repo.join(INPUT_ROOT).join("L4/empty-warrior-l1.toml"));
        let fixture = Fixture::parse(&repo, &text.unwrap(), "empty-warrior-l1").unwrap();
        assert_eq!(
            fs::read_to_string(staged.path().join("L4/empty-warrior-l1.json")).unwrap(),
            fixture.staged(&lock)
        );
        let missing = Arg::Fixture("L4/missing.toml".into());
        assert!(staged.stage(&repo, &lock, missing).is_err());
    }

    #[test]
    fn stage_pin_writes_the_lock_pin_once() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let lock = PobLock::load(&repo).unwrap();
        let cache = TempDir::new().unwrap();
        let staged = StagedInput::create(cache.path()).unwrap();
        staged.stage_pin(&lock).unwrap();
        let text = fs::read_to_string(staged.path().join("pob.json")).unwrap();
        assert_eq!(text, canon::encode(&fixture::pin(&lock)));
        let pin: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(pin["tree_version"], lock.tree_version.as_str());
        assert!(staged.stage_pin(&lock).is_err());
        assert_eq!(
            fs::read_to_string(staged.path().join("pob.json")).unwrap(),
            text
        );
    }

    #[test]
    fn stages_every_active_l4_fixture_as_one_json_line_each() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let lock = PobLock::load(&repo).unwrap();
        let cache = TempDir::new().unwrap();
        let staged = StagedInput::create(cache.path()).unwrap();
        let path = staged.stage(&repo, &lock, Arg::Fixtures).unwrap();
        assert_eq!(path, "/in/L4.jsonl");
        let text = fs::read_to_string(staged.path().join("L4.jsonl")).unwrap();
        let inventory = Inventory::load(&repo).unwrap();
        let ids = inventory.active_l4();
        assert_eq!(text.lines().count(), ids.len());
        for (line, id) in text.lines().zip(ids) {
            let rel = PathBuf::from(format!("L4/{id}.toml"));
            let fixture = read_fixture(&repo, &repo.join(INPUT_ROOT), &rel).unwrap();
            assert_eq!(line, fixture.staged(&lock));
        }
    }

    #[test]
    fn fixtures_fail_on_a_missing_or_invalid_active_fixture() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let lock = PobLock::load(&repo).unwrap();
        let root = TempDir::new().unwrap();
        let schema = root.path().join("tests/crosscheck/schema");
        fs::create_dir_all(&schema).unwrap();
        let name = "fixture-l4.v1.json";
        fs::copy(
            repo.join("tests/crosscheck/schema").join(name),
            schema.join(name),
        )
        .unwrap();
        let inventory = root.path().join("tests/crosscheck/fixtures-inventory");
        fs::create_dir_all(&inventory).unwrap();
        fs::write(
            inventory.join("fixtures.toml"),
            "schema = \"fixtures.v1\"\n[[fixture]]\nid = \"a-l1\"\nlevel = \"L4\"\nstatus = \"active\"\n",
        )
        .unwrap();
        let fixtures = root.path().join(INPUT_ROOT).join("L4");
        fs::create_dir_all(&fixtures).unwrap();
        let staged = StagedInput::create(root.path()).unwrap();
        assert!(staged.stage(root.path(), &lock, Arg::Fixtures).is_err());
        let valid = fs::read_to_string(repo.join(INPUT_ROOT).join("L4/empty-warrior-l1.toml"));
        let foreign_id = valid.unwrap();
        fs::write(fixtures.join("a-l1.toml"), &foreign_id).unwrap();
        assert!(staged.stage(root.path(), &lock, Arg::Fixtures).is_err());
        fs::write(
            fixtures.join("a-l1.toml"),
            "schema = \"fixture-l4.v1\"\nid = \"a-l1\"\n",
        )
        .unwrap();
        assert!(staged.stage(root.path(), &lock, Arg::Fixtures).is_err());
    }

    #[test]
    fn stage_meta_stages_the_committed_capture_points_as_json() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = fs::read_to_string(repo.join(META_ROOT).join("capture_points.toml")).unwrap();
        let table: toml::Table = toml::from_str(&text).unwrap();
        let listed = toml_to_json(toml::Value::Table(table)).unwrap();
        let staged_as = |state| {
            let cache = TempDir::new().unwrap();
            let staged = StagedInput::create(cache.path()).unwrap();
            staged
                .stage_meta(&repo, "capture_points.toml", "capture-points.v1", state)
                .unwrap();
            let json = fs::read_to_string(staged.path().join("meta/capture_points.json")).unwrap();
            serde_json::from_str::<serde_json::Value>(&json).unwrap()
        };
        assert_eq!(staged_as(TraceState::Listed), listed);
        let output_only = staged_as(TraceState::OutputOnly);
        let points = output_only["point"].as_array().unwrap();
        assert_eq!(points.len(), listed["point"].as_array().unwrap().len());
        for (point, full) in points.iter().zip(listed["point"].as_array().unwrap()) {
            assert_eq!(point["state"], serde_json::json!(["output"]), "{point}");
            let mut full = full.clone();
            full["state"] = serde_json::json!(["output"]);
            assert_eq!(*point, full);
        }
        assert!(
            listed["point"]
                .as_array()
                .unwrap()
                .iter()
                .any(|point| point["state"].as_array().unwrap().len() > 1),
            "the committed points have no injection point"
        );
    }

    /// Stages `points` as capture points under the committed schema.
    fn stage_capture_points(points: &str) -> Result<()> {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let root = TempDir::new().unwrap();
        let schema = root.path().join("tests/crosscheck/schema");
        fs::create_dir_all(&schema).unwrap();
        fs::create_dir_all(root.path().join(META_ROOT)).unwrap();
        let name = "capture-points.v1.json";
        fs::copy(
            repo.join("tests/crosscheck/schema").join(name),
            schema.join(name),
        )
        .unwrap();
        let staged = StagedInput::create(root.path()).unwrap();
        let doc = format!("schema = \"capture-points.v1\"\n{points}\n");
        fs::write(root.path().join(META_ROOT).join("c.toml"), doc).unwrap();
        staged.stage_meta(
            root.path(),
            "c.toml",
            "capture-points.v1",
            TraceState::Listed,
        )
    }

    #[test]
    fn stage_meta_refuses_capture_points_without_a_point() {
        for text in ["", "point = []"] {
            assert!(stage_capture_points(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn stage_meta_takes_line_points_at_entry_with_a_hand_local() {
        let line = format!(
            "[[point]]\nid = \"offence.pass\"\nkind = \"line\"\nfile = \"Modules/CalcOffence.lua\"\n\
             line = 2847\nfingerprint = \"{}\"\nlocals = [\"pass\"]\nstate = [\"output\"]",
            "0".repeat(64)
        );
        stage_capture_points(&format!("{line}\nwhen = \"entry\"\nhand = \"pass\"")).unwrap();
        assert!(stage_capture_points(&format!("{line}\nwhen = \"exit\"")).is_err());
    }

    #[test]
    fn stage_meta_refuses_a_file_without_a_valid_schema() {
        let root = TempDir::new().unwrap();
        let schema = root.path().join("tests/crosscheck/schema");
        fs::create_dir_all(&schema).unwrap();
        fs::create_dir_all(root.path().join(META_ROOT)).unwrap();
        let demo = r#"{"type":"object","properties":{"n":{"type":"integer"}}}"#;
        fs::write(schema.join("demo.v1.json"), demo).unwrap();
        let staged = StagedInput::create(root.path()).unwrap();
        let stage = |text: &str| {
            fs::write(root.path().join(META_ROOT).join("m.toml"), text).unwrap();
            staged.stage_meta(root.path(), "m.toml", "demo.v1", TraceState::Listed)
        };
        assert!(stage("schema = \"demo.v1\"\nn = 1\n").is_ok());
        for bad in [
            "n = 1",
            "schema = 1",
            "schema = \"demo.v2\"\nn = 1",
            "schema = \"demo.v1\"\nn = \"x\"",
            "schema = ",
        ] {
            assert!(stage(bad).is_err(), "{bad}");
        }
        assert!(
            staged
                .stage_meta(root.path(), "missing.toml", "demo.v1", TraceState::Listed)
                .is_err()
        );
        fs::write(
            root.path().join(META_ROOT).join("m.toml"),
            "schema = \"missing.v1\"",
        )
        .unwrap();
        assert!(
            staged
                .stage_meta(root.path(), "m.toml", "missing.v1", TraceState::Listed)
                .is_err()
        );
    }

    #[test]
    fn refuses_symlinks_that_escape_the_input_root() {
        let (repo, root, staged) = inputs();
        symlink(repo.path().join(".git/config"), root.join("config")).unwrap();
        symlink(repo.path().join(".git"), root.join("git")).unwrap();
        symlink("/etc/passwd", root.join("passwd")).unwrap();
        for rel in ["config", "git/config", "passwd"] {
            let err = stage_input(&root, Path::new(rel), staged.path()).unwrap_err();
            assert!(err.to_string().contains("resolves outside"), "{rel}: {err}");
        }
        assert!(stage_input(&root, Path::new("missing"), staged.path()).is_err());
    }
}
