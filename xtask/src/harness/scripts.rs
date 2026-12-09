//! `harness/scripts.toml`: the allowlist of container scripts and their argument schemas.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

/// The allowlist, keyed by script name.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Allowlist {
    scripts: BTreeMap<String, Script>,
}

/// One allowlisted script.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Script {
    /// The container shape.
    pub kind: Kind,
    args: Vec<ArgSpec>,
}

/// The container shape: batch (stdin is `/dev/null`) or live (`-i`, JSON lines on stdin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Runs to completion with stdin closed.
    Batch,
    /// Serves JSON-lines requests on stdin.
    Live,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum ArgSpec {
    Id { name: String },
    Path { name: String },
    Int { name: String, min: i64, max: i64 },
}

/// A validated argument.
#[derive(Debug, PartialEq, Eq)]
pub enum Arg {
    /// Passed to the script verbatim.
    Value(String),
    /// A relative input path: staged under `/in` and passed as `/in/<path>`.
    Input(PathBuf),
}

impl Allowlist {
    /// Parses the allowlist and checks that every script name is a valid id.
    pub fn parse(text: &str) -> Result<Self> {
        let allowlist: Self = toml::from_str(text).context("parsing harness/scripts.toml")?;
        for name in allowlist.scripts.keys() {
            ensure!(is_id(name), "script name {name:?} is not a valid id");
        }
        Ok(allowlist)
    }

    /// Looks up `name` and validates `args` against its schema.
    pub fn resolve(&self, name: &str, args: &[&str]) -> Result<(&Script, Vec<Arg>)> {
        let Some(script) = self.scripts.get(name) else {
            bail!("script {name:?} is not in harness/scripts.toml");
        };
        ensure!(
            args.len() == script.args.len(),
            "{name} takes {} argument(s), got {}",
            script.args.len(),
            args.len()
        );
        let args = script
            .args
            .iter()
            .zip(args)
            .map(|(spec, arg)| spec.check(arg));
        Ok((script, args.collect::<Result<_>>()?))
    }
}

impl ArgSpec {
    fn check(&self, arg: &str) -> Result<Arg> {
        match self {
            Self::Id { name } => {
                ensure!(is_id(arg), "{name}: {arg:?} is not an id");
                Ok(Arg::Value(arg.to_owned()))
            }
            Self::Path { name } => {
                let path = Path::new(arg);
                let plain = path.components().all(|c| matches!(c, Component::Normal(_)));
                ensure!(
                    plain && !arg.is_empty(),
                    "{name}: {arg:?} is not a plain relative path"
                );
                Ok(Arg::Input(path.to_path_buf()))
            }
            Self::Int { name, min, max } => {
                let value: i64 = arg.parse().with_context(|| format!("{name}: {arg:?}"))?;
                ensure!(
                    (*min..=*max).contains(&value),
                    "{name}: {value} is outside {min}..={max}"
                );
                Ok(Arg::Value(value.to_string()))
            }
        }
    }
}

/// `^[a-z0-9][a-z0-9._-]{0,63}$`
fn is_id(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && text.len() <= 64
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALLOWLIST: &str = r#"
        [scripts.golden]
        kind = "batch"
        args = [
            { name = "fixture", type = "id" },
            { name = "input", type = "path" },
            { name = "seed", type = "int", min = 0, max = 100 },
        ]
    "#;

    fn resolve(name: &str, args: &[&str]) -> Result<Vec<Arg>> {
        let allowlist = Allowlist::parse(ALLOWLIST).unwrap();
        allowlist.resolve(name, args).map(|(_, args)| args)
    }

    #[test]
    fn accepts_valid_arguments() {
        let args = resolve("golden", &["l4-life.1", "L4/x.toml", "+7"]).unwrap();
        assert_eq!(
            args,
            [
                Arg::Value("l4-life.1".into()),
                Arg::Input("L4/x.toml".into()),
                Arg::Value("7".into())
            ]
        );
    }

    #[test]
    fn rejects_unlisted_script_and_wrong_arity() {
        assert!(resolve("hello", &[]).is_err());
        assert!(resolve("../golden", &["a", "b", "1"]).is_err());
        assert!(resolve("golden", &["a", "b"]).is_err());
    }

    #[test]
    fn rejects_invalid_ids() {
        let long = "a".repeat(65);
        for id in ["", "-a", ".a", "A", "a b", "a/b", "a;rm", &long] {
            assert!(resolve("golden", &[id, "x", "1"]).is_err(), "{id:?}");
        }
        assert!(resolve("golden", &[&long[1..], "x", "1"]).is_ok());
    }

    #[test]
    fn rejects_invalid_paths() {
        for path in ["", "/etc/passwd", "../x", "a/../../x", "./x", "a/./b/.."] {
            assert!(resolve("golden", &["a", path, "1"]).is_err(), "{path:?}");
        }
    }

    #[test]
    fn rejects_invalid_integers() {
        for int in ["-1", "101", "1.5", "0x10", "", "9999999999999999999999"] {
            assert!(resolve("golden", &["a", "x", int]).is_err(), "{int:?}");
        }
    }

    #[test]
    fn rejects_invalid_script_names_in_the_allowlist() {
        assert!(Allowlist::parse("[scripts.\"Hello\"]\nkind = \"batch\"\nargs = []").is_err());
    }

    #[test]
    fn committed_allowlist_parses() {
        let text = include_str!("../../../harness/scripts.toml");
        let allowlist = Allowlist::parse(text).unwrap();
        assert_eq!(allowlist.resolve("hello", &[]).unwrap().0.kind, Kind::Batch);
    }
}
