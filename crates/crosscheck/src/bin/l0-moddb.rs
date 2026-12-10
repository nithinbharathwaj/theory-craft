//! `l0-moddb <repo-root>`: scores eval kind `l0-moddb` over the L0 ModDB corpus under
//! `<repo-root>` and prints one line per slice group (docs/design/crosscheck.md §14.5). It exits
//! non-zero if a record fails or the corpus cannot be read.
//!
//! `cargo xtask crosscheck run --kind l0-moddb --target wasm32` builds it for `wasm32-wasip1` and
//! runs it under Node's WASI, so the ModDB is replayed as WebAssembly.

use std::path::Path;
use std::process::ExitCode;

use tc_crosscheck::l0_moddb;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root] = args.as_slice() else {
        eprintln!("usage: l0-moddb <repo-root>");
        return ExitCode::from(2);
    };
    match l0_moddb::score_repo(Path::new(root)) {
        Ok(scores) => {
            print!("{}", l0_moddb::report(&scores));
            if l0_moddb::failed(&scores) == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(err) => {
            eprintln!("l0-moddb: {err}");
            ExitCode::FAILURE
        }
    }
}
