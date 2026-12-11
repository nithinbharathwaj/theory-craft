//! The files a PR changes over `base...head`, read as data from `git diff`.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::git;

/// The largest diff listing read.
const LISTING_CAP: u64 = 16 << 20;

/// One changed path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The path, relative to the repository root. Bytes that are not UTF-8 are replaced.
    pub path: String,
    /// How many lines changed.
    pub lines: Lines,
    /// Whether the path is now a symlink or a submodule (gitlink).
    pub link: bool,
}

/// The size of one change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lines {
    /// Added plus deleted lines.
    Text(u64),
    /// Git treats the file as binary and counts no lines.
    Binary,
}

/// The changes from the merge base of `base` and `head` to `head`. Renames are listed as a
/// deletion and an addition, so a file moved out of a locked path still counts as touching it.
/// Attributes come from `base`, so the PR's `.gitattributes` cannot change how its diff is read.
pub fn changes(repo: &Path, base: &str, head: &str) -> Result<Vec<Change>> {
    let range = format!("{base}...{head}");
    let attr_source = format!("--attr-source={base}");
    let diff = |format: &str| {
        let args = [
            &attr_source,
            "diff",
            format,
            "-z",
            "--no-renames",
            "--no-abbrev",
            "--no-ext-diff",
            "--no-textconv",
            &range,
            "--",
        ];
        git::output(repo, &args, LISTING_CAP)
    };
    join(
        parse_raw(&diff("--raw")?)?,
        parse_numstat(&diff("--numstat")?)?,
    )
}

/// Pairs every raw record with its numstat record. Both listings must name the same paths.
fn join(raw: Vec<(String, bool)>, mut lines: BTreeMap<String, Lines>) -> Result<Vec<Change>> {
    if raw.len() != lines.len() {
        bail!(
            "the raw diff lists {} paths, numstat {}",
            raw.len(),
            lines.len()
        );
    }
    raw.into_iter()
        .map(|(path, link)| {
            let Some(lines) = lines.remove(&path) else {
                bail!("a raw diff path is missing from numstat");
            };
            Ok(Change { path, lines, link })
        })
        .collect()
}

/// The NUL-separated records of a `-z` listing. A path that is not UTF-8 is an error: replacing
/// its bytes could make two paths equal or a path match no rule.
fn records(listing: &[u8]) -> Result<Vec<String>> {
    listing
        .split(|&b| b == 0)
        .filter(|record| !record.is_empty())
        .map(|record| String::from_utf8(record.to_vec()).context("a changed path is not UTF-8"))
        .collect()
}

/// Parses `-z` raw records, `:<old mode> <new mode> <old> <new> <status>\0<path>\0`, into each
/// path and whether its new mode is a symlink (120000) or a gitlink (160000).
fn parse_raw(listing: &[u8]) -> Result<Vec<(String, bool)>> {
    let mut records = records(listing)?.into_iter();
    let mut found = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    while let Some(meta) = records.next() {
        let new_mode = meta.split(' ').nth(1);
        let (Some(new_mode), true, Some(path)) = (new_mode, meta.starts_with(':'), records.next())
        else {
            bail!("malformed raw diff record");
        };
        if !seen.insert(path.clone()) {
            bail!("the raw diff lists a path twice");
        }
        found.push((path, matches!(new_mode, "120000" | "160000")));
    }
    Ok(found)
}

/// Parses `-z` numstat records, `<added>\t<deleted>\t<path>\0`, with `-` counts for binaries.
fn parse_numstat(listing: &[u8]) -> Result<BTreeMap<String, Lines>> {
    let mut found = BTreeMap::new();
    for record in records(listing)? {
        let mut fields = record.splitn(3, '\t');
        let (Some(added), Some(deleted), Some(path)) =
            (fields.next(), fields.next(), fields.next())
        else {
            bail!("malformed numstat record");
        };
        let lines = if (added, deleted) == ("-", "-") {
            Lines::Binary
        } else {
            let count = |field: &str| field.parse::<u64>().context("malformed numstat count");
            Lines::Text(count(added)?.saturating_add(count(deleted)?))
        };
        if found.insert(path.to_owned(), lines).is_some() {
            bail!("numstat lists a path twice");
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::git::tests::{commit_files, git, repo};

    fn change(path: &str, lines: Lines, link: bool) -> Change {
        Change {
            path: path.to_owned(),
            lines,
            link,
        }
    }

    #[test]
    fn changes_lists_edits_binaries_links_and_both_sides_of_a_rename() {
        let (tmp, base) = repo(
            "guard-diff",
            &[
                ("a.txt", "1\n2\n"),
                ("tests/crosscheck/golden/g.json", "golden\n"),
            ],
        );
        let dir = tmp.path();
        git(dir, &["mv", "tests/crosscheck/golden/g.json", "moved.json"]);
        symlink("a.txt", dir.join("link")).unwrap();
        std::fs::write(dir.join("a.txt"), "1\n3\n4\n").unwrap();
        std::fs::write(dir.join("b.bin"), "\0\x01").unwrap();
        git(dir, &["add", "-A"]);
        let sub = "0123456789abcdef0123456789abcdef01234567";
        let gitlink = format!("160000,{sub},vendor/sub");
        git(dir, &["update-index", "--add", "--cacheinfo", &gitlink]);
        git(dir, &["commit", "-q", "-m", "head"]);
        let head = git(dir, &["rev-parse", "HEAD"]);
        let mut found = changes(dir, &base, &head).unwrap();
        found.sort_by(|a, b| a.path.cmp(&b.path));
        let expected = [
            change("a.txt", Lines::Text(3), false),
            change("b.bin", Lines::Binary, false),
            change("link", Lines::Text(1), true),
            change("moved.json", Lines::Text(1), false),
            change("tests/crosscheck/golden/g.json", Lines::Text(1), false),
            change("vendor/sub", Lines::Text(1), true),
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn changes_are_counted_from_the_merge_base() {
        let (tmp, _) = repo("guard-merge-base", &[("a.txt", "a\n")]);
        let dir = tmp.path();
        git(dir, &["checkout", "-q", "-b", "pr"]);
        let head = commit_files(dir, &[("pr.txt", "p\n")]);
        git(dir, &["checkout", "-q", "main"]);
        let moved_base = commit_files(dir, &[("main.txt", "m\n")]);
        let found = changes(dir, &moved_base, &head).unwrap();
        assert_eq!(found, [change("pr.txt", Lines::Text(1), false)]);
    }

    #[test]
    fn changes_rejects_paths_that_are_not_utf8() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let (tmp, base) = repo("guard-non-utf8", &[("a.txt", "a\n")]);
        let dir = tmp.path();
        for name in [&b"a\xfe"[..], b"a\xff"] {
            std::fs::write(dir.join(OsStr::from_bytes(name)), "x\n").unwrap();
        }
        let head = commit_files(dir, &[]);
        let err = changes(dir, &base, &head).unwrap_err();
        assert_eq!(err.to_string(), "a changed path is not UTF-8");
    }

    #[test]
    fn changes_reads_attributes_from_base_not_the_worktree() {
        let (tmp, base) = repo("guard-attr", &[("a.txt", "a\n")]);
        let dir = tmp.path();
        let head = commit_files(
            dir,
            &[(".gitattributes", "*.rs -diff\n"), ("x.rs", "fn x() {}\n")],
        );
        let mut found = changes(dir, &base, &head).unwrap();
        found.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(found[1], change("x.rs", Lines::Text(1), false));
    }

    #[test]
    fn join_requires_the_same_paths_in_both_listings() {
        let lines = |paths: &[&str]| -> BTreeMap<String, Lines> {
            paths
                .iter()
                .map(|p| ((*p).to_owned(), Lines::Text(1)))
                .collect()
        };
        let raw = vec![("a".to_owned(), false)];
        assert_eq!(
            join(raw.clone(), lines(&["a"])).unwrap(),
            [change("a", Lines::Text(1), false)]
        );
        let err = join(raw.clone(), lines(&["b"])).unwrap_err();
        assert_eq!(err.to_string(), "a raw diff path is missing from numstat");
        let err = join(raw, lines(&["a", "b"])).unwrap_err();
        assert_eq!(err.to_string(), "the raw diff lists 1 paths, numstat 2");
    }

    #[test]
    fn parsers_keep_tabs_in_paths_and_reject_malformed_records() {
        let found = parse_numstat(b"1\t2\ta\tb\0-\t-\tc\0").unwrap();
        assert_eq!(found["a\tb"], Lines::Text(3));
        assert_eq!(found["c"], Lines::Binary);
        assert!(parse_numstat(b"1\t2\0").is_err());
        assert!(parse_numstat(b"x\t2\ta\0").is_err());
        let raw = b":000000 120000 0 1 A\0l\0:100644 000000 1 0 D\0d\0";
        let found = parse_raw(raw).unwrap();
        assert_eq!(found, [("l".to_owned(), true), ("d".to_owned(), false)]);
        assert!(parse_raw(b":000000 100644 0 1 A\0").is_err());
        assert!(parse_raw(b"100644\0p\0").is_err());
        assert!(parse_raw(b"").unwrap().is_empty());
        let twice = b":000000 100644 0 1 A\0p\0:000000 100644 0 1 A\0p\0";
        assert!(parse_raw(twice).is_err());
        assert!(parse_numstat(b"1\t1\tp\x002\t2\tp\0").is_err());
        assert!(parse_raw(b":000000 100644 0 1 A\0a\xfe\0").is_err());
        assert!(parse_numstat(b"1\t1\ta\xff\0").is_err());
    }
}
