//! `l0-numerics <repo-root> <kind>`: scores eval kind `l0-numerics` or `l0-helpers` over the
//! numerics corpus under `<repo-root>` and prints one line per function (docs/design/crosscheck.md
//! §14.5). It exits non-zero if a case fails, a helper is unimplemented or the corpus cannot be
//! read.
//!
//! `cargo xtask crosscheck run --kind <kind> --target wasm32` builds it for `wasm32-wasip1` and
//! runs it under Node's WASI, so the functions are scored as WebAssembly.

use std::path::Path;
use std::process::ExitCode;

use tc_crosscheck::numerics::{self, Kind};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, kind] = args.as_slice() else {
        eprintln!("usage: l0-numerics <repo-root> <l0-numerics|l0-helpers>");
        return ExitCode::from(2);
    };
    let Some(kind) = Kind::parse(kind) else {
        eprintln!("l0-numerics: unknown kind {kind:?}");
        return ExitCode::from(2);
    };
    match numerics::score_repo(Path::new(root), kind) {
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
