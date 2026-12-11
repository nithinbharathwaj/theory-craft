//! The `tc` binary. Today it only serves `tc eval --protocol 1`, the candidate the crosscheck gate
//! runs in its sandbox, with the staged inputs at `/in`.

use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::process::ExitCode;

use tc_cli::eval;

const USAGE: &str = "usage: tc eval --protocol 1";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let eval_args = ["eval", "--protocol", "1"].map(OsStr::new);
    if !args.iter().map(|arg| arg.as_os_str()).eq(eval_args) {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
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
