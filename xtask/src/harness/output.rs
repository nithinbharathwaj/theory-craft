//! The files of a framed stream (docs/design/crosscheck.md §2): staged in a private directory
//! while the stream is read, then moved into place under the output root by the host, as the
//! invoking user, only once the whole stream and the run have been accepted.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};

use super::container::with_staged;
use super::owner_is_dead;
use super::staging::StagedDir;

/// Staged output files; dropping them without [`Outputs::commit`] leaves nothing behind.
pub(crate) struct Outputs {
    root: PathBuf,
    staged: StagedDir,
    paths: Vec<String>,
}

impl Outputs {
    /// Starts staging outputs that [`Outputs::commit`] moves under `root`.
    pub(crate) fn create(root: &Path) -> Result<Self> {
        Ok(Self {
            root: root.to_path_buf(),
            staged: StagedDir::output(root)?,
            paths: Vec::new(),
        })
    }

    /// A new, empty staged file for the output `path`, which the caller has validated.
    pub(crate) fn file(&mut self, path: &str) -> Result<File> {
        let staged = self.staged.path().join(self.paths.len().to_string());
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&staged)
            .with_context(|| format!("creating {}", staged.display()))?;
        self.paths.push(path.to_owned());
        Ok(file)
    }

    /// Moves every staged file to its path under the root, replacing a regular file there, and
    /// returns the paths. Every destination is checked first: no directory on the way may be a
    /// symlink, and no destination may be anything but a regular file. Then each file moves to a
    /// hidden name in its destination directory; if any move fails, those files and the
    /// directories created for them are removed and nothing has changed. Only then are they
    /// renamed within their directories to their final names. A signal waits for all of it.
    pub(crate) fn commit(self) -> Result<Vec<String>> {
        for path in &self.paths {
            check_destination(&self.root, path)?;
        }
        with_staged(|_| {
            let mut created = Vec::new();
            let mut moved = Vec::new();
            if let Err(err) = self.move_beside(&mut created, &mut moved) {
                for (hidden, _) in &moved {
                    let _ = fs::remove_file(hidden);
                }
                for dir in created.iter().rev() {
                    let _ = fs::remove_dir(dir);
                }
                return Err(err);
            }
            rename_all(&moved, &self.paths)
        })?;
        Ok(self.paths)
    }

    /// Moves each staged file to a hidden sibling of its destination, recording the directories
    /// created and the `(hidden, destination)` pairs moved.
    fn move_beside(
        &self,
        created: &mut Vec<PathBuf>,
        moved: &mut Vec<(PathBuf, PathBuf)>,
    ) -> Result<()> {
        let pid = std::process::id();
        for (index, path) in self.paths.iter().enumerate() {
            let staged = self.staged.path().join(index.to_string());
            File::open(&staged)
                .and_then(|file| file.sync_all())
                .with_context(|| format!("syncing {}", staged.display()))?;
            let dest = create_parents(&self.root, path, created)?;
            let hidden = dest.with_file_name(format!(".tc-{pid}-{index}"));
            fs::rename(&staged, &hidden)
                .with_context(|| format!("moving {path} into {}", hidden.display()))?;
            moved.push((hidden, dest));
        }
        Ok(())
    }
}

/// Removes the hidden `.tc-<pid>-<n>` files that a commit killed with SIGKILL left under the
/// `prefixes` of `root`, if their process is gone. Symlinks are neither followed nor removed.
pub(crate) fn remove_stale(root: &Path, prefixes: &[String]) -> Result<()> {
    for prefix in prefixes {
        let dir = root.join(prefix);
        if fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir()) {
            remove_stale_in(&dir)?;
        }
    }
    Ok(())
}

fn remove_stale_in(dir: &Path) -> Result<()> {
    let entries = fs::read_dir(dir).with_context(|| format!("listing {}", dir.display()))?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            remove_stale_in(&path)?;
            continue;
        }
        let name = entry.file_name();
        let pid = name
            .to_str()
            .and_then(|name| name.strip_prefix(".tc-"))
            .and_then(|rest| rest.split('-').next());
        if kind.is_file() && pid.is_some_and(owner_is_dead) {
            fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        }
    }
    Ok(())
}

/// Renames each hidden file to its destination. On a failure the remaining hidden files are
/// removed, and the error names the paths already written.
fn rename_all(moved: &[(PathBuf, PathBuf)], paths: &[String]) -> Result<()> {
    for (index, (hidden, dest)) in moved.iter().enumerate() {
        if let Err(err) = fs::rename(hidden, dest) {
            for (left, _) in moved.iter().skip(index) {
                let _ = fs::remove_file(left);
            }
            let written = paths.iter().take(index).cloned().collect::<Vec<_>>();
            bail!(
                "writing {}: {err}; already written: [{}]",
                dest.display(),
                written.join(", ")
            );
        }
    }
    Ok(())
}

/// Fails if a directory on the way to `root/path` exists but is not a real directory, or if the
/// destination exists but is not a regular file. Missing directories are fine.
pub(crate) fn check_destination(root: &Path, path: &str) -> Result<()> {
    let mut at = root.to_path_buf();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        at.push(part);
        let last = parts.peek().is_none();
        let meta = match fs::symlink_metadata(&at) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err).with_context(|| format!("checking {}", at.display())),
        };
        match (last, meta.is_file(), meta.is_dir()) {
            (true, true, _) | (false, _, true) => {}
            (true, ..) => bail!("{} exists and is not a regular file", at.display()),
            (false, ..) => bail!("{} exists and is not a directory", at.display()),
        }
    }
    Ok(())
}

/// Creates the missing directories of `root/path` without following symlinks, recording them in
/// `created`, and returns the destination.
pub(crate) fn create_parents(
    root: &Path,
    path: &str,
    created: &mut Vec<PathBuf>,
) -> Result<PathBuf> {
    let mut at = root.to_path_buf();
    let (dirs, name) = path.rsplit_once('/').unwrap_or(("", path));
    for part in dirs.split('/').filter(|part| !part.is_empty()) {
        at.push(part);
        match fs::create_dir(&at) {
            Ok(()) => created.push(at.clone()),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err).with_context(|| format!("creating {}", at.display())),
        }
        let meta = fs::symlink_metadata(&at)?;
        ensure!(meta.is_dir(), "{} is not a directory", at.display());
    }
    Ok(at.join(name))
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use tempfile::TempDir;

    use super::*;

    /// Stages `files` under a fresh root, after `setup` has prepared it, and commits them.
    fn commit(
        files: &[(&str, &[u8])],
        setup: impl FnOnce(&Path),
    ) -> (TempDir, Result<Vec<String>>) {
        let root = TempDir::new().unwrap();
        setup(root.path());
        let mut outputs = Outputs::create(root.path()).unwrap();
        for (path, bytes) in files {
            outputs.file(path).unwrap().write_all(bytes).unwrap();
        }
        let result = outputs.commit();
        (root, result)
    }

    #[test]
    fn commit_replaces_an_existing_file_and_removes_the_staging_directory() {
        let (root, result) = commit(&[("a/b", b"new")], |root| {
            fs::create_dir(root.join("a")).unwrap();
            fs::write(root.join("a/b"), "old").unwrap();
        });
        assert_eq!(result.unwrap(), ["a/b"]);
        assert_eq!(fs::read(root.path().join("a/b")).unwrap(), b"new");
        let staged = fs::read_dir(root.path().join(".cache/staged")).unwrap();
        assert_eq!(staged.count(), 0);
    }

    /// The first file is valid, so nothing may move before every destination is checked.
    #[test]
    fn commit_refuses_symlinks_and_non_files_and_moves_nothing() {
        fn linked_dir(root: &Path) {
            fs::create_dir(root.join("real")).unwrap();
            symlink(root.join("real"), root.join("link")).unwrap();
        }
        type Setup = fn(&Path);
        let rows: [(&str, Setup, &str); 4] = [
            ("link/x", linked_dir, "link exists and is not a directory"),
            ("link", linked_dir, "link exists and is not a regular file"),
            ("real", linked_dir, "real exists and is not a regular file"),
            (
                "file/x",
                |root| fs::write(root.join("file"), "").unwrap(),
                "file exists and is not a directory",
            ),
        ];
        for (path, setup, expected) in rows {
            let (root, result) = commit(&[("first", b"1"), (path, b"2")], setup);
            let err = format!("{:#}", result.unwrap_err());
            assert!(err.contains(expected), "{path}: {err}");
            assert!(!root.path().join("first").exists(), "{path}");
            assert!(!root.path().join("real/x").exists(), "{path}");
        }
    }

    /// A move that fails half-way through (here EACCES) leaves the root as it was, including
    /// the directory created for the first file.
    #[test]
    fn commit_failing_on_a_read_only_directory_changes_nothing() {
        let (root, result) = commit(&[("new/a.txt", b"1"), ("ro/b.txt", b"2")], |root| {
            fs::create_dir(root.join("ro")).unwrap();
            fs::set_permissions(root.join("ro"), fs::Permissions::from_mode(0o555)).unwrap();
        });
        let err = format!("{:#}", result.unwrap_err());
        assert!(err.contains("moving ro/b.txt"), "{err}");
        let mut left: Vec<_> = fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, [".cache", "ro"]);
        assert_eq!(fs::read_dir(root.path().join("ro")).unwrap().count(), 0);
        let staged = fs::read_dir(root.path().join(".cache/staged")).unwrap();
        assert_eq!(staged.count(), 0);
    }

    #[test]
    fn remove_stale_removes_hidden_files_of_dead_processes_only() {
        let root = TempDir::new().unwrap();
        let prefix = root.path().join("p");
        fs::create_dir_all(prefix.join("d")).unwrap();
        let dead = i32::MAX;
        let alive = std::process::id();
        let names = [
            format!(".tc-{dead}-0"),
            format!("d/.tc-{dead}-1"),
            format!(".tc-{alive}-0"),
            "a.txt".to_owned(),
        ];
        for name in &names {
            fs::write(prefix.join(name), "").unwrap();
        }
        symlink(prefix.join("a.txt"), prefix.join(format!(".tc-{dead}-2"))).unwrap();
        remove_stale(root.path(), &["p".to_owned(), "missing".to_owned()]).unwrap();
        let exists = |name: &str| fs::symlink_metadata(prefix.join(name)).is_ok();
        assert!(!exists(&names[0]) && !exists(&names[1]));
        assert!(exists(&names[2]) && exists(&names[3]));
        assert!(exists(&format!(".tc-{dead}-2")));
    }
}
