//! `cargo xtask crosscheck regen | install | manifest | producers | repro`: regenerates and
//! installs the L4 goldens and their manifest (docs/design/crosscheck.md §5.4), checks the
//! producer manifest and proves that producers reproduce their outputs (§10). `HOST_PRODUCERS` is
//! the registry of every artefact-writing host command.

mod geometry;
pub(crate) mod inventory;
pub mod l6;
pub mod live;
mod manifest;
pub mod pathing;
mod producers;
mod regen;
pub mod repro;
pub mod run;

pub(crate) use inventory::Inventory;

use std::path::Path;

use anyhow::{Result, ensure};

use crate::flags::Flags;

/// The golden directory, relative to the repository root.
const GOLDEN_DIR: &str = "tests/crosscheck/golden";

/// A host `xtask` command that writes under `tests/crosscheck/`, `.cache/harness/` or `data/`, or
/// writes generated code;
/// each one is a `kind = "host"` producer in `harness/producers.toml`.
#[derive(Debug)]
pub struct HostProducer {
    /// The command line after `cargo xtask`, words separated by single spaces.
    command: &'static str,
    /// Runs the command on the repository at the given root.
    run: fn(&Path) -> Result<()>,
}

impl HostProducer {
    /// The registered host producer whose command line is exactly `args`.
    pub fn find(args: &[&str]) -> Option<&'static Self> {
        HOST_PRODUCERS
            .iter()
            .find(|host| host.command.split(' ').eq(args.iter().copied()))
    }

    /// Runs the command on the repository at `root`.
    pub fn run(&self, root: &Path) -> Result<()> {
        (self.run)(root)
    }
}

// Spec: crosscheck.md §10. Every artefact-writing host command; `cargo xtask` dispatches these
// command lines from here, and a test classifies every other subcommand of `main.rs`.
const HOST_PRODUCERS: &[HostProducer] = &[
    HostProducer {
        command: "crosscheck install --level L4",
        run: regen::install_from_cache,
    },
    HostProducer {
        command: "crosscheck manifest",
        run: manifest::write,
    },
    HostProducer {
        command: "geometry install",
        run: geometry::install,
    },
    HostProducer {
        command: "numerics-scan",
        run: numerics_scan,
    },
    HostProducer {
        command: "data regen",
        run: crate::data::regen,
    },
    HostProducer {
        command: "trace aggregate",
        run: trace_aggregate,
    },
    HostProducer {
        command: "stages scan",
        run: stages_scan,
    },
    HostProducer {
        command: "headline-keys",
        run: headline_keys,
    },
    HostProducer {
        command: "parser-sections",
        run: parser_sections,
    },
    HostProducer {
        command: "parser-handlers",
        run: parser_handlers,
    },
    HostProducer {
        command: "codegen",
        run: codegen,
    },
    HostProducer {
        command: "mechanics discover",
        run: mechanics_discover,
    },
];

/// `cargo xtask codegen`: writes the typed outputs of `tc-core` from `outputs.toml`.
fn codegen(root: &Path) -> Result<()> {
    crate::codegen::run(root, &[])
}

/// `cargo xtask headline-keys`: writes PoB's headline keys from the `dump_meta` output.
fn headline_keys(root: &Path) -> Result<()> {
    crate::headline_keys::run(root, &[])
}

fn mechanics_discover(root: &Path) -> Result<()> {
    crate::mechanics::run(root, &["discover"])
}

/// `cargo xtask parser-sections`: writes the sections of PoB's special-mod table.
fn parser_sections(root: &Path) -> Result<()> {
    crate::parser_sections::run(root, &[])
}

/// `cargo xtask parser-handlers`: writes the registry coverage report.
fn parser_handlers(root: &Path) -> Result<()> {
    crate::parser_handlers::run(root, &[])
}

/// `cargo xtask stages scan`: writes the static stage helper.
fn stages_scan(root: &Path) -> Result<()> {
    crate::stages::run(root, &[])
}

/// `cargo xtask trace aggregate`: writes the writer map and the dispatch contract.
fn trace_aggregate(root: &Path) -> Result<()> {
    crate::trace_aggregate::run(root, &[])
}

/// `cargo xtask numerics-scan`: writes the numerics inventory.
fn numerics_scan(root: &Path) -> Result<()> {
    crate::numerics::run(root, &[])
}

/// Runs `cargo xtask crosscheck regen --level L4`: the `golden` containers, then the host
/// producers `crosscheck install --level L4` and `crosscheck manifest`.
pub fn regen(root: &Path, args: &[&str]) -> Result<()> {
    let level = Flags::parse(args, &["level"])?;
    let level = level.get("level")?;
    ensure!(
        level == "L4",
        "regen supports --level L4 only, not {level:?}"
    );
    regen::run(root)
}

/// Runs `cargo xtask crosscheck producers`: checks `harness/producers.toml`.
pub fn check_producers(root: &Path) -> Result<()> {
    producers::check(root)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn regen_without_level_l4_is_rejected() {
        let root = Path::new("/nonexistent");
        for args in [&[][..], &["--level", "L5"], &["--level", "L4", "x"]] {
            assert!(regen(root, args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn find_matches_a_whole_command_line_only() {
        let install = ["crosscheck", "install", "--level", "L4"];
        assert!(HostProducer::find(&install).is_some());
        for args in [
            &install[..3],
            &["crosscheck", "install --level", "L4"],
            &["manifest"],
        ] {
            assert!(HostProducer::find(args).is_none(), "{args:?}");
        }
    }

    /// Every `main.rs` subcommand that is not a host producer, with why it writes no artefact.
    const NON_WRITING: &[(&str, &str)] = &[
        ("deps-check", "reads cargo metadata"),
        ("doc-examples", "validates examples"),
        ("coverage-check", "reads a coverage report"),
        ("pob fetch", "writes .cache/pob only"),
        (
            "numerics-scan --check",
            "compares the inventory without writing it",
        ),
        (
            "harness run",
            "runs container producers, which scripts.toml and the manifest cover",
        ),
        ("harness selftest", "runs busted only"),
        (
            "crosscheck regen",
            "composite: golden and trace containers, then two registered host producers",
        ),
        ("crosscheck producers", "checks the manifest"),
        ("crosscheck repro", "writes only below target/crosscheck/"),
        ("crosscheck run", "reads the corpus, writes nothing"),
        (
            "crosscheck live",
            "compares the live oracle's builds with the goldens, writes nothing",
        ),
        (
            "crosscheck l6",
            "compares the states both engines leave after seeded ops, writes nothing",
        ),
        (
            "crosscheck pathing",
            "compares the states both engines leave after seeded tree edits, writes nothing",
        ),
        (
            "fixture add-build",
            "prints the approval; --write adds a contributed L5 input, which no producer makes",
        ),
        ("fixture check-l5", "reads the committed L5 builds"),
        ("model-roundtrip", "reads the dump"),
        ("trace mods", "reads the committed goldens, writes nothing"),
        ("data check", "generates the data in memory and compares"),
        (
            "class-art",
            "writes only the gitignored apps/web/public/art/",
        ),
        ("assets", "writes only below the gitignored target/assets/"),
        (
            "headline-keys --check",
            "compares the headline keys without writing them",
        ),
        (
            "parser-sections --check",
            "compares the parser sections without writing them",
        ),
        (
            "parser-handlers --check",
            "compares the registry coverage report without writing it",
        ),
        (
            "parser-handlers --list",
            "prints the functions without a current handler",
        ),
        (
            "codegen --check",
            "compares the generated outputs code without writing it",
        ),
        (
            "stages scan --check",
            "compares the static stage helper without writing it",
        ),
        (
            "trace aggregate --check",
            "compares the writer map and dispatch contract without writing them",
        ),
        (
            "mechanics discover --check",
            "compares the mechanic discovery manifest without writing it",
        ),
        ("mechanics check", "checks the mapping, writes nothing"),
        ("guard", "reads git"),
        ("gate", "writes only the CI job files its flags name"),
    ];

    /// The command prefix of each arm of the `match args.as_slice()` block in `source`: its
    /// leading string literals. Every other line of the block holding `=>`, except `_ =>`, is an
    /// arm the scan cannot read, such as a guarded arm or a pattern split over lines; those lines
    /// are the error.
    fn main_arms(source: &str) -> Result<Vec<String>, Vec<String>> {
        let mut lines = source.lines();
        let Some(head) = lines.find(|line| line.trim_end().ends_with("match args.as_slice() {"))
        else {
            return Err(vec!["no `match args.as_slice()` block".to_owned()]);
        };
        let close = format!("{}}}", &head[..head.len() - head.trim_start().len()]);
        let (mut arms, mut unread) = (Vec::new(), Vec::new());
        for line in lines.take_while(|line| *line != close) {
            let trimmed = line.trim();
            if !trimmed.contains("=>") || trimmed.starts_with("_ =>") {
                continue;
            }
            let pattern = trimmed
                .strip_prefix('[')
                .and_then(|rest| rest.split_once("] =>"));
            let Some((pattern, _)) = pattern else {
                unread.push(trimmed.to_owned());
                continue;
            };
            let words = pattern.split(", ");
            let words = words.map_while(|word| word.strip_prefix('"')?.strip_suffix('"'));
            arms.push(words.collect::<Vec<_>>().join(" "));
        }
        if unread.is_empty() {
            Ok(arms)
        } else {
            Err(unread)
        }
    }

    #[test]
    fn main_arms_reads_literal_prefixes_and_rejects_arms_it_cannot_read() {
        let source = |arm: &str| {
            format!(
                "fn main() {{\n    match args.as_slice() {{\n        [\"a\", \"b\", rest @ ..] => \
                 x(),\n        #[cfg(unix)]\n        [\"c\"] => y(),\n{arm}        _ => z(),\n    \
                 }}\n}}\n"
            )
        };
        assert_eq!(
            main_arms(&source("")),
            Ok(vec!["a b".to_owned(), "c".to_owned()])
        );
        let guarded = "        [\"d\"] if ok => w(),\n";
        assert_eq!(
            main_arms(&source(guarded)),
            Err(vec![guarded.trim().to_owned()])
        );
        let split = "        [\n            \"e\",\n        ] => v(),\n";
        assert_eq!(main_arms(&source(split)), Err(vec!["] => v(),".to_owned()]));
        assert!(main_arms("fn main() {}").is_err());
    }

    #[test]
    fn every_main_subcommand_is_a_host_producer_or_classified_as_non_writing() {
        let arms = main_arms(include_str!("main.rs"))
            .unwrap_or_else(|unread| panic!("main.rs arms the scan cannot read: {unread:?}"));
        assert!(arms.len() >= NON_WRITING.len(), "{arms:?}");
        let classified: Vec<&str> = NON_WRITING.iter().map(|(command, _)| *command).collect();
        for arm in &arms {
            assert!(
                classified.contains(&arm.as_str()),
                "`cargo xtask {arm}` is neither in HOST_PRODUCERS nor in NON_WRITING"
            );
        }
        for command in classified {
            assert!(
                arms.iter().any(|arm| arm == command),
                "{command} is not in main.rs"
            );
        }
        for host in HOST_PRODUCERS {
            assert!(
                !arms.iter().any(|arm| arm == host.command),
                "{}",
                host.command
            );
        }
    }

    fn table(root: &Path, rel: &str) -> toml::Table {
        toml::from_str(&fs::read_to_string(root.join(rel)).unwrap()).unwrap()
    }

    #[test]
    fn producers_list_the_golden_script_and_the_manifest_command() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let producers = table(&root, "harness/producers.toml");
        let entries = producers["producer"].as_array().unwrap();
        let named = |name: &str| {
            entries
                .iter()
                .find(|entry| entry["name"].as_str() == Some(name))
                .unwrap()
        };
        assert_eq!(named("golden")["script"].as_str(), Some("golden"));
        assert_eq!(
            named("golden")["outputs"],
            toml::Value::from(vec![".cache/harness/golden/"])
        );
        assert_eq!(
            named("golden-regen")["command"].as_str(),
            Some("crosscheck install --level L4")
        );
        assert_eq!(
            named("golden-regen")["outputs"],
            toml::Value::from(vec!["tests/crosscheck/golden/L4/"])
        );
        assert_eq!(
            named("golden-manifest")["command"].as_str(),
            Some("crosscheck manifest")
        );
        assert_eq!(
            named("golden-manifest")["outputs"],
            toml::Value::from(vec!["tests/crosscheck/golden/MANIFEST.json"])
        );
    }
}
