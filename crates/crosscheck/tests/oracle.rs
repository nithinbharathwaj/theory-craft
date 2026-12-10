//! PLAN M1-13: through oracle mode's `ModSource`, every M1 mod line resolves, and the committed
//! oracle parse table holds exactly those lines.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_crosscheck::data;
use tc_data::{GameData, NodeOptions, UnsupportedLine};

/// Lua's `%s` class: the ASCII whitespace PoB trims custom-mod lines by.
const LUA_SPACE: [char; 6] = [' ', '\t', '\n', '\x0b', '\x0c', '\r'];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn toml(path: &str) -> toml::Table {
    toml::from_str(&fs::read_to_string(root().join(path)).unwrap()).unwrap()
}

/// The committed data directory of the pin.
fn committed() -> GameData {
    let lock = toml("harness/pob.lock.toml");
    let commit = lock["commit"].as_str().unwrap();
    data::load_dir(&root().join("data").join(format!("pob-{}", &commit[..8]))).unwrap()
}

/// Resolves `line`, which must be in the table, and remembers it.
fn resolve(source: &dyn ModSource, line: &str, seen: &mut BTreeSet<String>) -> ParseResult {
    let answer = source.parse(line, &mut RequestBudget::default()).unwrap();
    seen.insert(line.to_owned());
    answer.unwrap_or_else(|| panic!("{line:?} is not in the oracle table"))
}

fn fully_parsed(answer: &ParseResult) -> bool {
    answer.mods.is_some() && answer.extra.is_none()
}

/// Resolves the lines PoB's `PassiveTreeClass:ProcessStats` parses for `stats`: each line it
/// reaches, and for one PoB does not fully parse, that line joined with the following ones, up to
/// the first join that parses, whose lines are then skipped.
fn resolve_stats(source: &dyn ModSource, stats: &[Box<str>], seen: &mut BTreeSet<String>) {
    let mut i = 0;
    while i < stats.len() {
        let mut next = i + 1;
        if !fully_parsed(&resolve(source, &stats[i], seen)) {
            for end in i + 1..stats.len() {
                if fully_parsed(&resolve(source, &stats[i..=end].join(" "), seen)) {
                    next = end + 1;
                    break;
                }
            }
        }
        i = next;
    }
}

/// The non-blank custom-mod lines of the active L4 fixtures, trimmed as PoB's `ConfigTab` trims
/// them; none holds a colour escape, which PoB would also strip.
fn fixture_lines() -> BTreeSet<String> {
    let inventory = toml("tests/crosscheck/fixtures-inventory/fixtures.toml");
    let active = inventory["fixture"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| {
            entry["level"].as_str() == Some("L4") && entry["status"].as_str() == Some("active")
        });
    let mut lines = BTreeSet::new();
    for entry in active {
        let id = entry["id"].as_str().unwrap();
        let fixture = toml(&format!("tests/crosscheck/fixtures/L4/{id}.toml"));
        let text = fixture["config"]["custom_mods"].as_str().unwrap();
        for line in text
            .split('\n')
            .map(|line| line.trim_matches(LUA_SPACE))
            .filter(|line| !line.is_empty())
        {
            assert!(!line.contains('^'), "{id}: {line:?} holds an escape");
            lines.insert(line.to_owned());
        }
    }
    lines
}

#[test]
fn mod_source_resolves_every_tree_and_fixture_line_and_the_table_holds_no_other() {
    let data = committed();
    let source = data::mod_source(&data);
    let mut seen = BTreeSet::new();
    for node in data.nodes() {
        resolve_stats(source, &node.stats, &mut seen);
        let options: Vec<_> = match &node.options {
            NodeOptions::Choices(options) => options.iter().collect(),
            NodeOptions::Switchable(named) => named.iter().map(|(_, option)| option).collect(),
            NodeOptions::None => Vec::new(),
            _ => panic!("node {}: unknown options form", node.id),
        };
        for option in options {
            resolve_stats(source, &option.stats, &mut seen);
        }
    }
    let fixtures = fixture_lines();
    assert!(!fixtures.is_empty());
    for line in &fixtures {
        resolve(source, line, &mut seen);
    }
    assert_eq!(seen.len(), data.oracle().len());
}

#[test]
fn mod_source_line_not_in_the_table_is_unsupported() {
    let data = committed();
    let line = "+5 to Strength (not a PoB line)";
    let answer = data::mod_source(&data).parse(line, &mut RequestBudget::default());
    assert_eq!(answer.unwrap(), None);
    assert_eq!(data.oracle().lookup(line), Err(UnsupportedLine));
}
