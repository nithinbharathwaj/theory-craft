//! Repository automation, run as `cargo xtask <command>`.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use xtask::crosscheck::{self, HostProducer};
use xtask::{
    assets, class_art, codegen, coverage_check, data, deps_check, doc_examples, fixture, harness,
    headline_keys, mechanics, model_roundtrip, numerics, parser_handlers, parser_sections, pob,
    stages, trace_aggregate, trace_mods,
};

const USAGE: &str = "usage: cargo xtask <deps-check | doc-examples | coverage-check <summary.json> \
                     | pob fetch | numerics-scan [--check] | harness run <script> [args…] \
                     | harness selftest \
                     | crosscheck <regen --level L4 | install --level L4 | manifest | producers \
                       | repro --runs N [--producer <name>…] \
                       | run --kind l0-numerics|l0-helpers|l0-moddb|l0-luapat|l1-parser|l3-items [--target native|wasm32] \
                       | live | l6 [--seed <u64>] [--variants <n>] \
                       | pathing [--seed <u64>] [--steps <n>]> \
                     | fixture <add-build [--write] --build <file> --id <id> --consent <consent id> \
                       --derived-repros <true|false> | check-l5> \
                     | model-roundtrip [--dir <dump directory>] | data <regen | check> \
                     | trace aggregate [--check] | trace mods | stages scan [--check] \
                     | headline-keys [--check] | parser-sections [--check] \
                     | parser-handlers [--check | --list] \
                     | codegen [--check] | class-art [--check] \
                     | mechanics <discover [--check] | check> \
                     | assets [--pob <checkout>] [--check] \
                     | gate <plan | collect | evaluate | approve | selftest> ... \
                     | guard --base <sha> --head <sha> --repository <owner/name> --pr <n>>";

fn main() -> Result<()> {
    let root = workspace_root()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let Some(host) = HostProducer::find(&args) {
        return host.run(&root);
    }
    match args.as_slice() {
        ["deps-check"] => deps_check::run(&root),
        ["doc-examples"] => doc_examples::run(&root),
        ["coverage-check", report] => coverage_check::run(&root, Path::new(report)),
        ["pob", "fetch"] => pob::fetch(&root),
        ["numerics-scan", "--check"] => numerics::run(&root, &["--check"]),
        ["harness", "run", script, rest @ ..] => harness::run(&root, script, rest),
        ["harness", "selftest"] => harness::selftest(&root),
        ["crosscheck", "regen", rest @ ..] => crosscheck::regen(&root, rest),
        ["crosscheck", "producers"] => crosscheck::check_producers(&root),
        ["crosscheck", "repro", rest @ ..] => crosscheck::repro::run(&root, rest),
        ["crosscheck", "run", rest @ ..] => crosscheck::run::command(&root, rest),
        ["crosscheck", "live", rest @ ..] => crosscheck::live::run(&root, rest),
        ["crosscheck", "l6", rest @ ..] => crosscheck::l6::run(&root, rest),
        ["crosscheck", "pathing", rest @ ..] => crosscheck::pathing::run(&root, rest),
        ["fixture", "add-build", rest @ ..] => fixture::l5::add_build(&root, rest),
        ["fixture", "check-l5"] => fixture::l5::check(&root),
        ["model-roundtrip", rest @ ..] => model_roundtrip::run(&root, rest),
        ["data", "check"] => data::check(&root),
        ["trace", "aggregate", "--check"] => trace_aggregate::run(&root, &["--check"]),
        ["trace", "mods", rest @ ..] => trace_mods::run(&root, rest),
        ["stages", "scan", "--check"] => stages::run(&root, &["--check"]),
        ["headline-keys", "--check"] => headline_keys::run(&root, &["--check"]),
        ["parser-sections", "--check"] => parser_sections::run(&root, &["--check"]),
        ["parser-handlers", "--check"] => parser_handlers::run(&root, &["--check"]),
        ["parser-handlers", "--list"] => parser_handlers::run(&root, &["--list"]),
        ["codegen", "--check"] => codegen::run(&root, &["--check"]),
        ["class-art", rest @ ..] => class_art::run(&root, rest),
        ["mechanics", "discover", "--check"] => mechanics::run(&root, &["discover", "--check"]),
        ["mechanics", "check"] => mechanics::run(&root, &["check"]),
        ["assets", rest @ ..] => assets::run(&root, rest),
        ["guard", rest @ ..] => tc_gate::guard::run(&root, rest),
        #[cfg(unix)]
        ["gate", rest @ ..] => tc_gate::gate::run(&root, rest),
        _ => bail!("{USAGE}"),
    }
}

fn workspace_root() -> Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .context("xtask manifest directory has no parent")
}
