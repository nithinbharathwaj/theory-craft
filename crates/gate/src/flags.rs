//! `--name value` command-line flags, every one of them required.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::str::FromStr;

use anyhow::{Context, Result, bail};

/// The parsed flags of one command.
#[derive(Debug)]
pub struct Flags {
    values: BTreeMap<String, String>,
}

impl Flags {
    /// Parses `args` as `--name value` pairs. Every name in `known` must appear exactly once, and
    /// no other name may appear.
    pub fn parse(args: &[&str], known: &[&str]) -> Result<Self> {
        let mut values = BTreeMap::new();
        let mut rest = args;
        while let [flag, tail @ ..] = rest {
            let Some(name) = flag.strip_prefix("--").filter(|name| known.contains(name)) else {
                bail!(
                    "unknown argument {flag:?}; expected --{}",
                    known.join(" --")
                );
            };
            let [value, tail @ ..] = tail else {
                bail!("--{name} needs a value");
            };
            if values
                .insert(name.to_owned(), (*value).to_owned())
                .is_some()
            {
                bail!("--{name} given twice");
            }
            rest = tail;
        }
        if let Some(missing) = known.iter().find(|name| !values.contains_key(**name)) {
            bail!("missing --{missing}");
        }
        Ok(Self { values })
    }

    /// The value of `--name`.
    pub fn get(&self, name: &str) -> Result<&str> {
        self.values
            .get(name)
            .map(String::as_str)
            .with_context(|| format!("no flag --{name}"))
    }

    /// The value of `--name`, parsed.
    pub fn parse_value<T: FromStr>(&self, name: &str) -> Result<T>
    where
        T::Err: std::error::Error + Send + Sync + 'static,
    {
        let value = self.get(name)?;
        value
            .parse()
            .with_context(|| format!("--{name} {value:?} is not valid"))
    }

    /// The value of `--name`, as a path.
    pub fn path(&self, name: &str) -> Result<PathBuf> {
        self.get(name).map(PathBuf::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_all_known_flags_in_any_order_are_read_back() {
        let flags = Flags::parse(&["--b", "2", "--a", "x"], &["a", "b"]).unwrap();
        assert_eq!(flags.get("a").unwrap(), "x");
        assert_eq!(flags.parse_value::<u32>("b").unwrap(), 2);
        assert_eq!(flags.path("a").unwrap(), PathBuf::from("x"));
        assert!(flags.get("c").is_err());
        assert!(flags.parse_value::<u32>("a").is_err());
    }

    #[test]
    fn parse_unknown_missing_repeated_or_valueless_flags_are_errors() {
        let cases: [&[&str]; 5] = [
            &["--a", "1", "--c", "3"],
            &["--a", "1"],
            &["--a", "1", "--a", "2", "--b", "3"],
            &["--a", "1", "--b"],
            &["a", "1", "--b", "2"],
        ];
        for args in cases {
            assert!(Flags::parse(args, &["a", "b"]).is_err(), "{args:?}");
        }
    }
}
