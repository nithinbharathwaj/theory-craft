//! `cargo xtask harness run|selftest`: runs allowlisted PoB scripts in the pinned, hardened
//! container (docs/design/crosscheck.md §2). Running it needs Docker and `cargo xtask pob fetch`.

mod argv;
mod container;
mod frame;
pub mod oracle;
mod output;
mod relay;
pub mod scripts;
mod staging;

pub(crate) use frame::check_path;
pub(crate) use output::{check_destination, create_parents};
pub(crate) use staging::{meta_json, read_fixture};

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};

use crate::crosscheck::inventory::{Inventory, TraceState};
use crate::pob::{self, PobLock};
use argv::{Invocation, Mounts, create_argv, volumes};
use container::{BATCH_TIMEOUT, Container, IN_CONTAINER_GRACE, STDERR_CAP, read_capped};
use frame::OUTPUT_CAPS;
use output::Outputs;
use relay::LIVE_LIMITS;
use scripts::{Allowlist, Arg, Kind};
use staging::StagedInput;

/// Path and fixture arguments are files under this directory of the repository.
pub const INPUT_ROOT: &str = "tests/crosscheck/fixtures";
/// A script's `meta` files are files of this directory of the repository.
pub const META_ROOT: &str = "tests/crosscheck/meta";
/// The selftest's stdout cap; busted prints one line per test.
const SELFTEST_STDOUT_CAP: u64 = 64 << 20;
/// Shortens the batch timeout (seconds, at most the default); used by the Docker smoke tests.
const TIMEOUT_ENV: &str = "TC_HARNESS_TIMEOUT_SECS";

/// Runs `script` from `harness/scripts.toml` with validated `args`. A batch script's framed
/// output files are written under the repository root once the run has succeeded, and their
/// paths are printed one per line.
pub fn run(root: &Path, script: &str, args: &[&str]) -> Result<()> {
    let root = &root
        .canonicalize()
        .context("resolving the repository root")?;
    let allowlist = Allowlist::load(root)?;
    let (entry, args) = allowlist.resolve(script, args)?;
    container::install_signal_handler()?;
    let lock = PobLock::load(root)?;
    let staged = StagedInput::create(root)?;
    let state = trace_state(root, &args)?;
    let args = args
        .into_iter()
        .map(|arg| staged.stage(root, &lock, arg))
        .collect::<Result<Vec<_>>>()?;
    for input in entry.meta() {
        staged.stage_meta(root, &input.file, &input.schema, state)?;
    }
    staged.stage_pin(&lock)?;
    let invocation = Invocation::Script {
        kind: entry.kind,
        name: script,
        args: &args,
    };
    let timeout = batch_timeout()?;
    let limit = match entry.kind {
        Kind::Batch => timeout + IN_CONTAINER_GRACE,
        Kind::Live => entry.session_cap(),
    };
    let container = prepare(root, &lock, &staged, &invocation, limit)?;
    if entry.kind == Kind::Live {
        return container.relay(LIVE_LIMITS);
    }
    let prefixes = entry.outputs().to_vec();
    output::remove_stale(root, &prefixes)?;
    let mut outputs = Outputs::create(root, &prefixes)?;
    let read = move |stdout| {
        frame::read(stdout, &prefixes, OUTPUT_CAPS, &mut outputs)
            .context("output stream rejected; nothing was written")?;
        Ok(outputs)
    };
    let (status, outputs) = container.run_to_end(timeout, STDERR_CAP, read)?;
    for path in write_outputs(script, status, outputs)? {
        println!("{path}");
    }
    Ok(())
}

/// What a run's trace captures (docs/design/crosscheck.md §4.1): the listed state when a fixture
/// argument names a fixture the inventory opts in, output only otherwise.
fn trace_state(root: &Path, args: &[Arg]) -> Result<TraceState> {
    let ids: Vec<&str> = args
        .iter()
        .filter_map(|arg| match arg {
            Arg::Fixture(rel) => rel.file_stem().and_then(|stem| stem.to_str()),
            Arg::Value(_) | Arg::Input(_) | Arg::Fixtures => None,
        })
        .collect();
    if ids.is_empty() {
        return Ok(TraceState::OutputOnly);
    }
    let inventory = Inventory::load(root)?;
    let listed = ids
        .iter()
        .any(|id| inventory.trace_state(id) == TraceState::Listed);
    Ok(if listed {
        TraceState::Listed
    } else {
        TraceState::OutputOnly
    })
}

/// Commits a batch run's accepted outputs only if the script exited successfully; otherwise
/// they are discarded.
fn write_outputs(script: &str, status: ExitStatus, outputs: Outputs) -> Result<Vec<String>> {
    ensure!(
        status.success(),
        "{script} exited with {status}; nothing was written"
    );
    outputs.commit()
}

/// Runs PoB's busted suite at the pin and reports the pass count.
pub fn selftest(root: &Path) -> Result<()> {
    let root = &root
        .canonicalize()
        .context("resolving the repository root")?;
    container::install_signal_handler()?;
    let lock = PobLock::load(root)?;
    let staged = StagedInput::create(root)?;
    let limit = BATCH_TIMEOUT + IN_CONTAINER_GRACE;
    let container = prepare(root, &lock, &staged, &Invocation::Selftest, limit)?;
    let read = |stdout| read_capped(stdout, SELFTEST_STDOUT_CAP);
    let (status, stdout) = container.run_to_end(BATCH_TIMEOUT, STDERR_CAP, read)?;
    let stdout = printable(&stdout);
    let line = stdout
        .lines()
        .rev()
        .find(|line| line.contains(" successes / "));
    let Some(counts) = line.and_then(busted_counts) else {
        bail!("no busted summary in the output:\n{stdout}");
    };
    let [passed, failed, errors, pending] = counts;
    let total = passed + failed + errors + pending;
    println!(
        "selftest: {passed}/{total} passed ({failed} failed, {errors} errors, {pending} pending)"
    );
    judge(status.success(), counts)
        .with_context(|| format!("busted exited with {status}:\n{stdout}"))
}

/// The selftest passes only if busted exited successfully and ran at least one test, and every
/// test passed. `counts` are successes, failures, errors and pending.
fn judge(status_ok: bool, counts: [u64; 4]) -> Result<()> {
    let total: u64 = counts.iter().sum();
    ensure!(status_ok, "busted failed");
    ensure!(total > 0, "busted ran no tests");
    ensure!(
        counts[0] == total,
        "{} of {total} tests did not pass",
        total - counts[0]
    );
    Ok(())
}

/// Parses `N successes / N failures / N errors / N pending : T seconds`.
fn busted_counts(line: &str) -> Option<[u64; 4]> {
    let mut counts = line
        .split(':')
        .next()?
        .split('/')
        .map(|part| part.split_whitespace().next().and_then(|n| n.parse().ok()));
    Some([
        counts.next()??,
        counts.next()??,
        counts.next()??,
        counts.next()??,
    ])
}

fn batch_timeout() -> Result<Duration> {
    let Ok(text) = std::env::var(TIMEOUT_ENV) else {
        return Ok(BATCH_TIMEOUT);
    };
    let secs: u64 = text
        .parse()
        .with_context(|| format!("{TIMEOUT_ENV}={text:?}"))?;
    ensure!(
        (1..=BATCH_TIMEOUT.as_secs()).contains(&secs),
        "{TIMEOUT_ENV} must be 1..={}",
        BATCH_TIMEOUT.as_secs()
    );
    Ok(Duration::from_secs(secs))
}

/// Verifies the checkout and mounts, then creates the container for `invocation`, which kills
/// itself after `limit`. Docker is first called after every check has passed.
fn prepare(
    root: &Path,
    lock: &PobLock,
    staged: &StagedInput,
    invocation: &Invocation,
    limit: Duration,
) -> Result<Container> {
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
    for (host, _) in volumes(&mounts, invocation) {
        check_mount(Path::new(&host))?;
    }
    let name = unique_name("tc-harness");
    let owner = std::process::id();
    let argv = create_argv(&lock.image, &name, owner, &mounts, invocation, limit)?;
    container::ensure_image(&lock.image)?;
    container::remove_stale()?;
    Container::create(name, &argv, invocation.interactive())
}

fn unique_name(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{prefix}-{}-{nanos}", std::process::id())
}

/// Whether `pid` names a process that no longer exists: `/proc` is mounted and has no entry for
/// it. Anything that is not a positive pid, and any pid where there is no `/proc`, is not known
/// to be dead.
pub(crate) fn owner_is_dead(pid: &str) -> bool {
    let Some(pid) = pid.parse::<libc::pid_t>().ok().filter(|pid| *pid > 0) else {
        return false;
    };
    let proc = Path::new("/proc");
    let missing = |path: PathBuf| matches!(fs::symlink_metadata(path), Err(err) if err.kind() == io::ErrorKind::NotFound);
    !missing(proc.join("self")) && missing(proc.join(pid.to_string()))
}

/// Container output for a terminal or an error message: control characters other than newline
/// and tab are dropped, and so are the zero-width and bidirectional format characters that can
/// hide or reorder text.
pub(crate) fn printable(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .filter(|c| {
            let hidden = matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
            !hidden && (!c.is_control() || matches!(c, '\n' | '\t'))
        })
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
    fn parses_busted_summary() {
        let line = "1035 successes / 0 failures / 1 errors / 2 pending : 111.2 seconds";
        assert_eq!(busted_counts(line), Some([1035, 0, 1, 2]));
        assert_eq!(busted_counts("1035 successes"), None);
    }

    #[test]
    fn judge_needs_a_clean_exit_and_every_test_passing() {
        assert!(judge(true, [1035, 0, 0, 0]).is_ok());
        let failing = [
            (true, [1034, 1, 0, 0], "did not pass"),
            (true, [1034, 0, 1, 0], "did not pass"),
            (false, [1035, 0, 0, 0], "busted failed"),
            (true, [0, 0, 0, 0], "ran no tests"),
        ];
        for (status_ok, counts, why) in failing {
            let err = judge(status_ok, counts).unwrap_err().to_string();
            assert!(err.contains(why), "{counts:?}: {err}");
        }
    }

    #[test]
    fn owner_is_dead_only_for_a_missing_positive_pid() {
        assert!(!owner_is_dead(&std::process::id().to_string()));
        assert!(owner_is_dead(&i32::MAX.to_string()));
        for not_a_pid in ["0", "-1", "x", "", "4294967295"] {
            assert!(!owner_is_dead(not_a_pid), "{not_a_pid:?}");
        }
    }

    #[test]
    fn printable_drops_control_characters_but_newline_and_tab() {
        let raw = "a\u{1b}[31mb\u{9b}c\r\n\td\u{7}\u{1b}]52;c;eA==\u{7}".as_bytes();
        assert_eq!(printable(raw), "a[31mbc\n\td]52;c;eA==");
    }

    #[test]
    fn printable_drops_zero_width_and_bidi_format_characters() {
        let raw = "a\u{200B}b\u{200F}c\u{202A}d\u{202E}e\u{2066}f\u{2069}g\u{2070}\u{2010}";
        assert_eq!(printable(raw.as_bytes()), "abcdefg\u{2070}\u{2010}");
    }

    #[test]
    fn write_outputs_after_a_failed_run_writes_and_keeps_nothing() {
        use std::io::Write;
        use std::os::unix::process::ExitStatusExt;

        let root = TempDir::new().unwrap();
        let mut outputs = Outputs::create(root.path(), &["out".to_owned()]).unwrap();
        outputs.file("out/a.txt").unwrap().write_all(b"x").unwrap();
        let err = write_outputs("s", ExitStatus::from_raw(256), outputs).unwrap_err();
        assert!(err.to_string().contains("nothing was written"), "{err}");
        assert!(!root.path().join("out").exists());
        let staged = fs::read_dir(root.path().join(".cache/staged")).unwrap();
        assert_eq!(staged.count(), 0);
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
