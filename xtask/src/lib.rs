//! Repository checks behind `cargo xtask`; a library so integration tests can drive them.

#![forbid(unsafe_code)]

pub mod assets;
pub mod class_art;
pub mod codegen;
pub mod crosscheck;
pub mod data;
pub mod deps_check;
pub mod doc_examples;
pub mod fixture;
pub mod freshness;
pub mod harness;
pub mod headline_keys;
pub mod mechanics;
pub mod model_roundtrip;
pub mod numerics;
pub mod parser_handlers;
pub mod parser_sections;
pub mod pob;
pub mod schema;
pub mod stages;
pub mod trace_aggregate;
pub mod trace_mods;
mod traces;

pub use tc_gate::{coverage_check, flags, git, process};

/// The sha256 of `bytes`, as 64 lowercase hex digits.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
