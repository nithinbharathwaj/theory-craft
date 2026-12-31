//! The committed registry coverage report is the one the committed tables and handlers give.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;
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
    let rendered: BTreeMap<String, String> = (render(&coverage, &text).unwrap().into_iter())
        .map(|file| (file.name, file.text))
        .collect();
    assert_eq!(committed(), rendered, "run `cargo xtask parser-handlers`");
}

fn committed() -> BTreeMap<String, String> {
    (fs::read_dir(root().join(DIR)).unwrap())
        .map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            let text = fs::read_to_string(root().join(DIR).join(&name)).unwrap();
            (name, text)
        })
        .collect()
}
