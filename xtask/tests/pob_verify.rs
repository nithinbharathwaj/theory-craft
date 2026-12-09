//! `pob::verify` and `pob::fresh_partial` on a temporary git repository shaped like a PoB checkout.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};
use tempfile::TempDir;
use xtask::pob::{fresh_partial, verify};

fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()?;
    ensure!(output.status.success(), "git {args:?}: {output:?}");
    Ok(String::from_utf8(output.stdout)?)
}

/// A committed checkout with every mounted path; returns it and its HEAD.
fn checkout(extra: impl FnOnce(&Path)) -> Result<(TempDir, String)> {
    let dir = TempDir::new()?;
    let root = dir.path();
    for file in [
        ".busted",
        "runtime/lua/dkjson.lua",
        "spec/a_spec.lua",
        "src/Launch.lua",
    ] {
        fs::create_dir_all(root.join(file).parent().context("no parent")?)?;
        fs::write(root.join(file), "-- data\n")?;
    }
    extra(root);
    git(root, &["init", "--quiet"])?;
    git(root, &["add", "-A"])?;
    git(root, &["commit", "--quiet", "-m", "pin"])?;
    let head = git(root, &["rev-parse", "HEAD"])?.trim().to_owned();
    Ok((dir, head))
}

fn error(dir: &TempDir, commit: &str) -> String {
    verify(dir.path(), commit).map_or_else(|err| format!("{err:#}"), |()| "passed".to_owned())
}

#[test]
fn clean_checkout_at_the_commit_passes() {
    let (dir, head) = checkout(|_| {}).unwrap();
    verify(dir.path(), &head).unwrap();
}

#[test]
fn wrong_head_fails() {
    let (dir, _) = checkout(|_| {}).unwrap();
    assert!(error(&dir, &"0".repeat(40)).contains("expected 0000"));
}

#[test]
fn modified_tracked_file_fails() {
    let (dir, head) = checkout(|_| {}).unwrap();
    fs::write(dir.path().join("src/Launch.lua"), "os.exit()\n").unwrap();
    assert!(error(&dir, &head).contains("src/Launch.lua"));
}

#[test]
fn untracked_and_ignored_files_fail() {
    let (dir, head) =
        checkout(|root| fs::write(root.join(".gitignore"), "*.tmp\n").unwrap()).unwrap();
    fs::write(dir.path().join("src/new.lua"), "x\n").unwrap();
    assert!(error(&dir, &head).contains("src/new.lua"));
    fs::remove_file(dir.path().join("src/new.lua")).unwrap();
    fs::write(dir.path().join("src/hidden.tmp"), "x\n").unwrap();
    assert!(error(&dir, &head).contains("src/hidden.tmp"));
}

#[test]
fn committed_symlink_in_a_mounted_path_fails() {
    let (dir, head) =
        checkout(|root| symlink("/etc/passwd", root.join("src/passwd")).unwrap()).unwrap();
    assert!(error(&dir, &head).contains("symlinks"));
}

#[test]
fn stale_partial_is_replaced_by_an_empty_directory() {
    let parent = TempDir::new().unwrap();
    let dest = parent.path().join("0ed2");
    fs::create_dir_all(dest.with_extension("partial").join("src")).unwrap();
    let partial = fresh_partial(&dest).unwrap();
    assert_eq!(fs::read_dir(&partial).unwrap().count(), 0);
    assert!(!dest.exists());
}
