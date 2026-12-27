//! The `tc` binary:
//!
//! - `tc eval --protocol 1` serves the candidate the crosscheck gate runs in its sandbox, with
//!   the staged inputs at `/in`;
//! - `tc calc [--mods oracle|parser] <xml|code|fixture-id>` prints a build's player output and
//!   diagnostics, with mod lines parsed by PoB (the default) or by our parser;
//! - `tc diff <fixture-id>` prints an L4 fixture's records and their attribution.
//!
//! `calc` and `diff` read the theory-craft checkout at or above the current directory. The exit
//! code is 0 on success, 1 when a command fails, 2 for a usage error, 3 when `tc diff` finds
//! a divergence and 4 when no oracle slice scores its fixture.

use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use tc_cli::calc::{self, BuildInput};
use tc_cli::diff::{self, Verdict};
use tc_cli::workspace::Workspace;
use tc_cli::{CliError, Mods, eval, mod_source};
use tc_modparser::RustModParser;

const USAGE: &str = "usage: tc eval --protocol 1 | tc calc [--mods oracle|parser] \
                     <xml|code|fixture-id> | tc diff <fixture-id>";

/// The exit code of a `tc diff` that finds a divergence.
const DIVERGED: u8 = 3;

/// The exit code of a `tc diff` whose fixture no oracle slice scores.
const NOT_COMPARED: u8 = 4;

fn main() -> ExitCode {
    let args: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect()
    {
        Ok(args) => args,
        Err(_) => return usage(),
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["eval", "--protocol", "1"] => serve(),
        ["calc", input] => report("calc", run_calc(Mods::Oracle, input)),
        ["calc", "--mods", mods, input] => match Mods::parse(mods) {
            Some(mods) => report("calc", run_calc(mods, input)),
            None => usage(),
        },
        ["diff", fixture] => report("diff", run_diff(fixture)),
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn serve() -> ExitCode {
    match eval::serve(
        Path::new(eval::INPUTS),
        &mut io::stdin().lock(),
        &mut io::stdout().lock(),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("tc eval: {err}");
            ExitCode::FAILURE
        }
    }
}

fn workspace() -> Result<Workspace, CliError> {
    let cwd = std::env::current_dir().map_err(|source| CliError::Io {
        path: ".".into(),
        source,
    })?;
    Workspace::discover(&cwd)
}

fn run_calc(mods: Mods, input: &str) -> Result<(String, ExitCode), CliError> {
    let workspace = workspace()?;
    let input = BuildInput::resolve(input, &workspace)?;
    let data = workspace.data()?;
    let calculation = match mods {
        Mods::Oracle => calc::run(&input, &data, mod_source(&data))?,
        Mods::Parser => {
            let rules = workspace.rules(&data)?;
            calc::run(&input, &data, &RustModParser::new(&rules))?
        }
    };
    Ok((calc::render(&calculation)?, ExitCode::SUCCESS))
}

fn run_diff(fixture: &str) -> Result<(String, ExitCode), CliError> {
    let workspace = workspace()?;
    workspace.fixture(fixture)?;
    let diff = diff::run(&workspace, &workspace.data()?, fixture)?;
    let code = match diff.verdict() {
        Verdict::Matches => ExitCode::SUCCESS,
        Verdict::Diverges => ExitCode::from(DIVERGED),
        Verdict::NotCompared => ExitCode::from(NOT_COMPARED),
    };
    Ok((diff.to_string(), code))
}

/// Prints the command's report and returns its exit code, or prints its error with every
/// source and fails.
fn report(command: &str, result: Result<(String, ExitCode), CliError>) -> ExitCode {
    match result {
        Ok((text, code)) => match io::stdout().lock().write_all(text.as_bytes()) {
            Ok(()) => code,
            Err(err) => {
                eprintln!("tc {command}: writing the report: {err}");
                ExitCode::FAILURE
            }
        },
        Err(err) => {
            eprintln!("tc {command}: {}", err.chain());
            ExitCode::FAILURE
        }
    }
}
