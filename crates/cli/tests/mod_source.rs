//! The `tc` commands get the oracle parse table of the committed data as their `ModSource`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use tc_core::RequestBudget;
use tc_core::canon::{self, CanonValue};

#[test]
fn mod_source_answers_from_the_committed_oracle_table() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lock = std::fs::read_to_string(repo.join(tc_data::POB_LOCK)).unwrap();
    let dir = repo
        .join("data")
        .join(tc_data::locked_data_dir(&lock).unwrap());
    let data = tc_crosscheck::data::load_dir(&dir).unwrap();
    let source = tc_cli::mod_source(&data);
    let mut budget = RequestBudget::default();
    let spirit = source.parse("+30 to Spirit", &mut budget).unwrap().unwrap();
    let mods: Vec<String> = spirit
        .mods
        .unwrap()
        .iter()
        .map(|m| canon::encode(&CanonValue::from(m)))
        .collect();
    let want = r#"{"flags":0,"keywordFlags":0,"name":"Spirit","type":"BASE","value":30}"#;
    assert_eq!(mods, [want]);
    assert_eq!(spirit.extra, None);
    assert_eq!(source.parse("+30 to spirit", &mut budget).unwrap(), None);
}
