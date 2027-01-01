//! `cargo xtask crosscheck repro --runs N [--producer <name>…]`: re-runs producers from fresh
//! copies of the checkout, in fresh containers, and requires byte-identical outputs
//! (docs/design/crosscheck.md §10).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

use super::inventory::Inventory;
use super::producers::{self, Producer, Source};
use crate::harness::scripts::{Allowlist, Script};
use crate::harness::{self, owner_is_dead, printable};
use crate::pob::PobLock;

/// The instability report, relative to the repository root; never committed.
const UNSTABLE: &str = "target/crosscheck/unstable.json";
/// Each repro process copies the checkout under its own directory here.
const SCRATCH: &str = "target/crosscheck/repro";
/// The most runs one repro may make.
const MAX_RUNS: u32 = 10;
/// An excerpt starts this many bytes before the first difference…
const EXCERPT_BEFORE: usize = 32;
/// …and ends this many bytes after it.
const EXCERPT_AFTER: usize = 64;
/// Cap on the `git ls-files` listing of the checkout.
const LISTING_CAP: u64 = 16 << 20;

const USAGE: &str = "usage: cargo xtask crosscheck repro --runs N [--producer <name>…]";

/// What a repro found.
#[derive(Debug, Serialize)]
pub struct Unstable {
    /// How many runs were compared.
    pub runs: u32,
    /// The producers that ran, containers first and then hosts, each in manifest order.
    pub producers: Vec<String>,
    /// Every path whose bytes were not the same in every run, in byte order.
    pub differences: Vec<Difference>,
}

/// One output path whose bytes differ between runs.
#[derive(Debug, Serialize)]
pub struct Difference {
    /// The producer whose outputs hold the path.
    pub producer: String,
    /// The path, relative to the repository root.
    pub path: String,
    /// The first byte at which a run's file differs from the first run that wrote it; `None`
    /// when every run that wrote it wrote the same bytes and only its presence differs.
    pub offset: Option<usize>,
    /// The path in each run.
    pub runs: Vec<RunBytes>,
}

/// One run's file at a differing path. Every field but `run` is `None` if the run did not
/// write the path.
#[derive(Debug, Serialize)]
pub struct RunBytes {
    /// The run, from 1.
    pub run: u32,
    /// The sha256 of the file.
    pub sha256: Option<String>,
    /// The length of the file in bytes.
    pub len: Option<usize>,
    /// The bytes from [`EXCERPT_BEFORE`] before the offset (or the start) to [`EXCERPT_AFTER`]
    /// after it, decoded as lossy UTF-8 without control characters other than newline and tab,
    /// or zero-width and bidirectional format characters.
    pub excerpt: Option<String>,
}

/// Runs `cargo xtask crosscheck repro` with the arguments after `repro`: on any difference,
/// writes `target/crosscheck/unstable.json` and fails.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let (runs, names) = parse_args(args)?;
    let report = root.join(UNSTABLE);
    remove_if_present(&report)?;
    let path = root.join(producers::PATH);
    let manifest =
        fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let unstable = compare(root, &manifest, &names, runs)?;
    if unstable.differences.is_empty() {
        println!(
            "repro: {} byte-identical over {runs} runs",
            unstable.producers.join(", ")
        );
        return Ok(());
    }
    let mut text = serde_json::to_string_pretty(&unstable)?;
    text.push('\n');
    fs::write(&report, text).with_context(|| format!("writing {UNSTABLE}"))?;
    for difference in &unstable.differences {
        eprintln!("repro: {} {}", difference.producer, difference.path);
    }
    bail!(
        "{} path(s) differ between runs; see {UNSTABLE}",
        unstable.differences.len()
    )
}

/// Parses `--runs N` (required) and any number of distinct `--producer <name>`.
fn parse_args(args: &[&str]) -> Result<(u32, Vec<String>)> {
    let mut runs = None;
    let mut names: Vec<String> = Vec::new();
    let mut rest = args;
    while let [flag, value, tail @ ..] = rest {
        match *flag {
            "--runs" if runs.is_none() => {
                runs = Some(value.parse().with_context(|| format!("--runs {value:?}"))?);
            }
            "--producer" if !names.iter().any(|name| name == value) => {
                names.push((*value).to_owned());
            }
            _ => bail!("{USAGE}"),
        }
        rest = tail;
    }
    ensure!(rest.is_empty(), "{USAGE}");
    Ok((runs.context(USAGE)?, names))
}

/// Runs the producers `names` of the manifest text `manifest` (every producer if `names` is
/// empty) `runs` times, each time from a fresh copy of the checkout at `root` and with fresh
/// containers, and reports every output path whose bytes are not the same in every run. Nothing
/// is written under `root` except below `target/crosscheck/repro/`, which is removed again.
pub fn compare(root: &Path, manifest: &str, names: &[String], runs: u32) -> Result<Unstable> {
    ensure!(
        (2..=MAX_RUNS).contains(&runs),
        "--runs must be 2..={MAX_RUNS}"
    );
    let root = &root
        .canonicalize()
        .context("resolving the repository root")?;
    let all = producers::check_text(root, manifest)?;
    run_producers(root, &select(&all, names)?, runs)
}

/// Runs `selected` `runs` times on fresh copies of the checkout at the canonical `root`, in
/// order, and compares their outputs.
fn run_producers(root: &Path, selected: &[&Producer], runs: u32) -> Result<Unstable> {
    let scratch = Scratch::create(root)?;
    let mut snapshots = Vec::new();
    let mut checkouts = Vec::new();
    for run in 1..=runs {
        let checkout = scratch.0.join(format!("run-{run}"));
        println!("repro: run {run}/{runs} in {}", checkout.display());
        copy_checkout(root, &checkout).with_context(|| format!("run {run}: copying"))?;
        remove_outputs(&checkout, selected)?;
        for producer in selected {
            produce(&checkout, producer)
                .with_context(|| format!("run {run}: producer {}", producer.name))?;
        }
        snapshots.push(snapshot(&checkout, selected)?);
        checkouts.push(checkout);
    }
    Ok(Unstable {
        runs,
        producers: selected.iter().map(|p| p.name.clone()).collect(),
        differences: differences(&checkouts, &snapshots, selected)?,
    })
}

// Spec: crosscheck.md §10. Host producers turn container outputs into committed files, so every
// container producer runs before every host producer; each group keeps manifest order.
fn select<'a>(all: &'a [Producer], names: &[String]) -> Result<Vec<&'a Producer>> {
    for name in names {
        ensure!(
            all.iter().any(|producer| &producer.name == name),
            "no producer {name:?} in {}",
            producers::PATH
        );
    }
    let mut selected: Vec<&Producer> = all
        .iter()
        .filter(|producer| names.is_empty() || names.contains(&producer.name))
        .collect();
    selected.sort_by_key(|producer| matches!(producer.source, Source::Host(_)));
    Ok(selected)
}

/// The scratch directory of this process, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    /// Creates `<root>/target/crosscheck/repro/<pid>-<nanos>`, after removing the directories
    /// there whose process is gone. No directory on the way may be a symlink.
    fn create(root: &Path) -> Result<Self> {
        let parent = root.join(SCRATCH);
        for dir in Path::new(SCRATCH)
            .ancestors()
            .filter(|dir| !dir.as_os_str().is_empty())
        {
            let symlink = fs::symlink_metadata(root.join(dir)).is_ok_and(|meta| meta.is_symlink());
            ensure!(!symlink, "{} is a symlink; refusing to run", dir.display());
        }
        if parent.is_dir() {
            for entry in fs::read_dir(&parent).with_context(|| format!("listing {SCRATCH}"))? {
                let entry = entry?;
                let name = entry.file_name();
                let pid = name.to_str().and_then(|name| name.split_once('-'));
                if pid.is_some_and(|(pid, _)| owner_is_dead(pid)) {
                    fs::remove_dir_all(entry.path())
                        .with_context(|| format!("removing {}", entry.path().display()))?;
                }
            }
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let dir = parent.join(format!("{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // A leftover directory is removed by the next repro once this process is gone.
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Spec: crosscheck.md §10. A checkout copy holds the working tree's tracked and untracked
// files, without ignored ones, and the pinned PoB checkout, so no cache output survives into it.
fn copy_checkout(root: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest).with_context(|| format!("creating {}", dest.display()))?;
    let listing = crate::git::output(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        LISTING_CAP,
    )?;
    for rel in listing
        .split(|byte| *byte == 0)
        .filter(|rel| !rel.is_empty())
    {
        let rel = Path::new(OsStr::from_bytes(rel));
        let src = root.join(rel);
        let meta = match fs::symlink_metadata(&src) {
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
            meta => meta.with_context(|| format!("reading {}", src.display()))?,
        };
        ensure!(meta.is_file(), "{} is not a regular file", src.display());
        create_parents_like(root, dest, rel)?;
        fs::copy(&src, dest.join(rel)).with_context(|| format!("copying {}", rel.display()))?;
    }
    let pob = PobLock::load(root)?.checkout(root);
    let rel = pob
        .strip_prefix(root)
        .context("the PoB checkout is outside the repository")?;
    create_parents_like(root, dest, rel)?;
    copy_tree(&pob, &dest.join(rel))
}

/// Creates the missing parent directories of `dest/rel`, each with the permissions of the same
/// directory under `root`, which the harness's world-readable check relies on.
fn create_parents_like(root: &Path, dest: &Path, rel: &Path) -> Result<()> {
    let mut parents: Vec<&Path> = rel.ancestors().skip(1).collect();
    parents.reverse();
    for parent in parents
        .into_iter()
        .filter(|dir| !dir.as_os_str().is_empty())
    {
        let dir = dest.join(parent);
        if !dir.exists() {
            create_dir_like(&root.join(parent), &dir)?;
        }
    }
    Ok(())
}

fn create_dir_like(src: &Path, dest: &Path) -> Result<()> {
    fs::create_dir(dest).with_context(|| format!("creating {}", dest.display()))?;
    let permissions = fs::metadata(src)
        .with_context(|| format!("reading {}", src.display()))?
        .permissions();
    fs::set_permissions(dest, permissions)
        .with_context(|| format!("setting the mode of {}", dest.display()))
}

/// Copies the directory `src` to the new `dest`; anything but directories and regular files is
/// refused.
fn copy_tree(src: &Path, dest: &Path) -> Result<()> {
    copy_tree_with(src, dest, false, &|from, to| fs::copy(from, to).map(drop))
}

/// [`copy_tree`] through `copy`. `in_git` says whether `src` lies in a `.git` directory, whose
/// `*.lock` files are skipped: a concurrent `git status` (as in `pob::verify`) creates and removes
/// `index.lock`. A file that disappears before it is copied is skipped too.
fn copy_tree_with(
    src: &Path,
    dest: &Path,
    in_git: bool,
    copy: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    create_dir_like(src, dest)?;
    for entry in fs::read_dir(src).with_context(|| format!("listing {}", src.display()))? {
        let entry = entry?;
        let name = entry.file_name();
        let (from, to) = (entry.path(), dest.join(&name));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree_with(&from, &to, in_git || name == ".git", copy)?;
        } else if in_git && Path::new(&name).extension() == Some(OsStr::new("lock")) {
            continue;
        } else if kind.is_file() {
            match copy(&from, &to) {
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                copied => copied.with_context(|| format!("copying {}", from.display()))?,
            }
        } else {
            bail!("{} is not a directory or regular file", from.display());
        }
    }
    Ok(())
}

/// Removes every output of `producers` from the copy, so each run compares what it wrote.
fn remove_outputs(checkout: &Path, producers: &[&Producer]) -> Result<()> {
    for output in producers.iter().flat_map(|producer| &producer.outputs) {
        let path = checkout.join(output.trim_end_matches('/'));
        let removed = match fs::symlink_metadata(&path) {
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&path),
            _ => fs::remove_file(&path),
        };
        removed.with_context(|| format!("removing {}", path.display()))?;
    }
    Ok(())
}

/// Runs one producer on the checkout copy.
fn produce(checkout: &Path, producer: &Producer) -> Result<()> {
    match &producer.source {
        Source::Container { script, args } => {
            for args in invocations(checkout, script, args)? {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                harness::run(checkout, script, &args)?;
            }
            Ok(())
        }
        Source::Host(host) => (host.run)(checkout),
    }
}

// Spec: crosscheck.md §10. A script whose only argument is a fixture, given no `args`, runs once
// per active L4 fixture in id order.
fn invocations(checkout: &Path, script: &str, args: &[String]) -> Result<Vec<Vec<String>>> {
    let per_fixture = args.is_empty()
        && Allowlist::load(checkout)?
            .script(script)
            .is_some_and(Script::takes_fixture);
    if !per_fixture {
        return Ok(vec![args.to_vec()]);
    }
    let inventory = Inventory::load(checkout)?;
    Ok(inventory
        .active_l4()
        .into_iter()
        .map(|id| vec![format!("L4/{id}.toml")])
        .collect())
}

/// Every file a run's producers wrote: its path relative to the repository root, mapped to the
/// index of its producer and its sha256.
type Snapshot = BTreeMap<String, (usize, String)>;

/// Hashes every file under the outputs of `producers` in the copy. An output the producer did
/// not write, a missing file or a directory without files, is an error.
fn snapshot(checkout: &Path, producers: &[&Producer]) -> Result<Snapshot> {
    let mut files = Snapshot::new();
    for (index, producer) in producers.iter().enumerate() {
        for output in &producer.outputs {
            let before = files.len();
            add_files(checkout, output.trim_end_matches('/'), index, &mut files)?;
            ensure!(
                files.len() > before,
                "{} wrote no file at its output {output:?}",
                producer.name
            );
        }
    }
    Ok(files)
}

/// Adds the file `rel` of the copy, or every file below it if it is a directory; nothing if it
/// is missing. Symlinks and other special files are errors.
fn add_files(checkout: &Path, rel: &str, producer: usize, files: &mut Snapshot) -> Result<()> {
    let path = checkout.join(rel);
    let meta = match fs::symlink_metadata(&path) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        meta => meta.with_context(|| format!("reading {}", path.display()))?,
    };
    if meta.is_dir() {
        for entry in fs::read_dir(&path).with_context(|| format!("listing {}", path.display()))? {
            let name = entry?.file_name();
            let Some(name) = name.to_str() else {
                bail!("a file name under {rel} is not UTF-8");
            };
            add_files(checkout, &format!("{rel}/{name}"), producer, files)?;
        }
        return Ok(());
    }
    ensure!(meta.is_file(), "{rel} is not a regular file");
    let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    files.insert(rel.to_owned(), (producer, crate::sha256_hex(&bytes)));
    Ok(())
}

/// The paths whose sha256 is not the same in every snapshot, each with its first differing byte
/// and an excerpt from each run's copy in `checkouts`.
fn differences(
    checkouts: &[PathBuf],
    snapshots: &[Snapshot],
    producers: &[&Producer],
) -> Result<Vec<Difference>> {
    let paths: BTreeSet<&String> = snapshots.iter().flat_map(BTreeMap::keys).collect();
    let mut found = Vec::new();
    for path in paths {
        let entries: Vec<Option<&(usize, String)>> = snapshots
            .iter()
            .map(|snapshot| snapshot.get(path))
            .collect();
        if entries.array_windows().all(|[a, b]| a == b) {
            continue;
        }
        let Some(&(producer, _)) = entries.iter().copied().flatten().next() else {
            continue;
        };
        let contents = checkouts
            .iter()
            .zip(&entries)
            .map(|(checkout, entry)| entry.map(|_| fs::read(checkout.join(path))).transpose())
            .collect::<std::io::Result<Vec<_>>>()
            .with_context(|| format!("reading {path}"))?;
        let offset = first_difference(&contents);
        found.push(Difference {
            producer: producers
                .get(producer)
                .map_or_else(String::new, |p| p.name.clone()),
            path: path.clone(),
            offset,
            runs: (1..)
                .zip(&contents)
                .map(|(run, bytes)| run_bytes(run, bytes.as_deref(), offset))
                .collect(),
        });
    }
    Ok(found)
}

/// The first byte at which a present file differs from the first present one, including where
/// one is a prefix of another.
fn first_difference(contents: &[Option<Vec<u8>>]) -> Option<usize> {
    let mut present = contents.iter().flatten();
    let first = present.next()?;
    present
        .filter_map(|other| {
            let at = first.iter().zip(other).position(|(a, b)| a != b);
            at.or_else(|| (first.len() != other.len()).then(|| first.len().min(other.len())))
        })
        .min()
}

fn run_bytes(run: u32, bytes: Option<&[u8]>, offset: Option<usize>) -> RunBytes {
    let at = offset.unwrap_or(0);
    let start = at.saturating_sub(EXCERPT_BEFORE);
    RunBytes {
        run,
        sha256: bytes.map(crate::sha256_hex),
        len: bytes.map(<[u8]>::len),
        excerpt: bytes.map(|bytes| {
            let end = at.saturating_add(EXCERPT_AFTER).min(bytes.len());
            printable(bytes.get(start..end).unwrap_or_default())
        }),
    }
}

fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() != ErrorKind::NotFound => {
            Err(err).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;
    use crate::crosscheck::{HOST_PRODUCERS, HostProducer};
    use crate::git::tests::{git, repo, scratch};

    #[test]
    fn copy_tree_skips_git_locks_and_files_that_vanish_before_the_copy() {
        let dir = scratch("copy-tree");
        let src = dir.path().join("src");
        for (rel, text) in [
            ("a.txt", "a"),
            ("gone.txt", "g"),
            ("x.lock", "kept outside .git"),
            (".git/HEAD", "ref"),
            (".git/index.lock", "lock"),
            (".git/refs/heads/main.lock", "lock"),
        ] {
            fs::create_dir_all(src.join(rel).parent().unwrap()).unwrap();
            fs::write(src.join(rel), text).unwrap();
        }
        let dest = dir.path().join("dest");
        let vanishing = |from: &Path, to: &Path| {
            if from.ends_with("gone.txt") {
                return Err(std::io::Error::from(ErrorKind::NotFound));
            }
            fs::copy(from, to).map(drop)
        };
        copy_tree_with(&src, &dest, false, &vanishing).unwrap();
        assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "a");
        assert_eq!(fs::read_to_string(dest.join(".git/HEAD")).unwrap(), "ref");
        assert!(dest.join("x.lock").exists());
        assert!(!dest.join("gone.txt").exists());
        assert!(!dest.join(".git/index.lock").exists());
        assert!(!dest.join(".git/refs/heads/main.lock").exists());

        let failing = |_: &Path, _: &Path| Err(std::io::Error::from(ErrorKind::PermissionDenied));
        let err = copy_tree_with(&src, &dir.path().join("dest2"), false, &failing).unwrap_err();
        assert!(format!("{err:#}").contains("copying"), "{err:#}");
    }

    fn producer(name: &str, source: Source, outputs: &[&str]) -> Producer {
        Producer {
            name: name.to_owned(),
            source,
            outputs: outputs.iter().map(|output| (*output).to_owned()).collect(),
        }
    }

    fn container(name: &str, outputs: &[&str]) -> Producer {
        let source = Source::Container {
            script: name.to_owned(),
            args: Vec::new(),
        };
        producer(name, source, outputs)
    }

    fn names(producers: &[&Producer]) -> Vec<String> {
        producers.iter().map(|p| p.name.clone()).collect()
    }

    #[test]
    fn parse_args_reads_runs_and_distinct_producers() {
        let args = ["--producer", "a", "--runs", "3", "--producer", "b"];
        assert_eq!(
            parse_args(&args).unwrap(),
            (3, vec!["a".into(), "b".into()])
        );
        assert_eq!(parse_args(&["--runs", "2"]).unwrap(), (2, Vec::new()));
    }

    #[test]
    fn parse_args_malformed_arguments_are_errors() {
        let cases: [&[&str]; 7] = [
            &[],
            &["--runs"],
            &["--runs", "x"],
            &["--runs", "-1"],
            &["--runs", "2", "--runs", "3"],
            &["--runs", "2", "--producer", "a", "--producer", "a"],
            &["--runs", "2", "--other", "x"],
        ];
        for args in cases {
            assert!(parse_args(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn compare_runs_outside_the_bounds_are_rejected_before_any_work() {
        for runs in [0, 1, MAX_RUNS + 1] {
            let err = compare(Path::new("/nonexistent"), "", &[], runs).unwrap_err();
            assert!(err.to_string().contains("2..=10"), "{runs}: {err}");
        }
    }

    #[test]
    fn select_runs_containers_before_hosts_in_manifest_order() {
        let all = [
            producer(
                "h",
                Source::Host(&HOST_PRODUCERS[1]),
                &["tests/crosscheck/x.json"],
            ),
            container("b", &[".cache/harness/b/"]),
            container("a", &[".cache/harness/a/"]),
        ];
        assert_eq!(names(&select(&all, &[]).unwrap()), ["b", "a", "h"]);
        let picked = select(&all, &["h".into(), "a".into()]).unwrap();
        assert_eq!(names(&picked), ["a", "h"]);
        let err = select(&all, &["x".into()]).unwrap_err();
        assert!(err.to_string().contains("no producer \"x\""), "{err}");
    }

    fn lock_text() -> String {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        fs::read_to_string(root.join("harness/pob.lock.toml")).unwrap()
    }

    fn commit() -> String {
        PobLock::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
            .unwrap()
            .commit
    }

    #[test]
    fn copy_checkout_copies_the_working_tree_and_the_pob_checkout_only() {
        let lock = lock_text();
        let files = [
            ("a.txt", "a"),
            ("gone.txt", "g"),
            (".gitignore", ".cache/\nignored.txt\n"),
            ("harness/pob.lock.toml", lock.as_str()),
        ];
        let (dir, _) = repo("repro-copy", &files);
        let root = dir.path();
        fs::remove_file(root.join("gone.txt")).unwrap();
        fs::write(root.join("untracked.txt"), "u").unwrap();
        fs::write(root.join("ignored.txt"), "i").unwrap();
        fs::create_dir_all(root.join(".cache/harness/x")).unwrap();
        fs::write(root.join(".cache/harness/x/stale.json"), "{}").unwrap();
        let pob = root.join(".cache/pob").join(commit());
        fs::create_dir_all(pob.join("src")).unwrap();
        fs::write(pob.join("src/a.lua"), "return 1\n").unwrap();
        fs::set_permissions(root.join("harness"), fs::Permissions::from_mode(0o751)).unwrap();
        let out = scratch("repro-copy-out");
        let dest = out.path().join("run-1");

        copy_checkout(root, &dest).unwrap();

        for (path, text) in [
            ("a.txt", "a"),
            ("untracked.txt", "u"),
            ("harness/pob.lock.toml", lock.as_str()),
        ] {
            assert_eq!(fs::read_to_string(dest.join(path)).unwrap(), text, "{path}");
        }
        let pob_copy = dest.join(".cache/pob").join(commit()).join("src/a.lua");
        assert_eq!(fs::read_to_string(pob_copy).unwrap(), "return 1\n");
        for absent in ["gone.txt", "ignored.txt", ".cache/harness", ".git"] {
            assert!(!dest.join(absent).exists(), "{absent}");
        }
        let mode = fs::metadata(dest.join("harness"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o751);
    }

    const OUT: &str = "tests/crosscheck/out.json";

    /// Fails unless the committed output was removed first, then writes the root it was given.
    fn write_root(root: &Path) -> Result<()> {
        let out = root.join(OUT);
        ensure!(!out.exists(), "the committed output was not removed");
        fs::write(out, root.as_os_str().as_bytes())?;
        Ok(())
    }

    fn write_nothing(_: &Path) -> Result<()> {
        Ok(())
    }

    static STUBS: [HostProducer; 2] = [
        HostProducer {
            command: "stub write",
            run: write_root,
        },
        HostProducer {
            command: "stub none",
            run: write_nothing,
        },
    ];

    /// A repository with a committed `OUT`, the pin and a stand-in PoB checkout.
    fn repo_with_output(name: &str) -> (crate::git::tests::Scratch, PathBuf) {
        let lock = lock_text();
        let files = [
            (OUT, "committed"),
            (".gitignore", ".cache/\ntarget/\n"),
            ("harness/pob.lock.toml", lock.as_str()),
        ];
        let (dir, _) = repo(name, &files);
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir_all(root.join(".cache/pob").join(commit()).join("src")).unwrap();
        (dir, root)
    }

    #[test]
    fn run_producers_host_gets_a_copy_without_its_outputs() {
        let (_dir, root) = repo_with_output("repro-host");
        let stub = producer("stub", Source::Host(&STUBS[0]), &[OUT]);

        let unstable = run_producers(&root, &[&stub], 2).unwrap();

        let [difference] = unstable.differences.as_slice() else {
            panic!("{:?}", unstable.differences);
        };
        assert_eq!(
            (difference.producer.as_str(), difference.path.as_str()),
            ("stub", OUT)
        );
        for (run, bytes) in (1..).zip(&difference.runs) {
            let excerpt = bytes.excerpt.as_deref().unwrap();
            assert!(excerpt.ends_with(&format!("/run-{run}")), "{excerpt}");
        }
        assert_eq!(fs::read_to_string(root.join(OUT)).unwrap(), "committed");
        let left = fs::read_dir(root.join(SCRATCH)).unwrap().count();
        assert_eq!(left, 0);
    }

    #[test]
    fn run_producers_host_that_writes_nothing_fails() {
        let (_dir, root) = repo_with_output("repro-host-none");
        let stub = producer("stub", Source::Host(&STUBS[1]), &[OUT]);
        let err = run_producers(&root, &[&stub], 2).unwrap_err();
        assert!(format!("{err:#}").contains("stub wrote no file"), "{err:#}");
        assert_eq!(fs::read_to_string(root.join(OUT)).unwrap(), "committed");
    }

    #[test]
    fn copy_checkout_refuses_a_symlink() {
        let (dir, _) = repo("repro-symlink", &[("a.txt", "a")]);
        symlink("a.txt", dir.path().join("link.txt")).unwrap();
        git(dir.path(), &["add", "link.txt"]);
        let out = scratch("repro-symlink-out");
        let err = copy_checkout(dir.path(), &out.path().join("run-1")).unwrap_err();
        assert!(err.to_string().contains("not a regular file"), "{err}");
    }

    /// Writes `files` under `<dir>/run-<n>` for each run `n`, from 1.
    fn runs(dir: &Path, files: &[&[(&str, &str)]]) -> Vec<PathBuf> {
        (1..)
            .zip(files)
            .map(|(run, files)| {
                let checkout = dir.join(format!("run-{run}"));
                for (path, text) in *files {
                    let path = checkout.join(path);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(path, text).unwrap();
                }
                checkout
            })
            .collect()
    }

    #[test]
    fn differences_name_the_producer_path_offset_and_each_run() {
        let dir = scratch("repro-diff");
        let checkouts = runs(
            dir.path(),
            &[
                &[
                    ("o/same.json", "{}"),
                    ("o/order.json", "[1,2,3]"),
                    ("f.json", "1"),
                ],
                &[
                    ("o/same.json", "{}"),
                    ("o/order.json", "[1,3,2]"),
                    ("f.json", "1"),
                    ("o/extra.json", "x"),
                ],
                &[
                    ("o/same.json", "{}"),
                    ("o/order.json", "[1,2,3]"),
                    ("f.json", "1"),
                ],
            ],
        );
        let (dir_producer, file_producer) = (container("d", &["o/"]), container("f", &["f.json"]));
        let selected = [&dir_producer, &file_producer];
        let snapshots: Vec<Snapshot> = checkouts
            .iter()
            .map(|checkout| snapshot(checkout, &selected).unwrap())
            .collect();
        assert_eq!(snapshots[0].len(), 3);

        let found = differences(&checkouts, &snapshots, &selected).unwrap();

        let paths: Vec<&str> = found.iter().map(|d| d.path.as_str()).collect();
        assert_eq!(paths, ["o/extra.json", "o/order.json"]);
        let extra = &found[0];
        assert_eq!((extra.producer.as_str(), extra.offset), ("d", None));
        let present: Vec<bool> = extra.runs.iter().map(|run| run.sha256.is_some()).collect();
        assert_eq!(present, [false, true, false]);
        let order = &found[1];
        assert_eq!((order.producer.as_str(), order.offset), ("d", Some(3)));
        let excerpts: Vec<&str> = order
            .runs
            .iter()
            .map(|r| r.excerpt.as_deref().unwrap())
            .collect();
        assert_eq!(excerpts, ["[1,2,3]", "[1,3,2]", "[1,2,3]"]);
        assert_eq!(order.runs[1].run, 2);
        assert_eq!(order.runs[1].len, Some(7));
        assert_eq!(
            order.runs[1].sha256.as_deref(),
            Some(crate::sha256_hex(b"[1,3,2]").as_str())
        );
    }

    #[test]
    fn snapshot_producer_that_wrote_nothing_is_an_error() {
        let dir = scratch("repro-empty");
        let checkouts = runs(dir.path(), &[&[("o/a.json", "{}")]]);
        let wrote = container("wrote", &["o/"]);
        let silent = container("silent", &["p/", "q.json"]);
        let err = snapshot(&checkouts[0], &[&wrote, &silent]).unwrap_err();
        assert!(err.to_string().contains("silent wrote no file"), "{err}");
    }

    #[test]
    fn snapshot_each_listed_output_that_is_missing_or_empty_is_an_error() {
        let dir = scratch("repro-partial");
        let checkouts = runs(dir.path(), &[&[("o/a.json", "{}"), ("f.json", "1")]]);
        fs::create_dir_all(checkouts[0].join("empty")).unwrap();
        for (missing, outputs) in [
            ("g.json", ["o/", "f.json", "g.json"]),
            ("empty/", ["o/", "empty/", "f.json"]),
        ] {
            let partial = container("partial", &outputs);
            let err = snapshot(&checkouts[0], &[&partial]).unwrap_err();
            let want = format!("partial wrote no file at its output {missing:?}");
            assert_eq!(err.to_string(), want);
        }
        let whole = container("whole", &["o/", "f.json"]);
        assert_eq!(snapshot(&checkouts[0], &[&whole]).unwrap().len(), 2);
    }

    #[test]
    fn first_difference_counts_a_prefix_as_differing_at_its_end() {
        let bytes = |text: &str| Some(text.as_bytes().to_vec());
        assert_eq!(first_difference(&[bytes("abc"), bytes("ab")]), Some(2));
        assert_eq!(
            first_difference(&[bytes("abc"), bytes("abX"), bytes("aXc")]),
            Some(1)
        );
        assert_eq!(first_difference(&[bytes("abc"), None, bytes("abc")]), None);
        assert_eq!(first_difference(&[None, bytes("abc")]), None);
    }

    #[test]
    fn run_bytes_excerpt_spans_the_window_around_the_offset() {
        let bytes = b"abcdefghijklmnopqrstuvwxyz".repeat(8);
        let excerpt = |offset| run_bytes(1, Some(&bytes), offset).excerpt.unwrap().len();
        assert_eq!(excerpt(Some(100)), EXCERPT_BEFORE + EXCERPT_AFTER);
        assert_eq!(excerpt(Some(10)), 10 + EXCERPT_AFTER);
        assert_eq!(excerpt(None), EXCERPT_AFTER);
        let hidden = run_bytes(1, Some("a\u{1b}[1m\u{202E}b\u{9b}c\n".as_bytes()), None);
        assert_eq!(hidden.excerpt.as_deref(), Some("a[1mbc\n"));
        let absent = run_bytes(2, None, Some(3));
        assert_eq!(
            (absent.sha256, absent.len, absent.excerpt),
            (None, None, None)
        );
    }

    #[test]
    fn scratch_removes_dead_processes_directories_and_its_own_on_drop() {
        let dir = scratch("repro-scratch");
        let parent = dir.path().join(SCRATCH);
        let dead = parent.join(format!("{}-1", i32::MAX));
        let alive = parent.join(format!("{}-1", std::process::id()));
        fs::create_dir_all(&dead).unwrap();
        fs::create_dir_all(&alive).unwrap();
        let own = Scratch::create(dir.path()).unwrap();
        assert!(own.0.is_dir());
        assert!(!dead.exists());
        assert!(alive.exists());
        let own_path = own.0.clone();
        drop(own);
        assert!(!own_path.exists());
    }

    #[test]
    fn scratch_through_a_symlink_is_refused() {
        let dir = scratch("repro-scratch-link");
        let elsewhere = scratch("repro-scratch-elsewhere");
        fs::create_dir_all(dir.path().join("target")).unwrap();
        symlink(elsewhere.path(), dir.path().join("target/crosscheck")).unwrap();
        let err = Scratch::create(dir.path()).err().unwrap();
        assert!(err.to_string().contains("is a symlink"), "{err}");
        assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    }
}
