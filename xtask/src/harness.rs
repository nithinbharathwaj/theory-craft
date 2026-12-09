//! `cargo xtask harness run`: runs allowlisted PoB scripts in the pinned, hardened
//! container (docs/design/crosscheck.md §2). Running it needs Docker and `cargo xtask pob fetch`.

mod argv;
mod container;
pub mod scripts;
mod staging;

use std::fs;
use std::io::{self, IsTerminal, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};

use crate::pob::{self, PobLock};
use argv::{Invocation, Mounts, create_argv, volumes};
use container::{BATCH_CAPS, BATCH_TIMEOUT, Container, IN_CONTAINER_GRACE};
use scripts::{Allowlist, Arg, Kind};
use staging::StagedInput;

/// Runs `script` from `harness/scripts.toml` with validated `args`.
pub fn run(root: &Path, script: &str, args: &[&str]) -> Result<()> {
    let root = &root
        .canonicalize()
        .context("resolving the repository root")?;
    let path = root.join("harness/scripts.toml");
    let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let allowlist = Allowlist::parse(&text)?;
    let (entry, args) = allowlist.resolve(script, args)?;
    ensure!(
        entry.kind == Kind::Batch,
        "live scripts are not supported yet"
    );
    let args = args
        .into_iter()
        .map(|arg| match arg {
            Arg::Value(value) => Ok(value),
            Arg::Input(path) => bail!("{}: path arguments are not staged yet", path.display()),
        })
        .collect::<Result<Vec<_>>>()?;
    container::install_signal_handler()?;
    let staged = StagedInput::create(root)?;
    let invocation = Invocation::Script {
        kind: entry.kind,
        name: script,
        args: &args,
    };
    let timeout = BATCH_TIMEOUT;
    let container = prepare(root, &staged, &invocation, timeout + IN_CONTAINER_GRACE)?;
    let (status, stdout) = container.run_to_end(timeout, BATCH_CAPS)?;
    let mut out = io::stdout();
    if out.is_terminal() {
        out.write_all(printable(&stdout).as_bytes())?;
    } else {
        out.write_all(&stdout)?;
    }
    ensure!(status.success(), "{script} exited with {status}");
    Ok(())
}

/// Verifies the checkout and mounts, then creates the container for `invocation`, which kills
/// itself after `limit`. Docker is first called after every check has passed.
fn prepare(
    root: &Path,
    staged: &StagedInput,
    invocation: &Invocation,
    limit: Duration,
) -> Result<Container> {
    let lock = PobLock::load(root)?;
    let checkout = lock.checkout(root);
    ensure!(
        checkout.is_dir(),
        "{} is missing; run `cargo xtask pob fetch`",
        checkout.display()
    );
    pob::verify(&checkout, &lock.commit)?;
    let mounts = Mounts {
        pob: utf8(&checkout)?,
        harness_lua: utf8(&root.join("harness/lua"))?,
        staged_in: utf8(staged.path())?,
    };
    for (host, _) in volumes(&mounts) {
        check_mount(Path::new(&host))?;
    }
    let name = unique_name("tc-harness");
    let owner = std::process::id();
    let argv = create_argv(&lock.image, &name, owner, &mounts, invocation, limit)?;
    container::ensure_image(&lock.image)?;
    Container::create(name, &argv, invocation.interactive())
}

fn unique_name(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{prefix}-{}-{nanos}", std::process::id())
}

/// Batch stdout for a terminal: control characters other than newline and tab are dropped.
fn printable(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

fn utf8(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_owned)
        .with_context(|| format!("{} is not UTF-8", path.display()))
}

/// A mount source must not be or pass through a symlink, and must be world-readable.
fn check_mount(host: &Path) -> Result<()> {
    let resolved = host
        .canonicalize()
        .with_context(|| format!("resolving mount source {}", host.display()))?;
    ensure!(
        resolved == host,
        "mount source {} resolves to {}; symlinks are refused",
        host.display(),
        resolved.display()
    );
    check_world_readable(host)
}

/// The container runs as 65534:65534, so every mounted file must be world-readable and every
/// directory world-searchable.
fn check_world_readable(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path).with_context(|| format!("reading {}", path.display()))?;
    let need = if meta.is_dir() { 0o005 } else { 0o004 };
    if !meta.is_symlink() && meta.permissions().mode() & need != need {
        bail!(
            "{} is not world-readable; the container user (65534) cannot read it. \
             Fix with `chmod -R o+rX` on the mount source",
            path.display()
        );
    }
    if meta.is_dir() {
        let entries = fs::read_dir(path).with_context(|| format!("listing {}", path.display()))?;
        for entry in entries {
            check_world_readable(&entry?.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn printable_drops_control_characters_but_newline_and_tab() {
        let raw = "a\u{1b}[31mb\u{9b}c\r\n\td\u{7}".as_bytes();
        assert_eq!(printable(raw), "a[31mbc\n\td");
    }

    #[test]
    fn world_readable_check_names_the_unreadable_file() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("a.toml");
        fs::write(&file, "x").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(check_world_readable(dir.path()).is_ok());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        let err = check_world_readable(dir.path()).unwrap_err().to_string();
        assert!(err.contains("a.toml"), "{err}");
    }

    #[test]
    fn mount_sources_through_symlinks_are_refused() {
        let dir = TempDir::new().unwrap();
        let real = dir.path().canonicalize().unwrap().join("real");
        fs::create_dir(&real).unwrap();
        symlink(&real, dir.path().join("link")).unwrap();
        assert!(check_mount(&real).is_ok());
        let err = check_mount(&real.with_file_name("link")).unwrap_err();
        assert!(err.to_string().contains("symlinks are refused"), "{err}");
    }
}
