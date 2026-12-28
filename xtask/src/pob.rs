//! The PoB pin (`harness/pob.lock.toml`) and `cargo xtask pob fetch`, which makes a partial,
//! sparse clone of the pinned commit into `.cache/pob/<commit>` (docs/design/crosscheck.md §2).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

const LOCK: &str = "harness/pob.lock.toml";

/// What the harness needs from a PoB checkout. Images are excluded; PoB source is data only.
const SPARSE_PATTERNS: &[&str] = &[
    "/.busted",
    "/spec/",
    "/src/",
    "!/src/**/*.png",
    "!/src/**/*.jpg",
    "!/src/**/*.dds.zst",
    "/runtime/lua/",
];

/// `harness/pob.lock.toml` (schema `pob-lock.v1`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PobLock {
    schema: String,
    /// Upstream repository URL.
    pub repo: String,
    /// Pinned commit, 40 lowercase hex digits.
    pub commit: String,
    /// Harness image, pinned by digest.
    pub image: String,
    /// Version of the harness scripts' output contract.
    pub harness_version: u32,
    /// The PoB tree version the engine targets.
    pub tree_version: String,
}

impl PobLock {
    /// Reads and validates the lock file of the repository at `root`.
    pub fn load(root: &Path) -> Result<Self> {
        let text =
            fs::read_to_string(root.join(LOCK)).with_context(|| format!("reading {LOCK}"))?;
        Self::parse(&text).with_context(|| format!("parsing {LOCK}"))
    }

    fn parse(text: &str) -> Result<Self> {
        let lock: Self = toml::from_str(text)?;
        ensure!(
            lock.schema == "pob-lock.v1",
            "unknown schema {:?}",
            lock.schema
        );
        ensure!(
            lock.repo.starts_with("https://"),
            "repo must be an https URL"
        );
        ensure!(
            is_hex(&lock.commit, 40),
            "commit must be 40 lowercase hex digits"
        );
        let digest = lock.image.split_once("@sha256:").map(|(_, digest)| digest);
        ensure!(
            digest.is_some_and(|digest| is_hex(digest, 64)),
            "image must be pinned by @sha256 digest"
        );
        Ok(lock)
    }

    /// The image digest alone, `sha256:<hex>`.
    pub fn image_digest(&self) -> &str {
        self.image
            .split_once('@')
            .map_or(self.image.as_str(), |(_, digest)| digest)
    }

    /// The checkout directory of the pinned commit.
    pub fn checkout(&self, root: &Path) -> PathBuf {
        root.join(".cache/pob").join(&self.commit)
    }
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The checkout paths the harness mounts into the container.
const MOUNTED: &[&str] = &[".busted", "runtime/lua", "spec", "src"];

/// Fetches the pinned commit unless a verified checkout already exists.
pub fn fetch(root: &Path) -> Result<()> {
    let lock = PobLock::load(root)?;
    let dest = lock.checkout(root);
    if dest.exists() {
        verify(&dest, &lock.commit)?;
        println!("pob fetch: {} already present and verified", dest.display());
        return Ok(());
    }
    let partial = fresh_partial(&dest)?;
    git(&partial, &["init", "--quiet"])?;
    git(&partial, &["remote", "add", "origin", &lock.repo])?;
    let mut sparse = vec!["sparse-checkout", "set", "--no-cone"];
    sparse.extend_from_slice(SPARSE_PATTERNS);
    git(&partial, &sparse)?;
    let commit = lock.commit.as_str();
    git(
        &partial,
        &["fetch", "--depth=1", "--filter=blob:none", "origin", commit],
    )?;
    git(&partial, &["checkout", "--quiet", "--detach", commit])?;
    verify(&partial, commit)?;
    fs::rename(&partial, &dest).with_context(|| format!("moving into {}", dest.display()))?;
    println!("pob fetch: {commit} at {}", dest.display());
    Ok(())
}

/// Creates an empty `<dest>.partial`, removing one left by an interrupted fetch.
pub fn fresh_partial(dest: &Path) -> Result<PathBuf> {
    let partial = dest.with_extension("partial");
    if partial.exists() {
        fs::remove_dir_all(&partial)
            .with_context(|| format!("removing stale {}", partial.display()))?;
    }
    fs::create_dir_all(&partial).with_context(|| format!("creating {}", partial.display()))?;
    Ok(partial)
}

/// Fails unless the checkout at `dir` is exactly `commit`: HEAD matches, no tracked, untracked or
/// ignored file differs, and no mounted path contains a symlink.
pub fn verify(dir: &Path, commit: &str) -> Result<()> {
    let head = git(dir, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    let head = head.trim();
    ensure!(
        head == commit,
        "{} is at {head}, expected {commit}",
        dir.display()
    );
    let status = git(
        dir,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignored",
        ],
    )?;
    ensure!(
        status.is_empty(),
        "{} differs from {commit}:\n{status}",
        dir.display()
    );
    let mut ls_tree = vec!["ls-tree", "-r", "-t", "HEAD", "--"];
    ls_tree.extend_from_slice(MOUNTED);
    let listing = git(dir, &ls_tree)?;
    let links: Vec<&str> = listing
        .lines()
        .filter(|line| line.starts_with("120000 "))
        .collect();
    ensure!(
        links.is_empty(),
        "{} has symlinks in mounted paths: {links:?}",
        dir.display()
    );
    Ok(())
}

/// Runs git in `dir`, hardened by [`crate::git::command`].
fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let output = crate::git::command(dir)
        .args(args)
        .output()
        .context("running git")?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(String::from_utf8(output.stdout)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn committed() -> String {
        fs::read_to_string(root().join(LOCK)).unwrap()
    }

    #[test]
    fn committed_lock_is_valid_and_names_the_committed_data() {
        let text = committed();
        let lock = PobLock::parse(&text).unwrap();
        let name = tc_data::locked_data_dir(&text).unwrap();
        assert_eq!(tc_data::data_dir_name(&lock.commit), Some(name.clone()));
        assert!(
            root()
                .join("data")
                .join(name)
                .join("manifest.json")
                .is_file()
        );
    }

    #[test]
    fn rejects_unpinned_image_and_short_commit() {
        let tag = committed().replace("@sha256:", ":latest@sha:");
        assert!(PobLock::parse(&tag).is_err());
        let commit = PobLock::parse(&committed()).unwrap().commit;
        let short = committed().replace(&commit, "0ed218c5");
        assert!(PobLock::parse(&short).is_err());
    }
}
