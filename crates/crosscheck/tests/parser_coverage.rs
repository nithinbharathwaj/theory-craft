//! The committed registry coverage report is the one the committed tables and handlers give.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};

use tc_crosscheck::data;
use tc_crosscheck::l1_parser::{SECTIONS, sections};
use tc_crosscheck::parser_coverage::{DIR, render};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

tc_crosscheck::at_pin!(render_committed_report_is_current);
fn render_committed_report_is_current() {
    let dir = data::committed_dir(&root()).unwrap();
    let rules = data::load_rules(&dir, &data::load_dir(&dir).unwrap()).unwrap();
    let text = fs::read_to_string(root().join(SECTIONS)).unwrap();
    let coverage = rules.handler_coverage(&sections(&text).unwrap()).unwrap();
    let files = render(&coverage, &text).unwrap();
    let mut committed: Vec<String> = fs::read_dir(root().join(DIR))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    committed.sort();
    let mut names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    names.sort();
    assert_eq!(committed, names, "run `cargo xtask parser-handlers`");
    for file in &files {
        let text = fs::read_to_string(root().join(DIR).join(&file.name)).unwrap();
        assert_eq!(
            text, file.text,
            "{}: run `cargo xtask parser-handlers`",
            file.name
        );
    }
}
