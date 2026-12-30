//! PLAN M1-13: through oracle mode's `ModSource`, every M1 mod line resolves, and the committed
//! oracle parse table holds exactly those lines and the fixture items' lines besides the L1
//! corpus's synthetic ones.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tc_build::{Build, Limits, Node};
use tc_core::model::{JewelFuncStage, ModValue};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_crosscheck::{Error, data};
use tc_data::{GameData, OracleOrigin, UnsupportedLine};
use tc_item::ItemData;
use tc_modparser::RustModParser;

/// Lua's `%s` class: the ASCII whitespace PoB trims custom-mod lines by.
const LUA_SPACE: [char; 6] = [' ', '\t', '\n', '\x0b', '\x0c', '\r'];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn toml(path: &str) -> toml::Table {
    toml::from_str(&fs::read_to_string(root().join(path)).unwrap()).unwrap()
}

/// The committed data directory of the pin.
fn committed_dir() -> PathBuf {
    let lock = toml("harness/pob.lock.toml");
    let commit = lock["commit"].as_str().unwrap();
    root().join("data").join(format!("pob-{}", &commit[..8]))
}

/// The committed data of the pin.
fn committed() -> GameData {
    data::load_dir(&committed_dir()).unwrap()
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

/// Passes each line to `source` and remembers it.
struct Recording<'s> {
    source: &'s dyn ModSource,
    seen: Mutex<BTreeSet<String>>,
}

impl ModSource for Recording<'_> {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        self.seen.lock().unwrap().insert(line.to_owned());
        self.source.parse(line, budget)
    }
}

/// The ids of the active L4 fixtures.
fn active_fixtures() -> Vec<String> {
    let inventory = toml("tests/crosscheck/fixtures-inventory/fixtures.toml");
    inventory["fixture"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| {
            entry["level"].as_str() == Some("L4") && entry["status"].as_str() == Some("active")
        })
        .map(|entry| entry["id"].as_str().unwrap().to_owned())
        .collect()
}

/// Reads the text of every item each active L4 fixture's saved build holds, as the engine does,
/// and gives the lines that asks `source` for.
fn item_lines(data: &GameData, source: &dyn ModSource) -> BTreeSet<String> {
    let items = ItemData::new(data);
    let recording = Recording {
        source,
        seen: Mutex::new(BTreeSet::new()),
    };
    for id in active_fixtures() {
        let path = root().join(format!("tests/crosscheck/golden/L4/{id}/build.xml"));
        let budget = &mut RequestBudget::default();
        let build = Build::from_xml(&fs::read(path).unwrap(), &Limits::default(), budget).unwrap();
        let Some(saved) = &build.items else {
            continue;
        };
        for item in saved.children.iter().filter_map(|child| match child {
            Node::Element(item) if item.name == "Item" => Some(item),
            _ => None,
        }) {
            let text = item.children.iter().rev().find_map(|child| match child {
                Node::Text(text) => Some(text.as_str()),
                Node::Element(_) => None,
            });
            if let Some(text) = text {
                let limits = tc_item::Limits::default();
                let parsed = tc_item::parse(text, &items, &recording, &limits, budget);
                assert!(
                    matches!(parsed, Ok(_) | Err(tc_item::ItemError::NoBase)),
                    "{id}"
                );
            }
        }
    }
    recording.seen.into_inner().unwrap()
}

/// The inner line of each of `lines` that a radius jewel's `… also grant <line>` function parses
/// in the tree pass.
fn inner_lines(source: &dyn ModSource, lines: &BTreeSet<String>) -> Vec<String> {
    let mut inner = Vec::new();
    for line in lines {
        let answer = source.parse(line, &mut RequestBudget::default()).unwrap();
        for modifier in answer.and_then(|answer| answer.mods).into_iter().flatten() {
            if let ModValue::JewelFunc(func) = &modifier.value
                && &*func.entry == ALSO_GRANT
                && let JewelFuncStage::Called { captures } = &func.stage
                && let Some(Some(line)) = captures.get(1)
            {
                inner.push(line.to_string());
            }
        }
    }
    inner
}

/// The `jewelFuncList` entry whose function parses its captured line.
const ALSO_GRANT: &str = "^(%w+) passive skills in radius also grant (.*)$";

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
fn mod_source_resolves_every_tree_and_fixture_line_and_the_table_holds_no_other_but_synthetic() {
    let data = committed();
    let source = data::mod_source(&data);
    let mut seen = BTreeSet::new();
    for node in data.nodes() {
        resolve_stats(source, &node.stats, &mut seen);
        for option in node.options.iter() {
            resolve_stats(source, &option.stats, &mut seen);
        }
    }
    let fixtures = fixture_lines();
    assert!(!fixtures.is_empty());
    for line in &fixtures {
        resolve(source, line, &mut seen);
    }
    seen.extend(item_lines(&data, source));
    for line in inner_lines(source, &seen) {
        resolve(source, &line, &mut seen);
    }
    for (line, origin) in data.oracle().origins() {
        let walked = matches!(origin, OracleOrigin::Tree | OracleOrigin::Fixture);
        assert_eq!(seen.contains(line), walked, "{line:?} is {origin:?}");
    }
}

#[test]
fn mod_source_line_not_in_the_table_is_unsupported() {
    let data = committed();
    let line = "+5 to Strength (not a PoB line)";
    let answer = data::mod_source(&data).parse(line, &mut RequestBudget::default());
    assert_eq!(answer.unwrap(), None);
    assert_eq!(data.oracle().lookup(line), Err(UnsupportedLine));
}

#[test]
fn load_rules_gives_a_cold_parser_that_answers_a_tree_line_as_pob() {
    let data = committed();
    let rules = data::load_rules(&committed_dir(), &data).unwrap();
    let line = "+.5 to Strength";
    let got = RustModParser::new(&rules).parse(line, &mut RequestBudget::default());
    assert_eq!(got.unwrap().as_ref(), data.oracle().lookup(line).ok());
    let missing = data::load_rules(Path::new("/nonexistent"), &data);
    assert!(matches!(missing, Err(Error::Io { .. })), "{missing:?}");
}
