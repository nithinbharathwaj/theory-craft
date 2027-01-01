//! `cargo xtask assets [--pob <checkout>] [--check]`: builds the asset package
//! `theory-craft-assets-pob-<sha8>-<sha12>.tar.zst` into `target/assets/`, where `<sha8>` is the
//! pin's commit and `<sha12>` the archive's own sha256 (`docs/design/ui/asset-package.md`).
//!
//! The inputs are read with git at the data pin (`harness/pob.lock.toml`), so only the pinned
//! commit's bytes go in, whatever the checkout's working tree holds. The default checkout is the
//! one `cargo xtask pob fetch` makes; its partial clone fetches the image blobs on first read.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use tc_datagen::assets::{Pin, Sources, archive, build};

use crate::pob::PobLock;
use crate::sha256_hex;

const OUT: &str = "target/assets";
const GITHUB: &str = "https://github.com/";

/// The package's directory, `pob-<sha8>-<sha12>`: the pinned commit's first 8 hex digits and the
/// archive sha256's first 12, so a package with other bytes at the same pin has another name.
pub fn package_dir(commit: &str, archive_sha256: &str) -> String {
    let sha8 = commit.get(..8).unwrap_or(commit);
    let sha12 = archive_sha256.get(..12).unwrap_or(archive_sha256);
    format!("pob-{sha8}-{sha12}")
}

/// The package's archive name, `theory-craft-assets-<package_dir>.tar.zst`.
pub fn archive_name(commit: &str, archive_sha256: &str) -> String {
    format!(
        "theory-craft-assets-{}.tar.zst",
        package_dir(commit, archive_sha256)
    )
}

/// Runs `cargo xtask assets`, or with `--check` fails unless the built archive is exactly what
/// the inputs give.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let (pob, check) = parse_args(args)?;
    let lock = PobLock::load(root)?;
    let checkout = pob.unwrap_or_else(|| lock.checkout(root));
    let (bytes, count) = package(&lock, &checkout)?;
    let sha = sha256_hex(&bytes);
    let name = archive_name(&lock.commit, &sha);
    let path = root.join(OUT).join(&name);
    if check {
        let built = fs::read(&path).with_context(|| {
            format!(
                "reading {}: the inputs give this package, and no build wrote it",
                path.display()
            )
        })?;
        let was = sha256_hex(&built);
        ensure!(was == sha, "{name} has sha256 {was}; the inputs give {sha}");
    } else {
        fs::create_dir_all(root.join(OUT)).context("creating the output directory")?;
        fs::write(&path, &bytes).with_context(|| format!("writing {}", path.display()))?;
    }
    let verb = if check { "matches" } else { "written" };
    println!("{sha}  {OUT}/{name}");
    println!("assets: {count} files, {} bytes, {verb}", bytes.len());
    Ok(())
}

fn parse_args(args: &[&str]) -> Result<(Option<PathBuf>, bool)> {
    let (mut pob, mut check) = (None, false);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match *arg {
            "--check" => check = true,
            "--pob" => pob = Some(PathBuf::from(rest.next().context("--pob needs a path")?)),
            _ => bail!("usage: cargo xtask assets [--pob <checkout>] [--check]"),
        }
    }
    Ok((pob, check))
}

/// The archive's bytes, and how many files it holds.
fn package(lock: &PobLock, checkout: &Path) -> Result<(Vec<u8>, usize)> {
    let repo = lock
        .repo
        .strip_prefix(GITHUB)
        .context("the PoB repository is not on GitHub")?;
    let pin = Pin {
        repo: repo.trim_end_matches(".git").to_owned(),
        commit: lock.commit.clone(),
        tree_version: lock.tree_version.clone(),
    };
    let files = package_files(&pin, checkout)?;
    Ok((archive(&files)?, files.len()))
}

/// The package's files built from `checkout` at `pin`.
fn package_files(pin: &Pin, checkout: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let pob = Pob {
        dir: checkout,
        commit: &pin.commit,
    };
    let tree_lua = format!("src/TreeData/{}/tree.lua", pin.tree_version);
    let skill_assets = "src/Data/Skills/SkillAssets.lua";
    let sources = Sources::new(
        &pin.tree_version,
        &pob.text(&tree_lua)?,
        &pob.text(skill_assets)?,
        &pob.list("src/Assets/")?,
    )?;
    let inputs = sources
        .inputs()
        .into_iter()
        .map(|path| Ok((path.clone(), pob.read(&path)?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    Ok(build(pin, &sources, &inputs)?)
}

/// A Path of Building checkout read at one commit.
struct Pob<'a> {
    dir: &'a Path,
    commit: &'a str,
}

impl Pob<'_> {
    fn git(&self, args: &[&str]) -> Result<Vec<u8>> {
        let output = crate::git::command(self.dir)
            .args(args)
            .output()
            .context("running git")?;
        ensure!(
            output.status.success(),
            "git {} in {} failed: {}",
            args.join(" "),
            self.dir.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(output.stdout)
    }

    /// The bytes of `path` at the commit.
    fn read(&self, path: &str) -> Result<Vec<u8>> {
        self.git(&["cat-file", "blob", &format!("{}:{path}", self.commit)])
            .with_context(|| format!("reading {path} at {}", self.commit))
    }

    fn text(&self, path: &str) -> Result<String> {
        String::from_utf8(self.read(path)?).with_context(|| format!("{path} is not UTF-8"))
    }

    /// The file names in the directory `dir` (ending in `/`) at the commit.
    fn list(&self, dir: &str) -> Result<Vec<String>> {
        let listing = self.git(&["ls-tree", "--name-only", self.commit, dir])?;
        let listing = String::from_utf8(listing).context("a file name is not UTF-8")?;
        Ok(listing
            .lines()
            .filter_map(|line| line.strip_prefix(dir))
            .map(str::to_owned)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    #[test]
    fn pob_reads_files_and_lists_a_directory_at_the_commit_only() {
        let repo = tempfile::tempdir().unwrap();
        let dir = repo.path();
        git(dir, &["init", "--quiet"]);
        fs::create_dir_all(dir.join("src/Assets/sub")).unwrap();
        fs::write(dir.join("src/Assets/a.png"), b"one").unwrap();
        fs::write(dir.join("src/Assets/sub/b.png"), b"two").unwrap();
        git(dir, &["add", "."]);
        git(dir, &["commit", "--quiet", "-m", "c"]);
        let head = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(dir)
            .output()
            .unwrap();
        let commit = String::from_utf8(head.stdout).unwrap().trim().to_owned();
        fs::write(dir.join("src/Assets/a.png"), b"changed").unwrap();
        let pob = Pob {
            dir,
            commit: &commit,
        };
        assert_eq!(pob.read("src/Assets/a.png").unwrap(), b"one");
        assert_eq!(pob.list("src/Assets/").unwrap(), ["a.png", "sub"]);
        let err = pob.read("src/Assets/missing.png").unwrap_err();
        assert!(
            format!("{err:#}").contains("reading src/Assets/missing.png"),
            "{err:#}"
        );
    }

    fn committed_asset_lock() -> serde_json::Value {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = fs::read(root.join("apps/web/assets.lock.json")).unwrap();
        serde_json::from_slice(&text).unwrap()
    }

    tc_crosscheck::at_pin!(committed_asset_lock_names_the_data_pin);
    fn committed_asset_lock_names_the_data_pin() {
        let pob = PobLock::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap();
        let lock = committed_asset_lock();
        let named = (
            lock["pob"]["commit"].as_str(),
            lock["pob"]["treeVersion"].as_str(),
        );
        assert_eq!(
            named,
            (Some(pob.commit.as_str()), Some(pob.tree_version.as_str()))
        );
    }

    #[test]
    fn committed_asset_lock_pins_the_archive_of_its_commit() {
        let lock = committed_asset_lock();
        let commit = lock["pob"]["commit"].as_str().unwrap();
        let files = lock["files"].as_array().unwrap();
        assert_eq!(files.len(), 1);
        let sha256 = files[0]["sha256"].as_str().unwrap();
        let name = archive_name(commit, sha256);
        assert_eq!(files[0]["path"], name.as_str());
        let tag = format!("assets-{}", package_dir(commit, sha256));
        let release = format!("/releases/download/{tag}/{name}");
        assert!(files[0]["url"].as_str().unwrap().ends_with(&release));
    }

    #[test]
    #[ignore = "needs a Path of Building checkout holding 60e8e7c4 in TC_POB_CHECKOUT"]
    fn package_files_reads_the_texture_array_tree_of_release_0_28_1() {
        let checkout = PathBuf::from(std::env::var("TC_POB_CHECKOUT").unwrap());
        let pin = Pin {
            repo: "PathOfBuildingCommunity/PathOfBuilding-PoE2".to_owned(),
            commit: "60e8e7c4b761f12421c6b883e17cf6fa7a94ab65".to_owned(),
            tree_version: "1_0".to_owned(),
        };
        let files = package_files(&pin, &checkout).unwrap();
        let manifest: serde_json::Value =
            serde_json::from_slice(&files["assets-manifest.json"]).unwrap();
        let atlases = manifest["atlases"].as_object().unwrap();
        let sprite = |name: &str| {
            atlases
                .values()
                .find_map(|atlas| atlas["sprites"].get(name))
                .unwrap_or_else(|| panic!("no sprite {name}"))
        };
        assert_eq!(sprite("ClassesWitch")["w"], 1500);
        assert_eq!(sprite("BGTree")["w"], 3999);
        assert_eq!(sprite("AscendancyMiddle")["h"], 90);
        let pattern = "Art/2DArt/UIImages/InGame/PassiveMastery/MasteryBackgroundGraphic/MasteryAttackPattern";
        let mastery = &atlases["tree/mastery-active-effect_784_776_BC7-1"]["sprites"][pattern];
        assert_eq!(
            mastery,
            &serde_json::json!({"x": 0, "y": 776, "w": 774, "h": 766})
        );
        assert!(atlases.contains_key("tree/skills_128_128_BC1"));
        for keystone in ["EternalYouth", "GlancingBlows", "MiracleMaker"] {
            let name = format!("Art/2DArt/SkillIcons/passives/{keystone}.dds");
            let holders: Vec<&String> = atlases
                .iter()
                .filter(|(_, atlas)| atlas["sprites"].get(&name).is_some())
                .map(|(key, _)| key)
                .collect();
            assert_eq!(
                holders,
                ["tree/legion_128_128_BC1", "tree/skills_128_128_BC1"]
            );
        }
        assert!(
            !atlases
                .keys()
                .any(|key| key.starts_with("tree/skills-disabled_"))
        );
        for (_, atlas) in atlases.iter().filter(|(key, _)| key.starts_with("tree/")) {
            let side = |key: &str| atlas[key].as_u64().unwrap();
            assert!(side("width") <= 4096 && side("height") <= 4096, "{atlas}");
        }
        assert!(
            manifest["sources"]
                .get("src/TreeData/1_0/skills.webp")
                .is_none()
        );
    }

    #[test]
    fn parse_args_takes_a_checkout_and_check() {
        assert_eq!(parse_args(&[]).unwrap(), (None, false));
        let (pob, check) = parse_args(&["--pob", "/x", "--check"]).unwrap();
        assert_eq!((pob, check), (Some(PathBuf::from("/x")), true));
        assert!(parse_args(&["--pob"]).is_err());
        assert!(parse_args(&["--other"]).is_err());
        let name = archive_name(&"8".repeat(40), &"a".repeat(64));
        assert_eq!(
            name,
            "theory-craft-assets-pob-88888888-aaaaaaaaaaaa.tar.zst"
        );
    }
}
