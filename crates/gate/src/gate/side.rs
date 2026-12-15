//! One side of a pull request, BASE or the PR head: the files its two named runs are planned and
//! scored with, and its inventory (docs/design/crosscheck.md §9.6, §14.2, §14.5).
//!
//! A side is read from git objects, never from a checkout, so the PR head's files are only ever
//! data. The `plan` job copies the PR side's files into `proposed.json` beside `plan.json`, out
//! of the candidate's reach; `evaluate` reads BASE's side from its own checkout's commit.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use tc_judge::driver::staging::STAGED_FILE_CAP;
use tc_judge::driver::{check_rel_path, excerpt};
use tc_judge::inventory::{Inventory, Item, ItemRef, PolicyFile, RunInputs, Sha256};
use tc_judge::l4::{self, Golden, Slice};
use tc_judge::records::{ItemId, Level};
use tc_judge::tolerance::Tolerance;

use crate::git;

/// The fixture inventory.
pub const FIXTURES: &str = "tests/crosscheck/fixtures-inventory/fixtures.toml";
/// The slice directory.
pub const SLICES: &str = "tests/crosscheck/fixtures-inventory/slices/";
/// The L4 goldens, one directory per fixture.
pub const GOLDEN: &str = "tests/crosscheck/golden/L4/";
/// The committed baseline.
pub const BASELINE: &str = "tests/crosscheck/baseline/";
/// The PoB pin, which names the game data directory.
pub const PIN: &str = "harness/pob.lock.toml";

/// The golden files of a fixture the gate reads: its input and its expected results.
const FIXTURE_FILES: [&str; 3] = ["build.xml", "golden.json", "mods.json"];

/// Files by path from the repository root.
pub type Files = BTreeMap<String, Vec<u8>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureInventory {
    #[serde(rename = "schema")]
    _schema: FixturesSchema,
    #[serde(rename = "fixture", default)]
    fixtures: Vec<FixtureEntry>,
}

#[derive(Deserialize)]
enum FixturesSchema {
    #[serde(rename = "fixtures.v1")]
    V1,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureEntry {
    id: String,
    #[serde(rename = "level")]
    _level: FixtureLevel,
    status: FixtureStatus,
    #[serde(rename = "reason")]
    _reason: Option<String>,
    /// Whether the fixture's trace records engine state at the injection points; it changes no gated item.
    #[serde(rename = "trace_state", default)]
    _trace_state: bool,
}

#[derive(Deserialize)]
enum FixtureLevel {
    L4,
}

#[derive(PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum FixtureStatus {
    Active,
    Retired,
}

#[derive(Deserialize)]
struct Pin {
    commit: String,
}

/// One side's files and inventory, and the identity of its game data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Side {
    files: Files,
    inventory: Inventory,
    data: Sha256,
}

/// The files of a side that are not game data, and its game data's identity: `proposed.json`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposed {
    schema: ProposedSchema,
    data: String,
    files: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
enum ProposedSchema {
    #[serde(rename = "proposed.v1")]
    V1,
}

/// The largest `proposed.json` read.
pub const PROPOSED_CAP: u64 = 256 << 20;

impl Side {
    /// Reads the side at `commit` of the repository at `repo`, with its game data. Returns the
    /// side and its game data files, by path under the data directory.
    pub fn read(repo: &Path, commit: &str) -> Result<(Self, Files)> {
        let prefixes = [FIXTURES, SLICES, GOLDEN, BASELINE, PIN]
            .into_iter()
            .chain(PolicyFile::ALL.map(PolicyFile::path));
        let prefixes: Vec<&str> = prefixes.collect();
        let wanted = |path: &str| {
            path.strip_prefix(GOLDEN).is_none_or(|rest| {
                FIXTURE_FILES
                    .iter()
                    .any(|f| rest.ends_with(&format!("/{f}")))
            })
        };
        let files = git::read_tree(
            repo,
            commit,
            &prefixes,
            wanted,
            STAGED_FILE_CAP,
            PROPOSED_CAP,
        )?;
        let data = data_files(repo, commit, &files)?;
        let side = Self::new(files, data_identity(&data))?;
        Ok((side, data))
    }

    /// The side of `files` with the game data whose identity is `data`. Validates every schema
    /// the gate reads: the fixture inventory, the slices, the tolerance and the closed prefixes.
    pub fn new(files: Files, data: Sha256) -> Result<Self> {
        let mut inventory = Inventory::default();
        for fixture in active_fixtures(&files)? {
            let read = |name: &str| file(&files, &format!("{GOLDEN}{fixture}/{name}"));
            let golden: Vec<String> = [read("golden.json")?, read("mods.json")?]
                .iter()
                .zip(["golden.json", "mods.json"])
                .map(|(bytes, name)| format!("{name}\t{}\n", Sha256::of(bytes)))
                .collect();
            let item = Item {
                kind: l4::KIND.parse()?,
                input: Sha256::of(read("build.xml")?),
                golden: Sha256::of(golden.concat().as_bytes()),
            };
            let id: ItemId = fixture.parse()?;
            inventory.items.insert(
                ItemRef {
                    level: Level::L4,
                    id,
                },
                item,
            );
        }
        for (path, bytes) in files.range(SLICES.to_owned()..) {
            let Some(file_name) = path.strip_prefix(SLICES) else {
                break;
            };
            let name = file_name.strip_suffix(".toml").unwrap_or(file_name);
            let name = name.parse().context("a slice file name")?;
            ensure!(
                file_name.ends_with(".toml"),
                "{} is not a slice",
                excerpt(path)
            );
            let text = std::str::from_utf8(bytes).context("a slice that is not UTF-8")?;
            Slice::parse(&name, text).with_context(|| format!("slice {}", excerpt(path)))?;
            inventory.slices.insert(name, Sha256::of(bytes));
        }
        for policy in PolicyFile::ALL {
            if let Some(bytes) = files.get(policy.path()) {
                inventory.policy.insert(policy, Sha256::of(bytes));
            }
        }
        let side = Self {
            files,
            inventory,
            data,
        };
        side.tolerance()?;
        side.closed()?;
        Ok(side)
    }

    /// The side `proposed.json` holds.
    pub fn from_proposed(bytes: &[u8]) -> Result<Self> {
        ensure!(
            u64::try_from(bytes.len()).unwrap_or(u64::MAX) <= PROPOSED_CAP,
            "proposed.json is over its cap"
        );
        let proposed: Proposed = serde_json::from_slice(bytes).context("parsing proposed.json")?;
        let files = proposed
            .files
            .into_iter()
            .map(|(path, text)| (path, text.into_bytes()))
            .collect();
        Self::new(files, proposed.data.parse()?)
    }

    /// `proposed.json` for this side: its files and its game data's identity.
    pub fn to_proposed(&self) -> Result<Vec<u8>> {
        let files = self
            .files
            .iter()
            .map(|(path, bytes)| {
                let text = String::from_utf8(bytes.clone())
                    .with_context(|| format!("{} is not UTF-8", excerpt(path)))?;
                Ok((path.clone(), text))
            })
            .collect::<Result<_>>()?;
        let proposed = Proposed {
            schema: ProposedSchema::V1,
            data: self.data.to_string(),
            files,
        };
        serde_json::to_vec(&proposed).context("serialising proposed.json")
    }

    /// What the side's run evaluates with: its inventory and game data.
    #[must_use]
    pub fn run_inputs(&self) -> RunInputs {
        RunInputs {
            inventory: self.inventory.clone(),
            data: self.data,
        }
    }

    /// The side's inventory.
    #[must_use]
    pub fn inventory(&self) -> &Inventory {
        &self.inventory
    }

    /// The input of L4 fixture `id`, its `build.xml`.
    pub fn build_xml(&self, id: &ItemId) -> Result<&[u8]> {
        file(&self.files, &format!("{GOLDEN}{id}/build.xml"))
    }

    /// The goldens of L4 fixture `id`.
    pub fn golden(&self, id: &ItemId) -> Result<Golden> {
        let read = |name: &str| file(&self.files, &format!("{GOLDEN}{id}/{name}"));
        Golden::parse(read("golden.json")?, read("mods.json")?)
            .with_context(|| format!("the goldens of {}", excerpt(id.as_str())))
    }

    /// The side's slices that apply in oracle mode.
    pub fn slices(&self) -> Result<Vec<Slice>> {
        let mut slices = Vec::new();
        for name in self.inventory.slices.keys() {
            let path = format!("{SLICES}{}.toml", name.as_str());
            let text = std::str::from_utf8(file(&self.files, &path)?)?;
            slices.extend(Slice::parse(name, text)?);
        }
        Ok(slices)
    }

    /// The committed baseline files, by path under [`BASELINE`].
    #[must_use]
    pub fn baseline(&self) -> BTreeMap<String, Vec<u8>> {
        self.files
            .iter()
            .filter_map(|(path, bytes)| {
                Some((path.strip_prefix(BASELINE)?.to_owned(), bytes.clone()))
            })
            .collect()
    }

    /// The pin's bytes, if the side has one.
    #[must_use]
    pub fn pin(&self) -> Option<&[u8]> {
        self.files.get(PIN).map(Vec::as_slice)
    }

    /// The side's tolerance, if it has a tolerance file.
    pub fn tolerance(&self) -> Result<Option<Tolerance>> {
        self.files
            .get(PolicyFile::Tolerance.path())
            .map(|bytes| {
                let text = std::str::from_utf8(bytes).context("tolerance.toml is not UTF-8")?;
                Tolerance::from_toml(text).context("loading tolerance.toml")
            })
            .transpose()
    }

    /// The side's closed output prefixes; none without an `outputs.toml`.
    pub fn closed(&self) -> Result<tc_judge::compare::ClosedPrefixes> {
        let Some(bytes) = self.files.get(PolicyFile::Outputs.path()) else {
            return Ok(tc_judge::compare::ClosedPrefixes::default());
        };
        let text = std::str::from_utf8(bytes).context("outputs.toml is not UTF-8")?;
        l4::closed_prefixes(text).context("loading the closed prefixes of outputs.toml")
    }
}

/// The ids of the active L4 fixtures; none without a fixture inventory.
pub(crate) fn active_fixtures(files: &Files) -> Result<Vec<String>> {
    let Some(bytes) = files.get(FIXTURES) else {
        return Ok(Vec::new());
    };
    let inventory: FixtureInventory =
        toml::from_slice(bytes).context("parsing the fixture inventory")?;
    let mut ids = Vec::new();
    for entry in inventory.fixtures {
        if entry.status == FixtureStatus::Active {
            check_rel_path("fixture id", &entry.id)?;
            ensure!(!entry.id.contains('/'), "fixture id {}", excerpt(&entry.id));
            ids.push(entry.id);
        }
    }
    Ok(ids)
}

fn file<'f>(files: &'f Files, path: &str) -> Result<&'f [u8]> {
    files
        .get(path)
        .map(Vec::as_slice)
        .with_context(|| format!("{} is missing", excerpt(path)))
}

/// The game data files the pin names, by path under the data directory: `manifest.json` and
/// every file it lists.
fn data_files(repo: &Path, commit: &str, files: &Files) -> Result<Files> {
    let Some(pin) = files.get(PIN) else {
        return Ok(Files::new());
    };
    let pin: Pin = toml::from_slice(pin).context("parsing the pin")?;
    let short = pin
        .commit
        .get(..8)
        .context("the pin's commit is too short")?;
    let dir = format!("data/pob-{short}/");
    check_rel_path("data directory", dir.trim_end_matches('/'))?;
    let manifest_path = format!("{dir}manifest.json");
    let manifest = git::read_tree(
        repo,
        commit,
        &[&manifest_path],
        |_| true,
        STAGED_FILE_CAP,
        STAGED_FILE_CAP,
    )?
    .remove(&manifest_path)
    .context("the game data has no manifest.json")?;
    let listed: serde_json::Value =
        serde_json::from_slice(&manifest).context("parsing the data manifest")?;
    let mut paths = Vec::new();
    for entry in listed["files"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let path = entry["path"]
            .as_str()
            .context("a data file without a path")?;
        check_rel_path("data file", path)?;
        paths.push(format!("{dir}{path}"));
    }
    let mut tree = git::read_tree(
        repo,
        commit,
        &[&dir],
        |path| paths.iter().any(|listed| listed == path),
        STAGED_FILE_CAP,
        PROPOSED_CAP,
    )?;
    let mut data = Files::new();
    for path in paths {
        let Some(bytes) = tree.remove(&path) else {
            bail!("data file {} is missing", excerpt(&path));
        };
        let name = path.strip_prefix(&dir).unwrap_or(&path).to_owned();
        data.insert(name, bytes);
    }
    data.insert("manifest.json".to_owned(), manifest);
    Ok(data)
}

/// The identity of game data: the sha256 of one `<path>\t<sha256>\n` line per file, in path
/// order.
#[must_use]
pub fn data_identity(data: &Files) -> Sha256 {
    let lines: String = data
        .iter()
        .map(|(path, bytes)| format!("{path}\t{}\n", Sha256::of(bytes)))
        .collect();
    Sha256::of(lines.as_bytes())
}

#[cfg(test)]
pub(crate) mod tests;
