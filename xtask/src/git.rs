//! Runs `git` as data access: argv only, no shell, no checkout, output size-capped.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail, ensure};

/// Runs `git -C <repo> <args>` and returns its stdout, failing if it exceeds `cap` bytes or git
/// fails. Git's stderr is discarded, since it can echo PR-controlled names.
pub fn output(repo: &Path, args: &[&str], cap: u64) -> Result<Vec<u8>> {
    let what = || format!("git {}", args.join(" "));
    let mut child = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("starting {}", what()))?;
    let mut out = Vec::new();
    let read = child
        .stdout
        .take()
        .context("git stdout is piped")?
        .take(cap + 1)
        .read_to_end(&mut out);
    if read.is_err() || out.len() as u64 > cap {
        let _ = child.kill();
        let _ = child.wait();
        read.with_context(|| format!("reading {}", what()))?;
        bail!("{} printed more than {cap} bytes", what());
    }
    let status = child
        .wait()
        .with_context(|| format!("waiting for {}", what()))?;
    ensure!(status.success(), "{} failed: {status}", what());
    Ok(out)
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

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;
    use std::process::Command;

    use super::*;

    /// A fresh scratch directory under the system temp dir, removed first if it exists.
    pub(crate) fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Runs git in `repo` with a fixed identity and no user or system configuration.
    pub(crate) fn git(repo: &Path, args: &[&str]) -> String {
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
    pub(crate) fn repo(name: &str, files: &[(&str, &str)]) -> (PathBuf, String) {
        let dir = scratch(name);
        git(&dir, &["init", "-q", "-b", "main"]);
        let sha = commit_files(&dir, files);
        (dir, sha)
    }

    /// Writes `files` and commits them, returning the new commit.
    pub(crate) fn commit_files(repo: &Path, files: &[(&str, &str)]) -> String {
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
        assert_eq!(commit(&dir, "HEAD").unwrap(), sha);
        assert_eq!(commit(&dir, &sha).unwrap(), sha);
        assert!(commit(&dir, "--output=x").is_err());
        assert!(commit(&dir, &"0".repeat(40)).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn output_over_the_cap_is_an_error() {
        let (dir, _) = repo("git-cap", &[("a.txt", "a")]);
        let full = output(&dir, &["show", "HEAD:a.txt"], 1).unwrap();
        assert_eq!(full, b"a");
        assert!(output(&dir, &["cat-file", "-p", "HEAD"], 8).is_err());
        assert!(output(&dir, &["no-such-command"], 8).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
