//! The input directory mounted read-only at `/in`. It lives under the repository's
//! `.cache/staged`, so it is reachable by the container user, and path arguments are copied
//! into it from `tests/crosscheck/fixtures`. Output files are staged next to it before they
//! move into place.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use super::container::with_staged;
use super::scripts::Arg;
use super::{owner_is_dead, unique_name};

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

    /// Copies an input file from under `input_root` into the staged directory.
    pub(crate) fn stage(&self, input_root: &Path, arg: Arg) -> Result<String> {
        match arg {
            Arg::Value(value) => Ok(value),
            Arg::Input(rel) => stage_input(input_root, &rel, self.path()),
        }
    }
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

/// Copies `input_root/rel` to `staged/rel` and returns its container path. The source must
/// resolve inside `input_root`, and it is opened without following a final symlink.
fn stage_input(input_root: &Path, rel: &Path, staged: &Path) -> Result<String> {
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
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&source)
        .with_context(|| format!("opening {}", source.display()))?;
    ensure!(
        file.metadata()?.is_file(),
        "input {} is not a file",
        rel.display()
    );
    let dest = staged.join(rel);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let mut copy = File::create(&dest).with_context(|| format!("creating {}", dest.display()))?;
    io::copy(&mut file, &mut copy).with_context(|| format!("staging {}", rel.display()))?;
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
