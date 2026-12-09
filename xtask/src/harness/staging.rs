//! The input directory mounted read-only at `/in`. It lives under the repository's
//! `.cache/staged`, so it is reachable by the container user.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::container::with_staged;
use super::unique_name;

/// A fresh, world-readable directory, removed on drop and on SIGINT/SIGTERM.
pub(crate) struct StagedInput(PathBuf);

impl StagedInput {
    /// Creates `<root>/.cache/staged/in-<pid>-<nanos>`.
    pub(crate) fn create(root: &Path) -> Result<Self> {
        let parent = root.join(".cache/staged");
        fs::create_dir_all(&parent).with_context(|| format!("creating {}", parent.display()))?;
        let dir = parent.join(unique_name("in"));
        with_staged(|slot| {
            fs::create_dir(&dir).with_context(|| format!("creating {}", dir.display()))?;
            *slot = Some(dir.clone());
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))
                .with_context(|| format!("setting permissions on {}", dir.display()))?;
            Ok(Self(dir))
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for StagedInput {
    fn drop(&mut self) {
        with_staged(|slot| {
            let _ = fs::remove_dir_all(&self.0);
            *slot = None;
        });
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn creates_a_world_readable_directory_removed_on_drop() {
        let root = TempDir::new().unwrap();
        let staged = StagedInput::create(root.path()).unwrap();
        let mode = fs::metadata(staged.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        let dir = staged.path().to_path_buf();
        drop(staged);
        assert!(!dir.exists());
    }
}
