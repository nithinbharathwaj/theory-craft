//! The `tc` binary:
//!
//! - `tc eval --protocol 1` serves the candidate the crosscheck gate runs in its sandbox, with
//!   the staged inputs at `/in`;
//! - `tc calc <xml|code|fixture-id>` prints a build's player output and diagnostics.
//!
//! `calc` reads the theory-craft checkout at or above the current directory. The exit code is 0
//! on success, 1 when a command fails and 2 for a usage error.

use std::error::Error;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use tc_cli::calc::{self, BuildInput};
use tc_cli::workspace::Workspace;
use tc_cli::{CliError, eval};

const USAGE: &str = "usage: tc eval --protocol 1 | tc calc <xml|code|fixture-id>";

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
        ["calc", input] => report("calc", run_calc(input)),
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

fn run_calc(input: &str) -> Result<(String, ExitCode), CliError> {
    let workspace = workspace()?;
    let input = BuildInput::resolve(input, &workspace)?;
    let calculation = calc::run(&input, &workspace.data()?)?;
    Ok((calc::render(&calculation)?, ExitCode::SUCCESS))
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
            let mut message = format!("tc {command}: {err}");
            let mut source = err.source();
            while let Some(cause) = source {
                message.push_str(&format!(": {cause}"));
                source = cause.source();
            }
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
