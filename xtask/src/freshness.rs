//! Generated files under `tests/crosscheck/meta/` and their `--check` freshness mode: a generator
//! either writes its files or, with `--check`, compares them with the committed ones and writes
//! nothing.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::harness::check_destination;

/// What a generator does with the files it renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Writes them.
    Write,
    /// Compares them with the committed files and writes nothing.
    Check,
}

impl Mode {
    /// The mode of a generator's arguments: none, or `--check`; `usage` names the command.
    ///
    /// # Errors
    ///
    /// Fails on any other arguments, with `usage`.
    pub fn parse(args: &[&str], usage: &str) -> Result<Self> {
        match args {
            [] => Ok(Self::Write),
            ["--check"] => Ok(Self::Check),
            _ => bail!("usage: {usage}"),
        }
    }
}

/// A rendered file: its path relative to the repository root, and its text.
#[derive(Debug)]
pub struct Rendered {
    /// The path relative to the repository root.
    pub path: String,
    /// The full text of the file.
    pub text: String,
}

/// Writes every file of `files` under `root`, or with [`Mode::Check`] fails naming each one whose
/// committed text differs; `command` is the generator's command line, for the message.
///
/// # Errors
///
/// Fails if a destination is not a regular file below plain directories, on an I/O error, or in
/// [`Mode::Check`] if any file is missing or differs.
pub fn apply(root: &Path, files: &[Rendered], mode: Mode, command: &str) -> Result<()> {
    match mode {
        Mode::Write => {
            for file in files {
                check_destination(root, &file.path)?;
                fs::write(root.join(&file.path), &file.text)
                    .with_context(|| format!("writing {}", file.path))?;
                println!("{command}: wrote {}", file.path);
            }
        }
        Mode::Check => {
            let stale: Vec<&str> = files
                .iter()
                .filter(|file| {
                    fs::read_to_string(root.join(&file.path)).ok().as_ref() != Some(&file.text)
                })
                .map(|file| file.path.as_str())
                .collect();
            if !stale.is_empty() {
                bail!(
                    "out of date: {}; run `cargo xtask {command}`",
                    stale.join(", ")
                );
            }
            for file in files {
                println!("{command}: {} is current", file.path);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn files() -> [Rendered; 2] {
        [
            Rendered {
                path: "meta/a.toml".to_owned(),
                text: "a = 1\n".to_owned(),
            },
            Rendered {
                path: "meta/b.toml".to_owned(),
                text: "b = 2\n".to_owned(),
            },
        ]
    }

    #[test]
    fn parse_accepts_nothing_or_check_only() {
        assert_eq!(Mode::parse(&[], "u").unwrap(), Mode::Write);
        assert_eq!(Mode::parse(&["--check"], "u").unwrap(), Mode::Check);
        for args in [&["--write"][..], &["--check", "x"]] {
            assert!(Mode::parse(args, "u").is_err(), "{args:?}");
        }
    }

    #[test]
    fn apply_writes_then_checks_clean() {
        let root = TempDir::new().unwrap();
        fs::create_dir(root.path().join("meta")).unwrap();
        apply(root.path(), &files(), Mode::Write, "gen").unwrap();
        assert_eq!(
            fs::read_to_string(root.path().join("meta/b.toml")).unwrap(),
            "b = 2\n"
        );
        apply(root.path(), &files(), Mode::Check, "gen").unwrap();
    }

    #[test]
    fn apply_check_names_every_stale_file_and_writes_nothing() {
        let root = TempDir::new().unwrap();
        fs::create_dir(root.path().join("meta")).unwrap();
        fs::write(root.path().join("meta/a.toml"), "a = 0\n").unwrap();
        let err = apply(root.path(), &files(), Mode::Check, "gen").unwrap_err();
        let err = err.to_string();
        assert!(
            err.contains("meta/a.toml") && err.contains("meta/b.toml"),
            "{err}"
        );
        assert_eq!(
            fs::read_to_string(root.path().join("meta/a.toml")).unwrap(),
            "a = 0\n"
        );
        assert!(!root.path().join("meta/b.toml").exists());
    }
}
