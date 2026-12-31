//! `tests/crosscheck/golden/MANIFEST.json`: the pin and the sha256 of every golden file
//! (docs/design/crosscheck.md §5.4).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use super::GOLDEN_DIR;
use crate::harness::check_destination;
use crate::pob::PobLock;

pub(super) const NAME: &str = "MANIFEST.json";

/// The pin as goldens record it.
#[derive(Debug, Serialize)]
pub(super) struct Pin<'a> {
    commit: &'a str,
    image: &'a str,
    harness_version: u32,
    tree_version: &'a str,
}

impl<'a> From<&'a PobLock> for Pin<'a> {
    fn from(lock: &'a PobLock) -> Self {
        Self {
            commit: &lock.commit,
            image: lock.image_digest(),
            harness_version: lock.harness_version,
            tree_version: &lock.tree_version,
        }
    }
}

#[derive(Debug, Serialize)]
struct Manifest<'a> {
    schema: &'a str,
    pob: Pin<'a>,
    files: BTreeMap<String, String>,
}

/// Writes the manifest of the repository's goldens.
pub(super) fn write(root: &Path) -> Result<()> {
    let lock = PobLock::load(root)?;
    let dir = root.join(GOLDEN_DIR);
    let text = render(&lock, &dir)?;
    check_destination(root, &format!("{GOLDEN_DIR}/{NAME}"))?;
    let path = dir.join(NAME);
    fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
}

/// The manifest of the goldens under `dir`.
pub(super) fn render(lock: &PobLock, dir: &Path) -> Result<String> {
    let mut files = BTreeMap::new();
    collect(dir, "", &mut files)?;
    let manifest = Manifest {
        schema: "golden-manifest.v1",
        pob: Pin::from(lock),
        files,
    };
    let mut text = serde_json::to_string_pretty(&manifest)?;
    text.push('\n');
    Ok(text)
}

/// Adds the sha256 of every regular file under `dir`, keyed by `prefix` and its path below `dir`.
fn collect(dir: &Path, prefix: &str, files: &mut BTreeMap<String, String>) -> Result<()> {
    let entries = fs::read_dir(dir).with_context(|| format!("listing {}", dir.display()))?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            bail!("{} is not UTF-8", path.display());
        };
        let rel = format!("{prefix}{name}");
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            bail!("{} is a symlink", path.display());
        } else if kind.is_dir() {
            collect(&path, &format!("{rel}/"), files)?;
        } else if !kind.is_file() {
            bail!("{} is not a regular file", path.display());
        } else if rel != NAME {
            let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            files.insert(rel, crate::sha256_hex(&bytes));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::os::unix::net::UnixListener;

    use tempfile::TempDir;

    use super::*;

    fn lock() -> PobLock {
        PobLock::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap()
    }

    #[test]
    fn render_lists_every_file_but_itself_in_byte_order() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("L4/b")).unwrap();
        fs::write(dir.path().join("L4/b/golden.json"), "{}").unwrap();
        fs::write(dir.path().join("L4/B.txt"), "").unwrap();
        fs::write(dir.path().join(NAME), "old").unwrap();
        let lock = lock();
        let text = render(&lock, dir.path()).unwrap();
        let expected = format!(
            concat!(
                "{{\n",
                "  \"schema\": \"golden-manifest.v1\",\n",
                "  \"pob\": {{\n",
                "    \"commit\": \"{commit}\",\n",
                "    \"image\": \"{image}\",\n",
                "    \"harness_version\": {harness},\n",
                "    \"tree_version\": \"{tree}\"\n",
                "  }},\n",
                "  \"files\": {{\n",
                "    \"L4/B.txt\": \"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\",\n",
                "    \"L4/b/golden.json\": \"44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a\"\n",
                "  }}\n",
                "}}\n",
            ),
            commit = lock.commit,
            image = lock.image_digest(),
            harness = lock.harness_version,
            tree = lock.tree_version,
        );
        assert_eq!(text, expected);
    }

    #[test]
    fn render_rejects_a_symlink() {
        let dir = TempDir::new().unwrap();
        symlink("/etc/passwd", dir.path().join("link.json")).unwrap();
        let err = render(&lock(), dir.path()).unwrap_err();
        assert!(err.to_string().contains("is a symlink"), "{err}");
    }

    #[test]
    fn render_rejects_a_file_that_is_not_regular() {
        let dir = TempDir::new().unwrap();
        let _socket = UnixListener::bind(dir.path().join("socket.json")).unwrap();
        let err = render(&lock(), dir.path()).unwrap_err();
        assert!(err.to_string().contains("is not a regular file"), "{err}");
    }
}
