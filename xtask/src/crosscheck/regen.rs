//! `cargo xtask crosscheck regen --level L4`: runs the `golden` and `trace` scripts for every
//! active L4 fixture, then `crosscheck install --level L4`, which validates their outputs and
//! copies them into the goldens, and `crosscheck manifest` (docs/design/crosscheck.md §5.4, §7.2).

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tc_core::canon::{self, CanonKey, CanonValue};

use super::GOLDEN_DIR;
use super::inventory::{Inventory, TraceState};
use super::manifest::{self, Pin};
use crate::fixture::{self, Fixture};
use crate::harness::scripts::Allowlist;
use crate::harness::{self, INPUT_ROOT, check_destination, create_parents};
use crate::pob::PobLock;
use crate::schema::Schema;
use crate::traces::TraceSchema;

/// Where the `golden` script streams its outputs, relative to the repository root.
const CACHE: &str = ".cache/harness/golden";
/// Where the `trace` script streams its outputs, relative to the repository root.
const TRACE_CACHE: &str = ".cache/harness/trace";
/// The scripts a regeneration runs once per active L4 fixture, in order, with their caches.
const SCRIPTS: [(&str, &str); 2] = [("golden", CACHE), ("trace", TRACE_CACHE)];
/// How every `build.xml` PoB writes begins.
const XML_HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<PathOfBuilding2>";
/// The files of one fixture's golden directory, in [`Files`] order.
const NAMES: [&str; 4] = ["build.xml", "golden.json", "mods.json", "trace.json"];

/// One fixture's checked golden files, as `(golden file name, bytes)`.
type Files = [(&'static str, Vec<u8>); 4];

/// What every output of this run must state.
struct Expected {
    pin: Value,
    golden: Schema,
    mods: Schema,
    trace: TraceSchema,
    /// The sha256 of the capture points the `trace` script is given now, as staged JSON, for a
    /// fixture whose trace captures output only.
    output_only_sha256: String,
    /// The same for a fixture whose trace captures the listed state.
    listed_sha256: String,
    /// The ids of those capture points.
    point_ids: BTreeSet<String>,
}

impl Expected {
    fn load(root: &Path) -> Result<Self> {
        let (output_only_sha256, point_ids) = capture_points(root, TraceState::OutputOnly)?;
        let (listed_sha256, _) = capture_points(root, TraceState::Listed)?;
        Ok(Self {
            pin: serde_json::to_value(Pin::from(&PobLock::load(root)?))?,
            golden: Schema::load(root, "golden-build.v1")?,
            mods: Schema::load(root, "golden-mods.v1")?,
            trace: TraceSchema::load(root)?,
            output_only_sha256,
            listed_sha256,
            point_ids,
        })
    }

    /// The sha256 of the capture points a trace capturing `state` runs with.
    fn points_sha256(&self, state: TraceState) -> &str {
        match state {
            TraceState::OutputOnly => &self.output_only_sha256,
            TraceState::Listed => &self.listed_sha256,
        }
    }
}

/// The sha256 of the `trace` script's one meta input, the capture points, as the harness stages
/// it for a trace capturing `state`, and the ids of its points.
fn capture_points(root: &Path, state: TraceState) -> Result<(String, BTreeSet<String>)> {
    let allowlist = Allowlist::load(root)?;
    let script = allowlist
        .script("trace")
        .context("harness/scripts.toml has no trace script")?;
    let [input] = script.meta() else {
        bail!("the trace script must read exactly one meta file, its capture points");
    };
    let json = harness::meta_json(root, &input.file, &input.schema, state)?;
    let doc: Value = serde_json::from_str(&json)?;
    let ids = doc["point"].as_array().into_iter().flatten();
    let ids = ids.filter_map(|point| point["id"].as_str().map(str::to_owned));
    Ok((crate::sha256_hex(json.as_bytes()), ids.collect()))
}

/// Regenerates the L4 goldens of the repository at `root`: clears the `golden` and `trace`
/// caches, runs each script once per active L4 fixture, then installs the outputs and rewrites
/// the manifest.
pub(super) fn run(root: &Path) -> Result<()> {
    let root = &root
        .canonicalize()
        .context("resolving the repository root")?;
    let inventory = Inventory::load(root)?;
    for (script, cache) in SCRIPTS {
        let dir = root.join(cache);
        if dir.exists() {
            fs::remove_dir_all(&dir).with_context(|| format!("clearing {cache}"))?;
        }
        for id in inventory.active_l4() {
            harness::run(root, script, &[&format!("L4/{id}.toml")])
                .with_context(|| format!("running {script} for {id}"))?;
        }
    }
    install_from_cache(root)?;
    manifest::write(root)
}

/// Validates the `golden` and `trace` outputs in the caches of every active L4 fixture and
/// installs them under `tests/crosscheck/golden/L4/` (§5.4 steps 2 and 3, §7.2); writes nothing
/// if any fails.
pub(super) fn install_from_cache(root: &Path) -> Result<()> {
    let root = &root
        .canonicalize()
        .context("resolving the repository root")?;
    let inventory = Inventory::load(root)?;
    let expected = Expected::load(root)?;
    let mut checked = Vec::new();
    for id in inventory.active_l4() {
        let sha256 = fixture_sha256(root, id)?;
        let [xml, golden, mods] = check(
            &root.join(CACHE).join("L4").join(id),
            "build.xml.txt",
            id,
            &sha256,
            &expected,
        )
        .with_context(|| format!("golden outputs of {id}"))?;
        let trace_dir = root.join(TRACE_CACHE).join("L4").join(id);
        let state = inventory.trace_state(id);
        let trace = check_trace(&trace_dir, id, &sha256, &golden.1, &expected, state)
            .with_context(|| format!("trace outputs of {id}"))?;
        checked.push((id, [xml, golden, mods, ("trace.json", trace)]));
    }
    install(root, &checked)
}

/// The input hash (§4.1) of the active L4 fixture `id`.
fn fixture_sha256(root: &Path, id: &str) -> Result<String> {
    let path = root.join(INPUT_ROOT).join(format!("L4/{id}.toml"));
    let text = File::open(&path)
        .map_err(anyhow::Error::from)
        .and_then(fixture::read_text)
        .with_context(|| format!("reading fixture {id}"))?;
    Ok(Fixture::parse(root, &text, id)?.sha256())
}

/// Reads one fixture's `golden` outputs from `dir`, with its XML in the file `xml`, and checks
/// them (§5.4 step 2).
fn check(
    dir: &Path,
    xml: &str,
    id: &str,
    sha256: &str,
    expected: &Expected,
) -> Result<[(&'static str, Vec<u8>); 3]> {
    let input = json!({"id": id, "level": "L4", "sha256": sha256});
    let golden = read(dir, "golden.json")?;
    let doc: Value = serde_json::from_slice(&golden).context("golden.json is not JSON")?;
    expected.golden.validate(&doc).context("golden.json")?;
    ensure!(
        golden_bytes(&doc)?.as_bytes() == golden,
        "golden.json is not in canonical form"
    );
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
    let decoded = canon::decode(&mods).context("mods.json is not canonical")?;
    ensure!(
        canon::encode(&decoded).as_bytes() == mods,
        "mods.json is not in canonical form"
    );
    ensure!(
        doc.get("input") == Some(&input),
        "mods.json names another input"
    );
    let xml = read(dir, xml)?;
    ensure!(
        xml.starts_with(XML_HEADER.as_bytes()),
        "the build XML does not start with PoB's XML header"
    );
    Ok([
        ("build.xml", xml),
        ("golden.json", golden),
        ("mods.json", mods),
    ])
}

// Spec: crosscheck.md §7.2. A trace is installed only beside the golden its traced run
// reproduced: the traced `golden.json` must equal the one being installed byte for byte.
/// Reads and checks the `trace.json` in `dir` of the fixture `id`: it must have run with the
/// committed capture points as staged for a trace capturing `state` and capture only at declared
/// points, and the traced `golden.json` beside it must equal `golden`. Returns the trace's bytes.
fn check_trace(
    dir: &Path,
    id: &str,
    sha256: &str,
    golden: &[u8],
    expected: &Expected,
    state: TraceState,
) -> Result<Vec<u8>> {
    let trace = read(dir, "trace.json")?;
    let doc: Value = serde_json::from_slice(&trace).context("trace.json is not JSON")?;
    expected.trace.validate(&doc).context("trace.json")?;
    ensure!(
        doc.get("input") == Some(&json!({"id": id, "level": "L4", "sha256": sha256})),
        "trace.json names another input"
    );
    ensure!(
        doc.get("capture_points").and_then(Value::as_str) == Some(expected.points_sha256(state)),
        "trace.json ran with other capture points than meta/capture_points.toml; regenerate it"
    );
    let points = doc["captures"].as_array().into_iter().flatten();
    for point in points.filter_map(|capture| capture["point"].as_str()) {
        ensure!(
            expected.point_ids.contains(point),
            "trace.json captures at {point:?}, which meta/capture_points.toml does not declare"
        );
    }
    check_mod_order(&doc).context("trace.json")?;
    ensure!(
        read(dir, "golden.json")? == golden,
        "the traced golden.json differs from the golden being installed"
    );
    Ok(trace)
}

// Spec: crosscheck.md §7.6. A state capture writes each ModList layer's mods and each ModDb
// name's mods in ascending canon byte order.
/// Fails unless every pooled ModList array part and ModDB `mods/<name>` list of the trace `doc`
/// is in canonical order.
fn check_mod_order(doc: &Value) -> Result<()> {
    let objects = doc["objects"].as_object().into_iter().flatten();
    for (id, object) in objects {
        let data = canon::decode(object["data"].to_string().as_bytes())
            .with_context(|| format!("object {id} has data that is not canon"))?;
        match object["class"].as_str() {
            Some("ModList") => non_decreasing(&array_part(&data))
                .with_context(|| format!("object {id} (ModList)"))?,
            Some("ModDB") => {
                let mods = match &data {
                    CanonValue::Object(fields) => fields.get(&CanonKey::Str("mods".to_owned())),
                    _ => None,
                };
                if let Some(CanonValue::Object(by_name)) = mods {
                    for (name, list) in by_name {
                        let name = match name {
                            CanonKey::Str(name) => name.clone(),
                            CanonKey::Int(index) => format!("#{}", index.get()),
                        };
                        non_decreasing(&array_part(list))
                            .with_context(|| format!("object {id} (ModDB) mods/{name}"))?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The integer-keyed items of `table` with their indices, in index order.
fn array_part(table: &CanonValue) -> Vec<(i64, &CanonValue)> {
    match table {
        CanonValue::Array(items) => (1..).zip(items).collect(),
        CanonValue::Object(fields) => fields
            .iter()
            .filter_map(|(key, value)| match key {
                CanonKey::Int(index) => Some((index.get(), value)),
                CanonKey::Str(_) => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Fails at the first mod of `mods` whose canon bytes sort before the previous mod's.
fn non_decreasing(mods: &[(i64, &CanonValue)]) -> Result<()> {
    let encoded: Vec<(i64, String)> = mods
        .iter()
        .map(|(index, value)| (*index, canon::encode(value)))
        .collect();
    for pair in encoded.windows(2) {
        let [(_, before), (index, after)] = pair else {
            continue;
        };
        ensure!(
            before <= after,
            "mod #{index} is out of canonical order (crosscheck.md §7.6); regenerate the trace"
        );
    }
    Ok(())
}

/// The bytes §5.1 gives `doc`, a `golden-build.v1` document: compact JSON with members in the
/// order of the spec's example, canon leaves and each `output` in the flattened encoding.
fn golden_bytes(doc: &Value) -> Result<String> {
    let leaves = |value: &Value, keys: &[&str]| -> Result<String> {
        let members = keys
            .iter()
            .map(|key| Ok(format!("{}:{}", json!(key), leaf(&value[*key])?)))
            .collect::<Result<Vec<_>>>()?;
        Ok(format!("{{{}}}", members.join(",")))
    };
    Ok(format!(
        r#"{{"schema":{},"pob":{},"input":{},"main_skill":{},"actors":{{"player":{},"minion":{}}}}}"#,
        leaf(&doc["schema"])?,
        leaves(
            &doc["pob"],
            &["commit", "image", "harness_version", "tree_version"]
        )?,
        leaves(&doc["input"], &["id", "level", "sha256"])?,
        leaves(&doc["main_skill"], &["group", "skill_id", "part"])?,
        actor(&doc["actors"]["player"])?,
        actor(&doc["actors"]["minion"])?,
    ))
}

/// A canon leaf (§3.1), or `null`.
fn leaf(value: &Value) -> Result<String> {
    if value.is_null() {
        return Ok("null".to_owned());
    }
    Ok(canon::encode(&canon::decode(value.to_string().as_bytes())?))
}

/// An actor of `golden.json`: `null`, or its output in the flattened encoding (§3.4).
fn actor(value: &Value) -> Result<String> {
    if value.is_null() {
        return Ok("null".to_owned());
    }
    let output = canon::decode_flat(value["output"].to_string().as_bytes())?;
    Ok(format!("{{\"output\":{}}}", canon::encode_flat(&output)?))
}

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    let path = dir.join(name);
    fs::read(&path).with_context(|| format!("reading {}", path.display()))
}

/// Installs every fixture's files under `root/tests/crosscheck/golden/L4/<id>/` and removes the
/// directories there of fixtures that are not in `checked` (§5.4 step 3). Everything is checked
/// before the first write.
fn install(root: &Path, checked: &[(&str, Files)]) -> Result<()> {
    let rel = format!("{GOLDEN_DIR}/L4");
    check_destination(root, &format!("{GOLDEN_DIR}/{}", manifest::NAME))?;
    for (id, _) in checked {
        for name in NAMES {
            check_destination(root, &format!("{rel}/{id}/{name}"))?;
        }
    }
    let dest = root.join(&rel);
    let fixtures = fixture_dirs(&dest)?;
    for (id, files) in checked {
        for (name, bytes) in files {
            write_new(root, &format!("{rel}/{id}/{name}"), bytes)?;
        }
    }
    let active: BTreeSet<&str> = checked.iter().map(|(id, _)| *id).collect();
    for name in fixtures
        .iter()
        .filter(|name| !active.contains(name.as_str()))
    {
        let path = dest.join(name);
        fs::remove_dir_all(&path).with_context(|| format!("removing {}", path.display()))?;
    }
    Ok(())
}

/// The fixture directories in `dest`, which must hold nothing else, each holding only golden
/// files that are regular files. A missing `dest` holds none.
fn fixture_dirs(dest: &Path) -> Result<Vec<String>> {
    if !fs::symlink_metadata(dest).is_ok_and(|meta| meta.is_dir()) {
        ensure!(!dest.exists(), "{} is not a directory", dest.display());
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(dest).with_context(|| format!("listing {}", dest.display()))? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().into_string().ok();
        let Some(name) = name.filter(|_| entry.file_type().is_ok_and(|kind| kind.is_dir())) else {
            bail!("{} is not a fixture directory", path.display());
        };
        for file in fs::read_dir(&path).with_context(|| format!("listing {}", path.display()))? {
            let file = file?;
            let golden = file.file_type()?.is_file()
                && file
                    .file_name()
                    .to_str()
                    .is_some_and(|name| NAMES.contains(&name));
            ensure!(golden, "{} is not a golden file", file.path().display());
        }
        names.push(name);
    }
    Ok(names)
}

/// Writes `bytes` to a new hidden file beside `root/path`, never through a symlink, and renames
/// it into place.
pub(super) fn write_new(root: &Path, path: &str, bytes: &[u8]) -> Result<()> {
    let dest = create_parents(root, path, &mut Vec::new())?;
    let name = dest
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let temp = dest.with_file_name(format!(".{name}.tmp"));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&temp)
        .and_then(|mut file| file.write_all(bytes))
        .with_context(|| format!("writing {}", temp.display()))?;
    fs::rename(&temp, &dest).with_context(|| format!("renaming {}", temp.display()))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    const SHA: &str = "1111111111111111111111111111111111111111111111111111111111111111";

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    const OUTPUT: TraceState = TraceState::OutputOnly;
    const LISTED: TraceState = TraceState::Listed;

    fn expected() -> Expected {
        Expected::load(&root()).unwrap()
    }

    fn golden_json() -> String {
        let pin = expected().pin;
        let pin = pin.as_object().unwrap();
        let pin = ["commit", "image", "harness_version", "tree_version"]
            .map(|key| format!("{}:{}", json!(key), pin[key]))
            .join(",");
        format!(
            r#"{{"schema":"golden-build.v1","pob":{{{pin}}},"input":{{"id":"a-l1","level":"L4","sha256":"{SHA}"}},"main_skill":{{"group":1,"skill_id":null,"part":null}},"actors":{{"player":{{"output":{{"/Life":12}}}},"minion":null}}}}"#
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
        let files = check(dir.path(), "build.xml.txt", "a-l1", SHA, &expected()).unwrap();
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
                golden.replace("1_0", "0_4"),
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
                golden.replace("\"/Life\":12", "\"/Life\":12.0"),
                mods.clone(),
                xml(),
                "golden.json is not in canonical form",
            ),
            (
                golden.replace("{\"schema\"", "{\"pob\":{},\"schema\""),
                mods.clone(),
                xml(),
                "golden.json is not in canonical form",
            ),
            (
                golden.replace(
                    "\"main_skill\":{\"group\":1,\"skill_id\":null,\"part\":null}",
                    "\"main_skill\":{\"skill_id\":null,\"group\":1,\"part\":null}",
                ),
                mods.clone(),
                xml(),
                "golden.json is not in canonical form",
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
            let err = check(dir.path(), "build.xml.txt", "a-l1", SHA, &expected()).unwrap_err();
            assert!(format!("{err:#}").contains(reason), "{reason}: {err:#}");
        }
        let missing = TempDir::new().unwrap();
        assert!(check(missing.path(), "build.xml.txt", "a-l1", SHA, &expected()).is_err());
    }

    fn files() -> Files {
        [
            ("build.xml", b"x".to_vec()),
            ("golden.json", b"g".to_vec()),
            ("mods.json", b"m".to_vec()),
            ("trace.json", b"t".to_vec()),
        ]
    }

    /// A repository root whose goldens hold the inactive fixture `retired-l1`.
    fn repo_with_a_retired_golden() -> (TempDir, std::path::PathBuf) {
        let root = TempDir::new().unwrap();
        let dest = root.path().join(GOLDEN_DIR).join("L4");
        fs::create_dir_all(dest.join("retired-l1")).unwrap();
        fs::write(dest.join("retired-l1/golden.json"), "{}").unwrap();
        (root, dest)
    }

    #[test]
    fn install_writes_the_files_and_removes_inactive_fixtures() {
        let (root, dest) = repo_with_a_retired_golden();
        fs::create_dir_all(dest.join("a-l1")).unwrap();
        fs::write(dest.join("a-l1/golden.json"), "old").unwrap();
        install(root.path(), &[("a-l1", files())]).unwrap();
        for (name, bytes) in files() {
            assert_eq!(fs::read(dest.join("a-l1").join(name)).unwrap(), bytes);
        }
        let left: Vec<_> = fs::read_dir(dest.join("a-l1")).unwrap().collect();
        assert_eq!(left.len(), 4);
        assert!(!dest.join("retired-l1").exists());
    }

    /// Plants something unsafe in the goldens directory, given a directory outside it.
    type Plant = fn(&Path, &Path);

    #[test]
    fn install_rejects_an_unsafe_tree_before_writing() {
        let elsewhere = TempDir::new().unwrap();
        let cases: [(&str, Plant); 6] = [
            ("a stray file", |dest, _| {
                fs::write(dest.join("stray.json"), "{}").unwrap();
            }),
            ("a stray file in a fixture", |dest, _| {
                fs::write(dest.join("retired-l1/.golden.json.tmp"), "").unwrap();
            }),
            ("a directory in a fixture", |dest, _| {
                fs::create_dir(dest.join("retired-l1/sub")).unwrap();
            }),
            ("a symlinked golden file", |dest, elsewhere| {
                fs::create_dir(dest.join("a-l1")).unwrap();
                symlink(elsewhere, dest.join("a-l1/mods.json")).unwrap();
            }),
            ("a symlinked fixture", |dest, elsewhere| {
                symlink(elsewhere, dest.join("a-l1")).unwrap();
            }),
            ("a symlinked ancestor", |dest, elsewhere| {
                let golden = dest.parent().unwrap();
                fs::rename(golden, elsewhere.join("golden")).unwrap();
                symlink(elsewhere.join("golden"), golden).unwrap();
            }),
        ];
        for (case, plant) in cases {
            let (root, dest) = repo_with_a_retired_golden();
            let target = elsewhere.path().join(case);
            fs::create_dir(&target).unwrap();
            plant(&dest, &target);
            assert!(
                install(root.path(), &[("a-l1", files())]).is_err(),
                "{case}"
            );
            assert!(!dest.join("a-l1/golden.json").exists(), "{case}");
            assert!(!target.join("golden.json").exists(), "{case}");
            assert!(dest.join("retired-l1").exists(), "{case}");
        }
    }

    /// A repository root holding the committed pin, schemas, L4 fixtures and inventory, with the
    /// committed goldens as the `golden` and `trace` cache outputs.
    fn repo_with_cached_goldens() -> TempDir {
        let real = root().canonicalize().unwrap();
        let dir = TempDir::new().unwrap();
        let copy = |from: &Path, to: &Path| {
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::copy(from, to).unwrap();
        };
        for rel in [
            "harness/pob.lock.toml",
            "harness/scripts.toml",
            "tests/crosscheck/fixtures-inventory/fixtures.toml",
            "tests/crosscheck/meta/capture_points.toml",
        ] {
            copy(&real.join(rel), &dir.path().join(rel));
        }
        for sub in ["tests/crosscheck/schema", "tests/crosscheck/fixtures/L4"] {
            for entry in fs::read_dir(real.join(sub)).unwrap() {
                let entry = entry.unwrap();
                copy(&entry.path(), &dir.path().join(sub).join(entry.file_name()));
            }
        }
        for id in Inventory::load(&real).unwrap().active_l4() {
            let cached = [
                (CACHE, "build.xml", "build.xml.txt"),
                (CACHE, "golden.json", "golden.json"),
                (CACHE, "mods.json", "mods.json"),
                (TRACE_CACHE, "trace.json", "trace.json"),
                (TRACE_CACHE, "golden.json", "golden.json"),
            ];
            for (cache, name, cached) in cached {
                let from = real.join(GOLDEN_DIR).join("L4").join(id).join(name);
                copy(
                    &from,
                    &dir.path().join(cache).join("L4").join(id).join(cached),
                );
            }
        }
        dir
    }

    #[test]
    fn install_from_cache_installs_every_active_fixture() {
        let dir = repo_with_cached_goldens();
        install_from_cache(dir.path()).unwrap();
        let real = root().canonicalize().unwrap();
        for id in Inventory::load(&real).unwrap().active_l4() {
            for name in NAMES {
                let rel = format!("{GOLDEN_DIR}/L4/{id}/{name}");
                assert_eq!(
                    fs::read(dir.path().join(&rel)).unwrap(),
                    fs::read(real.join(&rel)).unwrap()
                );
            }
        }
    }

    #[test]
    fn install_from_cache_with_an_invalid_second_fixture_writes_nothing() {
        let dir = repo_with_cached_goldens();
        let real = root().canonicalize().unwrap();
        let inventory = Inventory::load(&real).unwrap();
        let ids: Vec<&str> = inventory.active_l4().into_iter().collect();
        let golden = dir
            .path()
            .join(CACHE)
            .join("L4")
            .join(ids[1])
            .join("golden.json");
        fs::write(&golden, "{}").unwrap();
        let err = install_from_cache(dir.path()).unwrap_err();
        assert!(format!("{err:#}").contains(ids[1]), "{err:#}");
        assert!(!dir.path().join(GOLDEN_DIR).exists());
    }

    /// A directory holding a trace of `a-l1` and its traced `golden.json`.
    fn trace_outputs(trace: &str, golden: &str) -> TempDir {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("trace.json"), trace).unwrap();
        fs::write(dir.path().join("golden.json"), golden).unwrap();
        dir
    }

    fn trace_json() -> String {
        let points = expected().output_only_sha256;
        format!(
            r#"{{"schema":"trace.v1","input":{{"id":"a-l1","level":"L4","sha256":"{SHA}"}},"capture_points":"{points}","calls":[{{"seq":1,"fn":"calcs.perform","actor":null,"skill":null,"mode":"MAIN","pass":"main","depth":0}}],"writes":[],"captures":[{{"point":"perform.exit","actor":"player","skill":null,"hand":null,"pass":"main","occurrence":1,"call_seq":1,"output":null}}]}}"#
        )
    }

    #[test]
    fn check_trace_accepts_a_trace_beside_the_golden_being_installed() {
        let dir = trace_outputs(&trace_json(), "g");
        let trace = check_trace(dir.path(), "a-l1", SHA, b"g", &expected(), OUTPUT).unwrap();
        assert_eq!(trace, trace_json().into_bytes());
    }

    #[test]
    fn check_trace_accepts_a_v2_trace_with_state_and_its_object_pool() {
        let state = r#""output":null,"state":{"data":{"skill":{"data":{"attackTime":500}}},"refs":{"/skill/modList":"object:0123456789abcdef"},"stats":{"enemy":{"$t":"empty"}}}"#;
        let object = r#"{"0123456789abcdef":{"class":"ModList","data":{"parent":false},"refs":{"/actor":"actor:player"}}}"#;
        let expected = expected();
        let v1 = trace_json()
            .replace("trace.v1", "trace.v2")
            .replace(&expected.output_only_sha256, &expected.listed_sha256)
            .replace(r#""output":null"#, state);
        let trace = format!(r#"{},"objects":{object}}}"#, v1.strip_suffix('}').unwrap());
        let dir = trace_outputs(&trace, "g");
        let checked = check_trace(dir.path(), "a-l1", SHA, b"g", &expected, LISTED).unwrap();
        assert_eq!(checked, trace.into_bytes());
        let err = check_trace(dir.path(), "a-l1", SHA, b"g", &expected, OUTPUT).unwrap_err();
        assert!(
            format!("{err:#}").contains("other capture points"),
            "{err:#}"
        );
        assert_ne!(expected.output_only_sha256, expected.listed_sha256);
    }

    fn v2_trace_with(objects: &str) -> String {
        let expected = expected();
        let v1 = trace_json()
            .replace("trace.v1", "trace.v2")
            .replace(&expected.output_only_sha256, &expected.listed_sha256);
        format!(r#"{},"objects":{objects}}}"#, v1.strip_suffix('}').unwrap())
    }

    const LIFE: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}"#;
    const MANA: &str = r#"{"flags":0,"keywordFlags":0,"name":"Mana","type":"BASE","value":1}"#;

    #[test]
    fn check_trace_accepts_mods_in_canonical_order() {
        let objects = format!(
            r#"{{"0123456789abcdef":{{"class":"ModList","data":[{LIFE},{LIFE},{MANA}],"refs":{{"$t":"empty"}}}},"1123456789abcdef":{{"class":"ModDB","data":{{"mods":{{"Life":[{LIFE},{MANA}],"Mana":{{"$t":"empty"}}}},"parent":false}},"refs":{{"$t":"empty"}}}}}}"#
        );
        let dir = trace_outputs(&v2_trace_with(&objects), "g");
        check_trace(dir.path(), "a-l1", SHA, b"g", &expected(), LISTED).unwrap();
    }

    #[test]
    fn check_trace_refuses_mods_out_of_canonical_order_naming_object_and_index() {
        let cases = [
            (
                format!(
                    r##"{{"0123456789abcdef":{{"class":"ModList","data":{{"#1":{LIFE},"#2":{MANA},"#3":{LIFE},"parent":false}},"refs":{{"$t":"empty"}}}}}}"##
                ),
                "object 0123456789abcdef (ModList): mod #3 is out of canonical order",
            ),
            (
                format!(
                    r#"{{"1123456789abcdef":{{"class":"ModDB","data":{{"mods":{{"Life":[{MANA},{LIFE}]}},"parent":false}},"refs":{{"$t":"empty"}}}}}}"#
                ),
                "object 1123456789abcdef (ModDB) mods/Life: mod #2 is out of canonical order",
            ),
        ];
        for (objects, reason) in cases {
            let dir = trace_outputs(&v2_trace_with(&objects), "g");
            let err = check_trace(dir.path(), "a-l1", SHA, b"g", &expected(), LISTED).unwrap_err();
            assert!(format!("{err:#}").contains(reason), "{reason}: {err:#}");
        }
    }

    #[test]
    fn check_trace_rejects_a_foreign_invalid_or_mismatched_trace() {
        let trace = trace_json();
        let cases = [
            (trace.replace("a-l1", "b-l1"), "g", "names another input"),
            (
                trace.replace(SHA, &"2".repeat(64)),
                "g",
                "names another input",
            ),
            (
                trace.replace("trace.v1", "trace.v3"),
                "g",
                "invalid against trace.v1",
            ),
            (
                trace.replace("trace.v1", "trace.v2"),
                "g",
                "invalid against trace.v2",
            ),
            ("[".to_owned(), "g", "not JSON"),
            (
                trace.replace(&expected().output_only_sha256, &"3".repeat(64)),
                "g",
                "other capture points",
            ),
            (
                trace.replace(
                    &format!(",\"capture_points\":\"{}\"", expected().output_only_sha256),
                    "",
                ),
                "g",
                "other capture points",
            ),
            (
                trace.replace(&expected().output_only_sha256, &expected().listed_sha256),
                "g",
                "other capture points",
            ),
            (
                trace.replace("perform.exit", "perform.entry"),
                "g",
                "does not declare",
            ),
            (
                trace.clone(),
                "g2",
                "differs from the golden being installed",
            ),
        ];
        for (trace, golden, reason) in cases {
            let dir = trace_outputs(&trace, golden);
            let err = check_trace(dir.path(), "a-l1", SHA, b"g", &expected(), OUTPUT).unwrap_err();
            assert!(format!("{err:#}").contains(reason), "{reason}: {err:#}");
        }
        let missing = TempDir::new().unwrap();
        assert!(check_trace(missing.path(), "a-l1", SHA, b"g", &expected(), OUTPUT).is_err());
    }

    #[test]
    fn install_from_cache_refuses_a_trace_of_another_golden_and_writes_nothing() {
        let dir = repo_with_cached_goldens();
        let real = root().canonicalize().unwrap();
        let inventory = Inventory::load(&real).unwrap();
        let id = inventory.active_l4().into_iter().next().unwrap();
        let traced = dir.path().join(TRACE_CACHE).join("L4").join(id);
        fs::write(traced.join("golden.json"), "{}").unwrap();
        let err = install_from_cache(dir.path()).unwrap_err();
        assert!(format!("{err:#}").contains("differs"), "{err:#}");
        assert!(!dir.path().join(GOLDEN_DIR).exists());
    }

    #[test]
    fn committed_golden_traces_keep_their_mods_in_canonical_order() {
        let golden = root().join(GOLDEN_DIR).join("L4");
        let mut v2 = 0;
        for entry in fs::read_dir(&golden).unwrap() {
            let path = entry.unwrap().path().join("trace.json");
            let doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            if doc["schema"] == "trace.v2" {
                v2 += 1;
            }
            check_mod_order(&doc).unwrap_or_else(|err| panic!("{}: {err:#}", path.display()));
        }
        assert!(v2 > 0, "no trace.v2 golden under {}", golden.display());
    }

    #[test]
    fn committed_goldens_match_the_fixtures_the_inventory_and_the_manifest() {
        let root = root().canonicalize().unwrap();
        let golden = root.join(GOLDEN_DIR);
        let lock = PobLock::load(&root).unwrap();
        assert_eq!(
            manifest::render(&lock, &golden).unwrap(),
            fs::read_to_string(golden.join(manifest::NAME)).unwrap()
        );
        let names = |dir: &Path, suffix: &str| -> BTreeSet<String> {
            fs::read_dir(dir)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .filter_map(|name| name.strip_suffix(suffix).map(str::to_owned))
                .collect()
        };
        let inventory = Inventory::load(&root).unwrap();
        let active: BTreeSet<String> = inventory
            .active_l4()
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(names(&root.join(INPUT_ROOT).join("L4"), ".toml"), active);
        assert_eq!(names(&golden.join("L4"), ""), active);
        let expected = expected();
        for id in &active {
            let sha256 = fixture_sha256(&root, id).unwrap();
            let dir = golden.join("L4").join(id);
            let [_, (_, bytes), _] = check(&dir, "build.xml", id, &sha256, &expected)
                .unwrap_or_else(|err| panic!("{id}: {err:#}"));
            check_trace(
                &dir,
                id,
                &sha256,
                &bytes,
                &expected,
                inventory.trace_state(id),
            )
            .unwrap_or_else(|err| panic!("{id}: {err:#}"));
        }
    }
}
