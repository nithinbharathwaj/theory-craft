//! The files a PR changes, from `git diff --numstat` over `base...head`, read as data.

use std::path::Path;

use anyhow::{Context, Result};

use crate::git;

/// The largest diff listing read.
const LISTING_CAP: u64 = 16 << 20;

/// One changed path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The path, relative to the repository root. Not UTF-8 bytes are replaced.
    pub path: String,
    /// Added plus deleted lines; 0 for a binary file.
    pub lines: u64,
}

/// The changes from the merge base of `base` and `head` to `head`. Renames are listed as a
/// deletion and an addition, so a file moved out of a locked path still counts as touching it.
pub fn changes(repo: &Path, base: &str, head: &str) -> Result<Vec<Change>> {
    let range = format!("{base}...{head}");
    let listing = git::output(
        repo,
        &[
            "diff",
            "--numstat",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            &range,
            "--",
        ],
        LISTING_CAP,
    )?;
    parse(&listing)
}

/// Parses `-z` numstat records: `<added>\t<deleted>\t<path>\0`, with `-` counts for binaries.
fn parse(listing: &[u8]) -> Result<Vec<Change>> {
    listing
        .split(|&b| b == 0)
        .filter(|record| !record.is_empty())
        .map(|record| {
            let text = String::from_utf8_lossy(record);
            let mut fields = text.splitn(3, '\t');
            let (Some(added), Some(deleted), Some(path)) =
                (fields.next(), fields.next(), fields.next())
            else {
                anyhow::bail!("malformed numstat record");
            };
            let count = |field: &str| -> Result<u64> {
                if field == "-" {
                    Ok(0)
                } else {
                    field.parse().context("malformed numstat count")
                }
            };
            Ok(Change {
                path: path.to_owned(),
                lines: count(added)?.saturating_add(count(deleted)?),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::{commit_files, git, repo};

    #[test]
    fn changes_lists_edits_binaries_and_both_sides_of_a_rename() {
        let (dir, base) = repo(
            "guard-diff",
            &[
                ("a.txt", "1\n2\n"),
                ("tests/crosscheck/golden/g.json", "golden\n"),
            ],
        );
        git(
            &dir,
            &["mv", "tests/crosscheck/golden/g.json", "moved.json"],
        );
        let head = commit_files(&dir, &[("a.txt", "1\n3\n4\n"), ("b.bin", "\0\x01")]);
        let mut found = changes(&dir, &base, &head).unwrap();
        found.sort_by(|a, b| a.path.cmp(&b.path));
        let expected = [
            ("a.txt", 3),
            ("b.bin", 0),
            ("moved.json", 1),
            ("tests/crosscheck/golden/g.json", 1),
        ]
        .map(|(path, lines)| Change {
            path: path.to_owned(),
            lines,
        });
        assert_eq!(found, expected);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn changes_are_counted_from_the_merge_base() {
        let (dir, base) = repo("guard-merge-base", &[("a.txt", "a\n")]);
        git(&dir, &["checkout", "-q", "-b", "pr"]);
        let head = commit_files(&dir, &[("pr.txt", "p\n")]);
        git(&dir, &["checkout", "-q", "main"]);
        let moved_base = commit_files(&dir, &[("main.txt", "m\n")]);
        let found = changes(&dir, &moved_base, &head).unwrap();
        assert_eq!(
            found,
            [Change {
                path: "pr.txt".to_owned(),
                lines: 1
            }]
        );
        assert_ne!(base, moved_base);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn parse_keeps_tabs_in_paths_and_rejects_malformed_records() {
        let found = parse(b"1\t2\ta\tb\0-\t-\tc\0").unwrap();
        assert_eq!(found[0].path, "a\tb");
        assert_eq!(found[0].lines, 3);
        assert_eq!(found[1].lines, 0);
        assert!(parse(b"1\t2\0").is_err());
        assert!(parse(b"x\t2\ta\0").is_err());
        assert!(parse(b"").unwrap().is_empty());
    }
}
