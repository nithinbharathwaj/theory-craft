//! `harness/scripts.toml`: the allowlist of container scripts and their argument schemas.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use super::frame::check_path;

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
    /// Live only: the in-container limit on a whole session, in seconds.
    session_secs: Option<u64>,
    /// Batch only: the directories under `.cache/harness/`, relative to the repository root, that
    /// the script may write under.
    #[serde(default)]
    outputs: Vec<String>,
    /// Batch only: files of `tests/crosscheck/meta/` staged for the script as JSON
    /// (`/in/meta/<stem>.json`), each pinned to the schema it must name and satisfy.
    #[serde(default)]
    meta: Vec<MetaInput>,
}

/// A file of `tests/crosscheck/meta/` that a batch script reads.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaInput {
    /// The file name, `<id>.toml`.
    pub file: String,
    /// The schema the file must name in its `schema` field and satisfy.
    pub schema: String,
}

/// The allowlist, relative to the repository root.
const PATH: &str = "harness/scripts.toml";

/// Every output directory lies under this directory of the repository.
const OUTPUT_ROOT: &str = ".cache/harness/";

/// The session limit of a live script that sets none.
const DEFAULT_SESSION: Duration = Duration::from_secs(3600);

impl Script {
    /// The in-container limit on a live session.
    pub fn session_cap(&self) -> Duration {
        self.session_secs
            .map_or(DEFAULT_SESSION, Duration::from_secs)
    }

    /// The directories, relative to the repository root, that the script's output paths must
    /// lie under.
    pub fn outputs(&self) -> &[String] {
        &self.outputs
    }

    /// The files of `tests/crosscheck/meta/` the script reads.
    pub fn meta(&self) -> &[MetaInput] {
        &self.meta
    }

    /// Whether the script takes exactly one argument, an L4 fixture.
    pub fn takes_fixture(&self) -> bool {
        matches!(self.args.as_slice(), [ArgSpec::Fixture { .. }])
    }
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
    Fixture { name: String },
    Fixtures { name: String },
    Int { name: String, min: i64, max: i64 },
}

/// A validated argument.
#[derive(Debug, PartialEq, Eq)]
pub enum Arg {
    /// Passed to the script verbatim.
    Value(String),
    /// A relative input path: staged under `/in` and passed as `/in/<path>`.
    Input(PathBuf),
    /// A relative path to an L4 fixture `<id>.toml`: validated, and staged as its JSON form
    /// (docs/design/crosscheck.md §4.1).
    Fixture(PathBuf),
    /// The level `L4`: every active L4 fixture of the inventory, staged as one JSON-lines file
    /// of their JSON forms in id order (docs/design/crosscheck.md §2).
    Fixtures,
}

impl Allowlist {
    /// Reads and parses the allowlist of the repository at `root`.
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(PATH);
        let text =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text)
    }

    /// The allowlisted script `name`.
    pub fn script(&self, name: &str) -> Option<&Script> {
        self.scripts.get(name)
    }

    /// Every allowlisted script with its name, in name order.
    pub fn scripts(&self) -> impl Iterator<Item = (&str, &Script)> {
        self.scripts
            .iter()
            .map(|(name, script)| (name.as_str(), script))
    }

    /// Parses the allowlist and checks that every script name is a valid id.
    pub fn parse(text: &str) -> Result<Self> {
        let allowlist: Self = toml::from_str(text).context("parsing harness/scripts.toml")?;
        for (name, script) in &allowlist.scripts {
            ensure!(is_id(name), "script name {name:?} is not a valid id");
            match (script.kind, script.session_secs) {
                (Kind::Batch, Some(_)) => bail!("{name}: session_secs is for live scripts"),
                (Kind::Live, Some(secs)) => {
                    ensure!(
                        (1..=86_400).contains(&secs),
                        "{name}: session_secs must be 1..=86400"
                    )
                }
                _ => {}
            }
            ensure!(
                script.kind == Kind::Batch || (script.outputs.is_empty() && script.meta.is_empty()),
                "{name}: outputs and meta are for batch scripts"
            );
            for MetaInput { file, schema } in &script.meta {
                let stem = file.strip_suffix(".toml").filter(|stem| is_id(stem));
                ensure!(
                    stem.is_some(),
                    "{name}: meta {file:?} is not a TOML file name of the form <id>.toml"
                );
                ensure!(is_id(schema), "{name}: meta schema {schema:?} is not an id");
            }
            for prefix in &script.outputs {
                check_path(prefix).with_context(|| format!("{name}: outputs"))?;
                ensure!(
                    prefix.starts_with(OUTPUT_ROOT),
                    "{name}: output {prefix:?} is not under {OUTPUT_ROOT}"
                );
            }
        }
        Ok(allowlist)
    }

    /// Looks up `name` and validates `args` against its schema.
    pub fn resolve(&self, name: &str, args: &[&str]) -> Result<(&Script, Vec<Arg>)> {
        let Some(script) = self.script(name) else {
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
            Self::Path { name } => plain_path(name, arg).map(Arg::Input),
            Self::Fixture { name } => {
                let path = plain_path(name, arg)?;
                ensure!(
                    path.extension().is_some_and(|ext| ext == "toml"),
                    "{name}: {arg:?} is not a .toml fixture"
                );
                Ok(Arg::Fixture(path))
            }
            Self::Fixtures { name } => {
                ensure!(arg == "L4", "{name}: {arg:?} is not a fixture level (L4)");
                Ok(Arg::Fixtures)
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

fn plain_path(name: &str, arg: &str) -> Result<PathBuf> {
    let path = Path::new(arg);
    let plain = path.components().all(|c| matches!(c, Component::Normal(_)));
    ensure!(
        plain && !arg.is_empty(),
        "{name}: {arg:?} is not a plain relative path"
    );
    Ok(path.to_path_buf())
}

/// `^[a-z0-9][a-z0-9._-]{0,63}$`
pub(crate) fn is_id(text: &str) -> bool {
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

        [scripts.scenario]
        kind = "batch"
        args = [{ name = "fixture", type = "fixture" }]

        [scripts.corpus]
        kind = "batch"
        args = [{ name = "fixtures", type = "fixtures" }]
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
    fn fixture_arguments_are_plain_relative_toml_paths() {
        assert_eq!(
            resolve("scenario", &["L4/a.toml"]).unwrap(),
            [Arg::Fixture("L4/a.toml".into())]
        );
        for path in ["L4/a.json", "L4/a", "../L4/a.toml", "/L4/a.toml", ""] {
            assert!(resolve("scenario", &[path]).is_err(), "{path:?}");
        }
    }

    #[test]
    fn fixtures_arguments_name_the_l4_level() {
        assert_eq!(resolve("corpus", &["L4"]).unwrap(), [Arg::Fixtures]);
        for level in ["L5", "l4", "L4/", "", "L4/a.toml"] {
            assert!(resolve("corpus", &[level]).is_err(), "{level:?}");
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
    fn session_caps_are_live_only_and_bounded() {
        let live = Allowlist::parse("[scripts.o]\nkind = \"live\"\nargs = []\n").unwrap();
        assert_eq!(live.scripts["o"].session_cap(), Duration::from_secs(3600));
        let set = "[scripts.o]\nkind = \"live\"\nargs = []\nsession_secs = 60\n";
        let set = Allowlist::parse(set).unwrap();
        assert_eq!(set.scripts["o"].session_cap(), Duration::from_secs(60));
        for bad in [
            "kind = \"batch\"\nsession_secs = 60",
            "kind = \"live\"\nsession_secs = 0",
        ] {
            assert!(Allowlist::parse(&format!("[scripts.o]\nargs = []\n{bad}\n")).is_err());
        }
    }

    #[test]
    fn outputs_are_batch_only_and_lie_under_the_harness_cache() {
        let ok = "[scripts.b]\nkind = \"batch\"\nargs = []\noutputs = [\".cache/harness/b\"]\n";
        let ok = Allowlist::parse(ok).unwrap();
        assert_eq!(ok.scripts["b"].outputs(), [".cache/harness/b"]);
        for bad in [
            "kind = \"live\"\noutputs = [\".cache/harness/a\"]",
            "kind = \"batch\"\noutputs = [\"/.cache/harness/a\"]",
            "kind = \"batch\"\noutputs = [\".cache/harness/../b\"]",
            "kind = \"batch\"\noutputs = [\".cache/harness/a/\"]",
            "kind = \"batch\"\noutputs = [\".cache/harness\"]",
            "kind = \"batch\"\noutputs = [\".cache/staged/a\"]",
            "kind = \"batch\"\noutputs = [\"tests/crosscheck/golden\"]",
        ] {
            let text = format!("[scripts.o]\nargs = []\n{bad}\n");
            assert!(Allowlist::parse(&text).is_err(), "{bad}");
        }
    }

    #[test]
    fn meta_files_are_batch_only_toml_file_names_with_a_schema() {
        let meta =
            |entry: &str| format!("[scripts.b]\nkind = \"batch\"\nargs = []\nmeta = [{entry}]\n");
        let ok = Allowlist::parse(&meta(
            r#"{ file = "capture_points.toml", schema = "capture-points.v1" }"#,
        ))
        .unwrap();
        let [input] = ok.scripts["b"].meta() else {
            panic!("one meta input expected");
        };
        assert_eq!(
            (input.file.as_str(), input.schema.as_str()),
            ("capture_points.toml", "capture-points.v1")
        );
        for bad in [
            r#"{ file = "a.json", schema = "s.v1" }"#,
            r#"{ file = "../a.toml", schema = "s.v1" }"#,
            r#"{ file = "sub/a.toml", schema = "s.v1" }"#,
            r#"{ file = ".toml", schema = "s.v1" }"#,
            r#"{ file = "a.toml", schema = "../s" }"#,
            r#"{ file = "a.toml" }"#,
            r#""a.toml""#,
        ] {
            assert!(Allowlist::parse(&meta(bad)).is_err(), "{bad}");
        }
        let live = r#"[scripts.o]
kind = "live"
args = []
meta = [{ file = "a.toml", schema = "s.v1" }]
"#;
        assert!(Allowlist::parse(live).is_err());
    }

    #[test]
    fn takes_fixture_only_for_a_single_fixture_argument() {
        let allowlist = Allowlist::parse(ALLOWLIST).unwrap();
        assert!(allowlist.script("scenario").unwrap().takes_fixture());
        assert!(!allowlist.script("golden").unwrap().takes_fixture());
    }

    #[test]
    fn committed_allowlist_parses() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let allowlist = Allowlist::load(&root).unwrap();
        assert_eq!(allowlist.resolve("hello", &[]).unwrap().0.kind, Kind::Batch);
        assert_eq!(
            allowlist.resolve("dump_data", &[]).unwrap().0.kind,
            Kind::Batch
        );
        assert_eq!(allowlist.resolve("oracle", &[]).unwrap().0.kind, Kind::Live);
        let fixture = "L4/empty-warrior-l1.toml";
        let (golden, args) = allowlist.resolve("golden", &[fixture]).unwrap();
        assert_eq!(golden.outputs(), [".cache/harness/golden"]);
        assert_eq!(args, [Arg::Fixture(fixture.into())]);
    }
}
