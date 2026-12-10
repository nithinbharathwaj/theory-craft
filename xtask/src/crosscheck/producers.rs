//! `harness/producers.toml`: every producer of an artefact, and the check that every batch script
//! and host command writing artefacts is in it (docs/design/crosscheck.md §10).

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use super::{HOST_PRODUCERS, HostProducer};
use crate::harness::check_path;
use crate::harness::scripts::{Allowlist, Kind, is_id};

/// The manifest, relative to the repository root.
pub(super) const PATH: &str = "harness/producers.toml";
/// Producers write only under these directories of the repository.
const OUTPUT_ROOTS: [&str; 2] = [".cache/harness/", "tests/crosscheck/"];
/// The committed game data, which one producer writes whole (ADR-0002 §2).
const DATA_ROOT: &str = "data/";
/// The committed generated code, which `cargo xtask codegen` writes whole (PLAN M1-03).
const GENERATED_CODE: &str = crate::codegen::GENERATED;

/// The manifest as written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    schema: String,
    #[serde(default)]
    test_scripts: Vec<String>,
    #[serde(rename = "producer", default)]
    producers: Vec<Entry>,
}

/// One `[[producer]]` as written.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Entry {
    Container {
        name: String,
        script: String,
        #[serde(default)]
        args: Vec<String>,
        outputs: Vec<String>,
        since: String,
    },
    Host {
        name: String,
        command: String,
        outputs: Vec<String>,
        since: String,
    },
}

/// A checked producer.
#[derive(Debug)]
pub(crate) struct Producer {
    /// Its unique name.
    pub(super) name: String,
    /// What runs it.
    pub(super) source: Source,
    /// The paths it writes itself, relative to the repository root; a directory ends in `/`.
    pub(super) outputs: Vec<String>,
}

/// What runs a producer.
#[derive(Debug)]
pub(super) enum Source {
    /// An allowlisted batch script, with fixed arguments. A script whose only argument is a
    /// fixture and that is given none runs once per active L4 fixture.
    Container { script: String, args: Vec<String> },
    /// A host command of `xtask`.
    Host(&'static HostProducer),
}

/// Runs `cargo xtask crosscheck producers`: fails unless the manifest passes every check.
pub(super) fn check(root: &Path) -> Result<()> {
    let producers = load(root)?;
    println!(
        "producers: {} listed; every artefact-writing script and host command is in {PATH}",
        producers.len()
    );
    Ok(())
}

/// Reads and checks the manifest of the repository at `root`.
fn load(root: &Path) -> Result<Vec<Producer>> {
    let text = fs::read_to_string(root.join(PATH)).with_context(|| format!("reading {PATH}"))?;
    check_text(root, &text)
}

/// Checks the manifest `text` against the allowlist of the repository at `root` and the host
/// commands of `xtask`.
pub(super) fn check_text(root: &Path, text: &str) -> Result<Vec<Producer>> {
    let allowlist = Allowlist::load(root)?;
    parse(text, &allowlist, HOST_PRODUCERS).with_context(|| format!("checking {PATH}"))
}

/// Parses the manifest `text` and checks it against the script `allowlist` and the host
/// `registry`.
fn parse(
    text: &str,
    allowlist: &Allowlist,
    registry: &'static [HostProducer],
) -> Result<Vec<Producer>> {
    let file: ManifestFile = toml::from_str(text)?;
    ensure!(
        file.schema == "producers.v1",
        "unknown schema {:?}",
        file.schema
    );
    let producers = file
        .producers
        .into_iter()
        .map(|entry| entry.into_producer(registry))
        .collect::<Result<Vec<_>>>()?;
    let mut names = BTreeSet::new();
    for producer in &producers {
        let name = &producer.name;
        ensure!(names.insert(name), "producer {name:?} is listed twice");
        if let Source::Container { script, args } = &producer.source {
            check_script(allowlist, script, args, &producer.outputs)
                .with_context(|| format!("{name}: script {script:?}"))?;
        }
    }
    check_disjoint(&producers)?;
    check_scripts_listed(&producers, &file.test_scripts, allowlist)?;
    check_hosts_listed(&producers, registry)?;
    Ok(producers)
}

impl Entry {
    /// Checks the fields that need nothing but the entry, and resolves a host command.
    fn into_producer(self, registry: &'static [HostProducer]) -> Result<Producer> {
        let (name, source, outputs, since) = match self {
            Self::Container {
                name,
                script,
                args,
                outputs,
                since,
            } => (name, Source::Container { script, args }, outputs, since),
            Self::Host {
                name,
                command,
                outputs,
                since,
            } => {
                let Some(host) = registry.iter().find(|host| host.command == command) else {
                    bail!("{name}: `cargo xtask {command}` is not a host producer of xtask");
                };
                (name, Source::Host(host), outputs, since)
            }
        };
        ensure!(is_id(&name), "producer name {name:?} is not a valid id");
        ensure!(
            is_task(&since),
            "{name}: since {since:?} is not a task id such as M0-11"
        );
        ensure!(!outputs.is_empty(), "{name}: outputs is empty");
        for output in &outputs {
            check_output(output).with_context(|| format!("{name}: outputs"))?;
        }
        Ok(Producer {
            name,
            source,
            outputs,
        })
    }
}

/// `M<n>-<n>`, the id of a PLAN task.
fn is_task(text: &str) -> bool {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    text.strip_prefix('M')
        .and_then(|rest| rest.split_once('-'))
        .is_some_and(|(milestone, task)| digits(milestone) && digits(task))
}

/// An output is a plain relative path, ending in `/` for a directory, strictly inside one of
/// [`OUTPUT_ROOTS`], or exactly [`DATA_ROOT`] or [`GENERATED_CODE`].
fn check_output(output: &str) -> Result<()> {
    check_path(output.strip_suffix('/').unwrap_or(output))?;
    ensure!(
        output == DATA_ROOT
            || output == GENERATED_CODE
            || OUTPUT_ROOTS
                .iter()
                .any(|root| output.len() > root.len() && output.starts_with(root)),
        "{output:?} is not inside {}, nor exactly {DATA_ROOT} or {GENERATED_CODE}",
        OUTPUT_ROOTS.join(" or ")
    );
    Ok(())
}

/// Whether `path` is `dir` or lies under it; a trailing `/` on either is ignored.
fn within(path: &str, dir: &str) -> bool {
    let (path, dir) = (path.trim_end_matches('/'), dir.trim_end_matches('/'));
    path.strip_prefix(dir)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// A container producer runs a batch script with arguments it accepts, and its outputs lie under
/// the script's outputs, since the script writes nowhere else (§2).
fn check_script(
    allowlist: &Allowlist,
    script: &str,
    args: &[String],
    outputs: &[String],
) -> Result<()> {
    let Some(entry) = allowlist.script(script) else {
        bail!("not in harness/scripts.toml");
    };
    ensure!(entry.kind == Kind::Batch, "not a batch script");
    if !(args.is_empty() && entry.takes_fixture()) {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        allowlist.resolve(script, &args)?;
    }
    for output in outputs {
        ensure!(
            entry.outputs().iter().any(|dir| within(output, dir)),
            "output {output:?} is not under the script's outputs {:?}",
            entry.outputs()
        );
    }
    Ok(())
}

/// No path is written by two producers: no output lies within another.
fn check_disjoint(producers: &[Producer]) -> Result<()> {
    let outputs: Vec<(&str, &str)> = producers
        .iter()
        .flat_map(|producer| {
            let name = producer.name.as_str();
            producer
                .outputs
                .iter()
                .map(move |output| (name, output.as_str()))
        })
        .collect();
    for (index, (name, output)) in outputs.iter().enumerate() {
        for (other_name, other) in outputs.iter().skip(index + 1) {
            ensure!(
                !within(output, other) && !within(other, output),
                "{name} output {output:?} overlaps {other_name} output {other:?}"
            );
        }
    }
    Ok(())
}

// Spec: crosscheck.md §10. Every batch script with outputs is a producer's script, or a test
// script whose outputs only its own smoke tests read; never both.
fn check_scripts_listed(
    producers: &[Producer],
    test_scripts: &[String],
    allowlist: &Allowlist,
) -> Result<()> {
    let produced: BTreeSet<&str> = producers
        .iter()
        .filter_map(|producer| match &producer.source {
            Source::Container { script, .. } => Some(script.as_str()),
            Source::Host(_) => None,
        })
        .collect();
    let mut tests = BTreeSet::new();
    for name in test_scripts {
        ensure!(
            tests.insert(name.as_str()),
            "test script {name:?} is listed twice"
        );
        ensure!(
            allowlist
                .script(name)
                .is_some_and(|script| script.kind == Kind::Batch),
            "test script {name:?} is not a batch script in harness/scripts.toml"
        );
        ensure!(
            !produced.contains(name.as_str()),
            "{name:?} is both a test script and a producer's script"
        );
    }
    for (name, script) in allowlist.scripts() {
        ensure!(
            script.kind != Kind::Batch
                || script.outputs().is_empty()
                || produced.contains(name)
                || tests.contains(name),
            "batch script {name:?} writes {:?} but is not in {PATH}: add a producer for it, or \
             list it in test_scripts if only its smoke tests read its outputs",
            script.outputs()
        );
    }
    Ok(())
}

// Spec: crosscheck.md §10. Every host command in the registry is exactly one host producer.
fn check_hosts_listed(producers: &[Producer], registry: &[HostProducer]) -> Result<()> {
    for host in registry {
        let listed = producers
            .iter()
            .filter(|producer| {
                matches!(producer.source, Source::Host(listed) if listed.command == host.command)
            })
            .count();
        ensure!(
            listed == 1,
            "host command `cargo xtask {}` writes artefacts and must be one producer in {PATH}, \
             not {listed}",
            host.command
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noop(_: &Path) -> Result<()> {
        Ok(())
    }

    static REGISTRY: [HostProducer; 1] = [HostProducer {
        command: "crosscheck manifest",
        run: noop,
    }];

    static WIDER: [HostProducer; 2] = [
        HostProducer {
            command: "crosscheck manifest",
            run: noop,
        },
        HostProducer {
            command: "crosscheck regen --level L4",
            run: noop,
        },
    ];

    const ALLOWLIST: &str = r#"
        [scripts.gen]
        kind = "batch"
        args = []
        outputs = [".cache/harness/gen"]

        [scripts.golden]
        kind = "batch"
        args = [{ name = "fixture", type = "fixture" }]
        outputs = [".cache/harness/golden"]

        [scripts.mode]
        kind = "batch"
        args = [{ name = "mode", type = "id" }]
        outputs = [".cache/harness/mode"]

        [scripts.smoke]
        kind = "batch"
        args = []
        outputs = [".cache/harness/smoke"]

        [scripts.oracle]
        kind = "live"
        args = []
    "#;

    const MANIFEST: &str = r#"
        schema = "producers.v1"
        test_scripts = ["smoke"]

        [[producer]]
        name = "gen"
        kind = "container"
        script = "gen"
        outputs = [".cache/harness/gen/"]
        since = "M1-06"

        [[producer]]
        name = "golden"
        kind = "container"
        script = "golden"
        outputs = [".cache/harness/golden/"]
        since = "M0-10"

        [[producer]]
        name = "mode-stable"
        kind = "container"
        script = "mode"
        args = ["stable"]
        outputs = [".cache/harness/mode/"]
        since = "M0-11"

        [[producer]]
        name = "golden-manifest"
        kind = "host"
        command = "crosscheck manifest"
        outputs = ["tests/crosscheck/golden/MANIFEST.json"]
        since = "M0-10"
    "#;

    fn parse_with(text: &str, registry: &'static [HostProducer]) -> Result<Vec<Producer>> {
        parse(text, &Allowlist::parse(ALLOWLIST).unwrap(), registry)
    }

    #[test]
    fn parse_valid_manifest_keeps_producers_in_order() {
        let producers = parse_with(MANIFEST, &REGISTRY).unwrap();
        let names: Vec<&str> = producers.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["gen", "golden", "mode-stable", "golden-manifest"]);
        assert!(matches!(
            &producers[2].source,
            Source::Container { script, args } if script == "mode" && args == &["stable"]
        ));
        assert!(
            matches!(producers[3].source, Source::Host(host) if host.command == "crosscheck manifest")
        );
        assert_eq!(
            producers[3].outputs,
            ["tests/crosscheck/golden/MANIFEST.json"]
        );
    }

    #[test]
    fn check_output_accepts_the_data_root_whole_only() {
        assert!(check_output("data/").is_ok());
        for output in ["data", "data/pob-0ed218c5/", "data/manifest.json"] {
            assert!(check_output(output).is_err(), "{output}");
        }
    }

    #[test]
    fn check_output_accepts_the_generated_code_file_only() {
        assert!(check_output("crates/core/src/stats/generated.rs").is_ok());
        for output in [
            "crates/core/src/stats/",
            "crates/core/src/lib.rs",
            "crates/",
        ] {
            assert!(check_output(output).is_err(), "{output}");
        }
    }

    #[test]
    fn parse_unlisted_artefact_writer_is_rejected() {
        let unlisted_script = MANIFEST.replace("test_scripts = [\"smoke\"]", "");
        let err = parse_with(&unlisted_script, &REGISTRY).unwrap_err();
        assert!(
            format!("{err:#}").contains("batch script \"smoke\""),
            "{err:#}"
        );
        let err = parse_with(MANIFEST, &WIDER).unwrap_err();
        assert!(
            format!("{err:#}").contains("`cargo xtask crosscheck regen --level L4`"),
            "{err:#}"
        );
    }

    #[test]
    fn parse_rejects_a_manifest_that_breaks_a_rule() {
        let cases = [
            ("producers.v1", "producers.v2", "unknown schema"),
            (
                "since = \"M1-06\"",
                "since = \"M1-06\"\nextra = 1",
                "unknown field",
            ),
            ("kind = \"host\"", "kind = \"remote\"", "unknown variant"),
            ("name = \"golden\"", "name = \"gen\"", "listed twice"),
            ("name = \"gen\"", "name = \"Gen\"", "not a valid id"),
            ("since = \"M0-11\"", "since = \"M0\"", "not a task id"),
            (
                "outputs = [\".cache/harness/gen/\"]",
                "outputs = []",
                "outputs is empty",
            ),
            (".cache/harness/gen/", ".cache/harness/../gen/", "`..`"),
            (".cache/harness/gen/", ".cache/harness/", "is not inside"),
            (
                "tests/crosscheck/golden/MANIFEST.json",
                "data/MANIFEST.json",
                "is not inside",
            ),
            (
                "script = \"gen\"",
                "script = \"missing\"",
                "not in harness/scripts.toml",
            ),
            (
                "script = \"gen\"",
                "script = \"oracle\"",
                "not a batch script",
            ),
            ("args = [\"stable\"]", "args = []", "takes 1 argument"),
            (
                "args = [\"stable\"]",
                "args = [\"Not an id\"]",
                "is not an id",
            ),
            (
                "outputs = [\".cache/harness/gen/\"]",
                "outputs = [\".cache/harness/gen2/\"]",
                "not under the script's outputs",
            ),
            (
                "command = \"crosscheck manifest\"",
                "command = \"crosscheck other\"",
                "not a host producer",
            ),
            (
                "tests/crosscheck/golden/MANIFEST.json",
                ".cache/harness/golden/x.json",
                "overlaps",
            ),
            (
                "test_scripts = [\"smoke\"]",
                "test_scripts = [\"smoke\", \"smoke\"]",
                "listed twice",
            ),
            (
                "test_scripts = [\"smoke\"]",
                "test_scripts = [\"smoke\", \"oracle\"]",
                "not a batch script",
            ),
            (
                "test_scripts = [\"smoke\"]",
                "test_scripts = [\"smoke\", \"gen\"]",
                "both a test script",
            ),
        ];
        for (from, to, reason) in cases {
            assert!(MANIFEST.contains(from), "{from}");
            let err = parse_with(&MANIFEST.replacen(from, to, 1), &REGISTRY).unwrap_err();
            assert!(format!("{err:#}").contains(reason), "{to}: {err:#}");
        }
    }

    #[test]
    fn parse_host_command_listed_twice_is_rejected() {
        let twice = format!(
            "{MANIFEST}\n[[producer]]\nname = \"again\"\nkind = \"host\"\n\
             command = \"crosscheck manifest\"\noutputs = [\"tests/crosscheck/x.json\"]\n\
             since = \"M0-10\"\n"
        );
        let err = parse_with(&twice, &REGISTRY).unwrap_err();
        assert!(format!("{err:#}").contains("not 2"), "{err:#}");
    }

    #[test]
    fn within_matches_whole_components_only() {
        assert!(within("a/b/", "a/b"));
        assert!(within("a/b/c.json", "a/b/"));
        assert!(!within("a/bc", "a/b"));
        assert!(!within("a", "a/b"));
    }

    #[test]
    fn load_committed_manifest_passes_every_check() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let producers = load(&root).unwrap();
        for name in [
            "golden",
            "golden-regen",
            "golden-manifest",
            "selftest-producer",
        ] {
            assert!(producers.iter().any(|p| p.name == name), "{name}");
        }
    }
}
