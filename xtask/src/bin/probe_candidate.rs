//! The probe candidate of `cargo xtask gate selftest`: `xtask::gate::probes::candidate`.

#![forbid(unsafe_code)]

use anyhow::Result;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    xtask::gate::probes::candidate::run(&args)
}
