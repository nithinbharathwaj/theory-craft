//! Runs `git` as data access: argv only, no shell, no checkout, output size-capped.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail, ensure};
use tc_judge::driver::excerpt;

use crate::process::stdout_capped;

/// `git -C <dir>` with fsmonitor and hooks disabled, so the repository runs no code of its own,
/// with prompts off and without the variables that would point it at another repository.
pub fn command(dir: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-C",
        ])
        .arg(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES");
    command
}

/// Runs [`command`] with `args` and returns its stdout, failing if it exceeds `cap` bytes or git
/// fails. Git's stderr is discarded, since it can echo PR-controlled names.
pub fn output(repo: &Path, args: &[&str], cap: u64) -> Result<Vec<u8>> {
    let mut command = command(repo);
    command.args(args).stderr(Stdio::null());
    stdout_capped(&mut command, &format!("git {}", args.join(" ")), cap)
}

/// The commit `rev` resolves to, as 40 hex characters. `rev` is passed after
/// `--end-of-options`, so it is never read as an option.
pub fn commit(repo: &Path, rev: &str) -> Result<String> {
    let spec = format!("{rev}^{{commit}}");
    let out = output(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &spec,
        ],
        64,
    )?;
    Ok(String::from_utf8_lossy(&out).trim_end().to_owned())
}

/// Whether the work tree and index of `repo` match its HEAD: no staged, modified, deleted or
/// untracked file, and no index entry marked assume-unchanged or skip-worktree, which `status`
/// would not look at. Ignored files, such as the build's `target/`, do not count.
pub fn is_clean(repo: &Path) -> Result<bool> {
    let status = [
        "status",
        "--porcelain",
        "--untracked-files=all",
        "--ignore-submodules=none",
    ];
    if !output(repo, &status, 1 << 20)?.is_empty() {
        return Ok(false);
    }
    let entries = output(repo, &["ls-files", "-v", "-z"], 1 << 26)?;
    Ok(entries
        .split(|b| *b == 0)
        .filter(|entry| !entry.is_empty())
        .all(|entry| entry.starts_with(b"H ")))
}

/// The regular files of `commit` under `prefixes` (each a directory ending in `/`, or a file)
/// that `wanted` keeps, by path, each read whole as a blob of at most `cap` bytes, and all of
/// them at most `total` bytes. A symlink or submodule under a prefix is an error, as is a path
/// that is not UTF-8.
pub fn read_tree(
    repo: &Path,
    commit: &str,
    prefixes: &[&str],
    wanted: impl Fn(&str) -> bool,
    cap: u64,
    total: u64,
) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut args = vec![
        "ls-tree",
        "-r",
        "-z",
        "--full-tree",
        "--end-of-options",
        commit,
        "--",
    ];
    args.extend(prefixes);
    let listing = output(repo, &args, 1 << 24)?;
    let mut files = BTreeMap::new();
    let mut left = total;
    for entry in listing.split(|b| *b == 0).filter(|entry| !entry.is_empty()) {
        let entry = std::str::from_utf8(entry).context("a path that is not UTF-8")?;
        let Some((meta, path)) = entry.split_once('\t') else {
            bail!("unexpected ls-tree output");
        };
        if !prefixes
            .iter()
            .any(|p| path == *p || (p.ends_with('/') && path.starts_with(p)))
        {
            continue;
        }
        let [mode, _, oid] = meta.split(' ').collect::<Vec<_>>()[..] else {
            bail!("unexpected ls-tree output");
        };
        ensure!(
            matches!(mode, "100644" | "100755"),
            "{} is not a regular file",
            excerpt(path)
        );
        if wanted(path) {
            let blob = output(repo, &["cat-file", "blob", oid], cap.min(left))?;
            left = left.saturating_sub(u64::try_from(blob.len()).unwrap_or(u64::MAX));
            files.insert(path.to_owned(), blob);
        }
    }
    Ok(files)
}

/// Git fixtures for tests: scratch directories and repositories with fixed identities. Built for
/// this crate's tests and, through the `test-support` feature, for xtask's.
#[cfg(any(test, feature = "test-support"))]
#[allow(
    clippy::unwrap_used,
    reason = "a fixture that cannot be set up stops the test that asked for it"
)]
pub mod tests {
    use std::path::PathBuf;
    use std::process::Command;

    use super::*;

    /// A fresh directory under the system temp dir, removed when dropped, even on a panic.
    pub struct Scratch(PathBuf);

    impl Scratch {
        /// The directory.
        #[must_use]
        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A fresh [`Scratch`] named after `name` and this process.
    pub fn scratch(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("xtask-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    /// Runs git in `repo` with a fixed identity and no user or system configuration.
    pub fn git(repo: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
    }

    /// A new repository at `scratch(name)` with one commit holding `files`.
    pub fn repo(name: &str, files: &[(&str, &str)]) -> (Scratch, String) {
        let dir = scratch(name);
        git(dir.path(), &["init", "-q", "-b", "main"]);
        let sha = commit_files(dir.path(), files);
        (dir, sha)
    }

    /// Writes `files` and commits them, returning the new commit.
    pub fn commit_files(repo: &Path, files: &[(&str, &str)]) -> String {
        for (path, text) in files {
            let path = repo.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-q", "--allow-empty", "-m", "c"]);
        git(repo, &["rev-parse", "HEAD"])
    }

    #[test]
    fn commit_resolves_revisions_and_rejects_others() {
        let (dir, sha) = repo("git-commit", &[("a.txt", "a")]);
        let dir = dir.path();
        assert_eq!(commit(dir, "HEAD").unwrap(), sha);
        assert_eq!(commit(dir, &sha).unwrap(), sha);
        assert!(commit(dir, "--output=x").is_err());
        assert!(commit(dir, &"0".repeat(40)).is_err());
    }

    #[test]
    fn output_runs_no_fsmonitor_or_hook_the_repository_configures() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, _) = repo("git-hardened", &[("a.txt", "a")]);
        let dir = dir.path();
        let marker = dir.join("ran");
        let hook = dir.join("hook.sh");
        let script = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
        std::fs::write(&hook, script).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        let hook = hook.to_str().unwrap();
        git(dir, &["config", "core.fsmonitor", hook]);
        std::fs::create_dir_all(dir.join(".git/hooks")).unwrap();
        std::fs::copy(hook, dir.join(".git/hooks/post-index-change")).unwrap();
        output(dir, &["status", "--porcelain"], 1 << 16).unwrap();
        assert!(!marker.exists());
        git(dir, &["status", "--porcelain"]);
        assert!(marker.exists(), "the hook is live without the hardening");
    }

    #[test]
    fn is_clean_counts_changed_and_untracked_files_but_not_ignored_ones() {
        let (dir, _) = repo("git-clean", &[("a.txt", "a"), (".gitignore", "target/\n")]);
        let dir = dir.path();
        std::fs::create_dir(dir.join("target")).unwrap();
        std::fs::write(dir.join("target/out"), "built").unwrap();
        assert!(is_clean(dir).unwrap());
        std::fs::write(dir.join("a.txt"), "b").unwrap();
        assert!(!is_clean(dir).unwrap());
        git(dir, &["checkout", "--", "a.txt"]);
        std::fs::write(dir.join("new.rs"), "").unwrap();
        assert!(!is_clean(dir).unwrap());
        std::fs::remove_file(dir.join("new.rs")).unwrap();
        for hide in ["--assume-unchanged", "--skip-worktree"] {
            git(dir, &["update-index", hide, "a.txt"]);
            std::fs::write(dir.join("a.txt"), "hidden").unwrap();
            assert!(!is_clean(dir).unwrap(), "{hide}");
            git(
                dir,
                &["update-index", &hide.replacen("--", "--no-", 1), "a.txt"],
            );
            git(dir, &["checkout", "--", "a.txt"]);
        }
        assert!(is_clean(dir).unwrap());
        git(dir, &["rm", "-q", "--cached", "a.txt"]);
        assert!(!is_clean(dir).unwrap());
        assert!(is_clean(&dir.join("no-such-repo")).is_err());
    }

    #[test]
    fn read_tree_reads_the_wanted_files_under_the_prefixes_only() {
        let files = [
            ("d/a.txt", "a"),
            ("d/sub/b.txt", "b"),
            ("d/skip", "s"),
            ("e.txt", "e"),
        ];
        let (dir, sha) = repo("git-tree", &files);
        let dir = dir.path();
        let read = read_tree(dir, &sha, &["d/", "e.txt"], |p| p != "d/skip", 8, 64).unwrap();
        let read: Vec<(&str, &[u8])> = read.iter().map(|(p, b)| (p.as_str(), &b[..])).collect();
        assert_eq!(
            read,
            [
                ("d/a.txt", &b"a"[..]),
                ("d/sub/b.txt", b"b"),
                ("e.txt", b"e")
            ]
        );
        assert!(read_tree(dir, &sha, &["d/"], |_| true, 0, 64).is_err());
        assert!(read_tree(dir, &sha, &["d/", "e.txt"], |_| true, 8, 2).is_err());
        std::os::unix::fs::symlink("a.txt", dir.join("d/link")).unwrap();
        let linked = commit_files(dir, &[]);
        let err = read_tree(dir, &linked, &["d/"], |_| true, 8, 64).unwrap_err();
        assert!(err.to_string().contains("not a regular file"), "{err}");
    }

    #[test]
    fn output_over_the_cap_is_an_error() {
        let (dir, _) = repo("git-cap", &[("a.txt", "a")]);
        let dir = dir.path();
        let full = output(dir, &["show", "HEAD:a.txt"], 1).unwrap();
        assert_eq!(full, b"a");
        assert!(output(dir, &["cat-file", "-p", "HEAD"], 8).is_err());
        assert!(output(dir, &["no-such-command"], 8).is_err());
    }
}
