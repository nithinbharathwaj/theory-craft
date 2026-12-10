//! `l0-numerics <repo-root>`: scores the numerics corpus under `<repo-root>` and prints one line
//! per function (docs/design/crosscheck.md §14.5). It exits non-zero if a case fails or the corpus
//! cannot be read.
//!
//! `cargo xtask crosscheck run --kind l0-numerics --target wasm32` builds it for `wasm32-wasip1`
//! and runs it under Node's WASI, so the primitives are scored as WebAssembly.

use std::path::Path;
use std::process::ExitCode;

use tc_crosscheck::numerics;

fn main() -> ExitCode {
    let Some(root) = std::env::args().nth(1) else {
        eprintln!("usage: l0-numerics <repo-root>");
        return ExitCode::from(2);
    };
    match numerics::score_repo(Path::new(&root)) {
        Ok(scores) => {
            print!("{}", numerics::report(&scores));
            if numerics::failed(&scores) == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(err) => {
            eprintln!("l0-numerics: {err}");
            ExitCode::FAILURE
        }
    }
}
