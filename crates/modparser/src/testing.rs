//! Hand tables and answers for the unit tests.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, OneOrList};
use tc_core::{ParseResult, RequestBudget};
use tc_data::{Form, Fragment, GameData, HandlerRef, NameEntry, ParserTables};
use tc_luapat::Search;

use crate::Rules;
use crate::handlers::GemData;
use crate::pipeline::{Order, parse_mod};
use crate::table::CompiledTable;

pub(crate) fn table<V>(entries: Vec<(&str, V)>, search: Search) -> CompiledTable<V> {
    let entries: BTreeMap<Box<str>, V> = (entries.into_iter())
        .map(|(pattern, value)| (pattern.into(), value))
        .collect();
    CompiledTable::new(entries, search).unwrap()
}

pub(crate) fn fragment(flags: u64) -> Fragment {
    Fragment {
        flags: ModFlags::from_bits_retain(flags),
        ..Fragment::default()
    }
}

pub(crate) fn name(text: &str) -> NameEntry {
    NameEntry {
        names: OneOrList::One(ModName::from_pob(text)),
        fragment: Fragment::default(),
    }
}

pub(crate) fn function() -> HandlerRef {
    HandlerRef {
        key: "parser:x".into(),
        site: "Modules/ModParser.lua:1".into(),
        last_line: 1,
        source_digest: "0123456789abcdef".into(),
        upvalues: Box::default(),
    }
}

pub(crate) fn list_mod(name: &str, kind: ModKind, value: ModValue) -> Modifier {
    Modifier {
        name: ModName::from_pob(name),
        kind,
        value,
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::default(),
    }
}

/// Two forms, two mod names and a skill name that overlaps one of them.
pub(crate) fn rules() -> Rules {
    let mut rules = Rules::compile(ParserTables::default(), GemData::default())
        .unwrap()
        .0;
    rules.forms = table(
        vec![
            ("^(%d+)%% increased", Form::Inc),
            ("^you have ", Form::Flag),
        ],
        Search::Pattern,
    );
    let names = vec![
        ("fire damage", name("FireDamage")),
        ("damage", name("Damage")),
    ];
    rules.mod_names = table(names, Search::Plain);
    rules.skill_names = table(vec![("fire", fragment(1))], Search::Pattern);
    rules
}

pub(crate) fn parse(rules: &Rules, text: &str) -> Option<ParseResult> {
    parse_mod(rules, text, Order::First, &mut RequestBudget::default()).unwrap()
}

pub(crate) fn answer(mods: Option<Vec<Modifier>>, extra: Option<&str>) -> Option<ParseResult> {
    let extra = extra.map(Box::from);
    Some(ParseResult { mods, extra })
}

fn read_files(dir: &Path, prefix: &str, files: &mut BTreeMap<String, Vec<u8>>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = format!("{prefix}{}", entry.file_name().to_str().unwrap());
        if entry.file_type().unwrap().is_dir() {
            read_files(&entry.path(), &format!("{name}/"), files);
        } else {
            files.insert(name, fs::read(entry.path()).unwrap());
        }
    }
}

/// The committed data files of the pin, by path under `data/pob-868135ae/`.
pub(crate) fn committed_files() -> BTreeMap<String, Vec<u8>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/pob-868135ae");
    let mut files = BTreeMap::new();
    read_files(&dir, "", &mut files);
    files
}

/// The game data and parser tables of `files`.
pub(crate) fn load(files: &BTreeMap<String, Vec<u8>>) -> (GameData, ParserTables) {
    let file = |path: &str| files.get(path).map(Vec::as_slice);
    let data = GameData::load(&files["manifest.json"], file).unwrap();
    let tables = ParserTables::load(data.manifest(), file).unwrap();
    (data, tables)
}
