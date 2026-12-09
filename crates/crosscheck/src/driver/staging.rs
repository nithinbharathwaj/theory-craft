//! Stages a plan's inputs for the candidate from a downloaded, untrusted artifact.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use super::plan::Plan;
use super::{excerpt, sha256_hex};
use crate::{Error, Mismatch};

/// The largest staged input file accepted.
pub const STAGED_FILE_CAP: u64 = 64 << 20;

/// Copies exactly the planned files from `src` into the fresh directory `dst`, verifying each
/// sha256, so nothing else in the artifact can reach the candidate. Symlinks are refused.
pub fn stage_verified(plan: &Plan, src: &Path, dst: &Path) -> Result<(), Error> {
    fs::create_dir(dst).map_err(|e| Error::io(format!("creating {}", dst.display()), e))?;
    for file in &plan.files {
        let bytes = read_regular(src, &file.path)?;
        if sha256_hex(&bytes) != file.sha256 {
            return Err(Error::Mismatch(Mismatch::StagedFileDigest(excerpt(
                &file.path,
            ))));
        }
        let to = dst.join(&file.path);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| Error::io(format!("creating {}", parent.display()), e))?;
        }
        fs::write(&to, &bytes).map_err(|e| Error::io(format!("writing {}", to.display()), e))?;
    }
    Ok(())
}

/// Reads `root/rel` if no component is a symlink and it is a regular file within the cap.
fn read_regular(root: &Path, rel: &str) -> Result<Vec<u8>, Error> {
    let mut path = root.to_path_buf();
    let mut is_file = false;
    for part in rel.split('/') {
        path.push(part);
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| Error::io(format!("reading {}", path.display()), e))?;
        if meta.file_type().is_symlink() {
            return Err(Error::invalid("staged file (symlink)", rel));
        }
        is_file = meta.is_file();
    }
    // Checked before opening, so a FIFO or device cannot block the read.
    if !is_file {
        return Err(Error::invalid("staged file (not a regular file)", rel));
    }
    let file =
        File::open(&path).map_err(|e| Error::io(format!("opening {}", path.display()), e))?;
    let mut bytes = Vec::new();
    file.take(STAGED_FILE_CAP + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::io(format!("reading {}", path.display()), e))?;
    if bytes.len() as u64 > STAGED_FILE_CAP {
        return Err(Error::TooLarge {
            what: "staged file",
            len: STAGED_FILE_CAP + 1,
            cap: STAGED_FILE_CAP,
        });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::plan::tests::plan;

    #[test]
    fn staging_copies_only_verified_planned_files() {
        let tmp = std::env::temp_dir().join(format!("tc-staging-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let (src, dst) = (tmp.join("src"), tmp.join("dst"));
        fs::create_dir_all(src.join("in")).unwrap();
        fs::write(src.join("in/x.json"), b"{}").unwrap();
        fs::write(src.join("planted.json"), b"x").unwrap();
        stage_verified(&plan(), &src, &dst).unwrap();
        assert_eq!(fs::read(dst.join("in/x.json")).unwrap(), b"{}");
        assert!(!dst.join("planted.json").exists());

        let fresh = |name: &str| stage_verified(&plan(), &src, &tmp.join(name)).unwrap_err();
        assert!(matches!(
            stage_verified(&plan(), &src, &dst),
            Err(Error::Io { .. })
        ));
        fs::write(src.join("in/x.json"), b"{ }").unwrap();
        assert!(matches!(
            fresh("d1"),
            Error::Mismatch(Mismatch::StagedFileDigest(_))
        ));
        fs::remove_file(src.join("in/x.json")).unwrap();
        std::os::unix::fs::symlink(src.join("planted.json"), src.join("in/x.json")).unwrap();
        assert!(matches!(fresh("d2"), Error::Invalid { .. }));
        fs::remove_file(src.join("in/x.json")).unwrap();
        fs::create_dir(src.join("in/x.json")).unwrap();
        assert!(matches!(fresh("d3"), Error::Invalid { .. }));
        fs::remove_dir(src.join("in/x.json")).unwrap();
        let fifo = std::process::Command::new("mkfifo")
            .arg(src.join("in/x.json"))
            .status();
        assert!(fifo.unwrap().success());
        assert!(
            matches!(fresh("d4"), Error::Invalid { .. }),
            "a FIFO must not be opened"
        );
        fs::remove_file(src.join("in/x.json")).unwrap();
        assert!(matches!(fresh("d5"), Error::Io { .. }));
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn oversized_staged_files_are_rejected() {
        let tmp = std::env::temp_dir().join(format!("tc-staging-big-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("in")).unwrap();
        let big = File::create(tmp.join("in/x.json")).unwrap();
        big.set_len(STAGED_FILE_CAP + 10).unwrap();
        let err = read_regular(&tmp, "in/x.json").unwrap_err();
        assert!(matches!(
            err,
            Error::TooLarge {
                what: "staged file",
                ..
            }
        ));
        fs::remove_dir_all(&tmp).unwrap();
    }
}
