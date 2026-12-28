//! The theory-craft checkout the `tc` commands other than `eval` read: its game data, L4
//! fixtures and crosscheck files.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use tc_crosscheck::data::{load_dir, load_rules};
use tc_crosscheck::driver::{excerpt, read_capped};
use tc_data::GameData;
use tc_modparser::Rules;

use crate::CliError;

/// Where the committed L4 fixtures live, relative to the checkout.
pub const GOLDEN: &str = "tests/crosscheck/golden/L4";

/// The largest crosscheck file read, the size of the largest trace the crosscheck reads.
pub const FILE_CAP: u64 = tc_crosscheck::attribution::INSTANCES_CAP;

/// A theory-craft checkout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    root: PathBuf,
}

impl Workspace {
    /// The nearest directory at or above `start` that holds the L4 fixtures.
    ///
    /// # Errors
    ///
    /// [`CliError::NoWorkspace`] when there is none.
    pub fn discover(start: &Path) -> Result<Self, CliError> {
        start
            .ancestors()
            .find(|dir| dir.join(GOLDEN).is_dir())
            .map(|root| Self {
                root: root.to_path_buf(),
            })
            .ok_or_else(|| CliError::NoWorkspace {
                start: start.to_path_buf(),
            })
    }

    /// The checkout's root directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `path`, relative to the root.
    #[must_use]
    pub fn path(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    /// The game data directory, `data/pob-<sha8>`, relative to the root.
    ///
    /// # Errors
    ///
    /// [`CliError::Io`] when `data/` cannot be listed; [`CliError::DataDir`] unless it holds
    /// exactly one such directory.
    pub fn data_dir(&self) -> Result<String, CliError> {
        let data = self.path("data");
        let io = |source| CliError::Io {
            path: data.clone(),
            source,
        };
        let mut dirs = Vec::new();
        for entry in fs::read_dir(&data).map_err(io)? {
            let entry = entry.map_err(io)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("pob-") && entry.path().is_dir() {
                dirs.push(name);
            }
        }
        match dirs.as_slice() {
            [dir] => Ok(format!("data/{dir}")),
            _ => Err(CliError::DataDir { found: dirs.len() }),
        }
    }

    /// Loads the game data.
    ///
    /// # Errors
    ///
    /// As [`Self::data_dir`]; [`CliError::Corpus`] when the data does not load.
    pub fn data(&self) -> Result<GameData, CliError> {
        let dir = self.data_dir()?;
        load_dir(&self.path(&dir)).map_err(|err| CliError::corpus(dir, err))
    }

    /// Loads the parser tables of `data`, the game data, and compiles them for parser mode.
    ///
    /// # Errors
    ///
    /// As [`Self::data_dir`]; [`CliError::Corpus`] when the tables do not load.
    pub fn rules(&self, data: &GameData) -> Result<Rules, CliError> {
        let dir = self.data_dir()?;
        load_rules(&self.path(&dir), data).map_err(|err| CliError::corpus(dir, err))
    }

    /// The directory of L4 fixture `id`, relative to the root.
    ///
    /// # Errors
    ///
    /// [`CliError::NoFixture`] when `id` is not a fixture id or no such fixture is committed.
    pub fn fixture(&self, id: &str) -> Result<String, CliError> {
        let dir = format!("{GOLDEN}/{id}");
        if is_fixture_id(id) && self.path(&dir).join("build.xml").is_file() {
            Ok(dir)
        } else {
            Err(CliError::NoFixture { id: excerpt(id) })
        }
    }

    /// The bytes of `path`, relative to the root, of at most [`FILE_CAP`] bytes.
    ///
    /// # Errors
    ///
    /// [`CliError::Io`] when it cannot be read; [`CliError::Corpus`] when it is larger.
    pub fn read(&self, path: &str) -> Result<Vec<u8>, CliError> {
        read_file(&self.path(path), FILE_CAP)
    }

    /// The text of `path`, relative to the root, of at most [`FILE_CAP`] bytes.
    ///
    /// # Errors
    ///
    /// As [`Self::read`]; [`CliError::Corpus`] when it is not UTF-8.
    pub fn read_text(&self, path: &str) -> Result<String, CliError> {
        String::from_utf8(self.read(path)?).map_err(|err| CliError::corpus(path, err))
    }
}

/// The bytes of the file at `path`, of at most `cap` bytes.
pub(crate) fn read_file(path: &Path, cap: u64) -> Result<Vec<u8>, CliError> {
    let file = File::open(path).map_err(|source| CliError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    read_capped("file", file, cap).map_err(|err| CliError::corpus(path.display().to_string(), err))
}

/// Whether `text` has the form of a fixture id, `[a-z0-9][a-z0-9-]*`. A build code never has
/// it: a zlib stream's first two bytes encode as `e` and an upper-case letter.
pub(crate) fn is_fixture_id(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn fixture_accepts_a_committed_id_and_rejects_unknown_or_malformed_ones() {
        let workspace = Workspace::discover(&repo()).unwrap();
        assert_eq!(
            workspace.fixture("empty-warrior-l1").unwrap(),
            "tests/crosscheck/golden/L4/empty-warrior-l1"
        );
        for id in ["empty-warrior-l2", "../L4/empty-warrior-l1", "", "Empty"] {
            let err = workspace.fixture(id).unwrap_err();
            assert!(matches!(err, CliError::NoFixture { .. }), "{id}");
        }
    }

    #[test]
    fn is_fixture_id_never_matches_a_build_code() {
        let code = tc_build::encode(b"<PathOfBuilding2/>");
        assert!(!is_fixture_id(&code));
        assert!(is_fixture_id("tree-life-witch-l90"));
        assert!(!is_fixture_id("-a"));
    }
}
