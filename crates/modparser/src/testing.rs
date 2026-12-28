//! Hand tables and answers for the unit tests.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use tc_core::calc::pob_math::lua::tostring;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{
    HiddenTags, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, OneOrList,
};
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
        hidden_tags: HiddenTags::default(),
        source_slot: None,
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

/// `answer` as PoB's ModCache holds it: `writeLuaTable` writes every number but `math.huge`
/// with `tostring`, 14 significant digits, and the cache loads it back
/// (`Modules/Common.lua:440`, `Modules/Main.lua:313` @ 868135ae).
pub(crate) fn through_modcache(answer: &ParseResult) -> ParseResult {
    fn round(value: CanonValue) -> CanonValue {
        match value {
            CanonValue::Number(number) if number.is_finite() => {
                CanonValue::Number(tostring(number).parse().expect("tostring writes a number"))
            }
            CanonValue::Array(items) => CanonValue::Array(items.into_iter().map(round).collect()),
            CanonValue::Object(fields) => CanonValue::Object(
                (fields.into_iter())
                    .map(|(key, value)| (key, round(value)))
                    .collect(),
            ),
            other => other,
        }
    }
    let cached = |modifier: &Modifier| {
        Modifier::try_from(&round(CanonValue::from(modifier))).expect("a rounded mod decodes")
    };
    ParseResult {
        mods: (answer.mods.as_ref()).map(|mods| mods.iter().map(cached).collect()),
        extra: answer.extra.clone(),
    }
}

/// Whether `got` is PoB's answer `pob` under crosscheck §9.3: the `func` of a `JewelFunc` mod's
/// value compares by its `$fn` site, its key set aside.
pub(crate) fn same_answer(pob: &ParseResult, got: &ParseResult) -> bool {
    fn compared(answer: &ParseResult) -> (Option<Vec<CanonValue>>, Option<&str>) {
        let mods = (answer.mods.as_ref()).map(|mods| {
            mods.iter()
                .map(|modifier| without_jewel_key(modifier.into()))
                .collect()
        });
        (mods, answer.extra.as_deref())
    }
    fn without_jewel_key(mut modifier: CanonValue) -> CanonValue {
        let field = |name: &str| CanonKey::Str(name.to_owned());
        if let CanonValue::Object(fields) = &mut modifier
            && fields.get(&field("name")) == Some(&CanonValue::Str("JewelFunc".to_owned()))
            && let Some(CanonValue::Object(value)) = fields.get_mut(&field("value"))
            && let Some(CanonValue::Function { key, .. }) = value.get_mut(&field("func"))
        {
            key.clear();
        }
        modifier
    }
    compared(pob) == compared(got)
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

/// The committed data files of the pin, by path under its data directory.
pub(crate) fn committed_files() -> BTreeMap<String, Vec<u8>> {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lock = fs::read_to_string(repo.join(tc_data::POB_LOCK)).unwrap();
    let dir = repo
        .join("data")
        .join(tc_data::locked_data_dir(&lock).unwrap());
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

/// The oracle lines of `files`.
pub(crate) fn oracle_lines(files: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let (_, oracle) = files
        .iter()
        .find(|(path, _)| path.starts_with("oracle/"))
        .unwrap();
    (oracle.split(|&byte| byte == b'\n'))
        .filter(|record| !record.is_empty())
        .map(|record| {
            let CanonValue::Object(fields) = canon::decode(record).unwrap() else {
                panic!("oracle record is not an object");
            };
            let Some(CanonValue::Str(line)) = fields.get(&CanonKey::Str("line".into())) else {
                panic!("oracle record has no line");
            };
            line.to_string()
        })
        .collect()
}

#[test]
fn through_modcache_rounds_every_finite_number_to_14_significant_digits() {
    let third = list_mod("Life", ModKind::Base, ModValue::Number(5.0 / 3.0));
    let huge = list_mod("Mana", ModKind::Base, ModValue::Number(f64::INFINITY));
    let got = through_modcache(&ParseResult {
        mods: Some(vec![third, huge.clone()]),
        extra: Some(" x".into()),
    });
    let rounded = list_mod("Life", ModKind::Base, ModValue::Number(1.666_666_666_666_7));
    assert_eq!(got.mods, Some(vec![rounded, huge]));
    assert_eq!(got.extra.as_deref(), Some(" x"));
}

#[test]
fn same_answer_compares_a_jewel_func_by_site_and_type_not_key() {
    use tc_core::model::{JewelFunc, JewelFuncKind, JewelFuncStage};

    let ours = |name: &str, kind, site: &str| {
        let value = JewelFunc {
            kind,
            stage: JewelFuncStage::Entry,
            entry: "x".into(),
            site: site.into(),
        };
        let jewel = list_mod(name, ModKind::List, ModValue::JewelFunc(Box::new(value)));
        ParseResult {
            mods: Some(vec![jewel]),
            extra: None,
        }
    };
    let pob = |name: &str| {
        let text = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"LIST","value":{{"func":{{"$fn":"M.lua:1","key":"l1:a/value/func"}},"type":"Other"}}}}"#
        );
        let modifier = Modifier::try_from(&tc_core::canon::decode(text.as_bytes()).unwrap());
        ParseResult {
            mods: Some(vec![modifier.unwrap()]),
            extra: None,
        }
    };
    let jewel = |kind, site| ours("JewelFunc", kind, site);
    assert!(same_answer(
        &pob("JewelFunc"),
        &jewel(JewelFuncKind::Other, "M.lua:1")
    ));
    assert!(!same_answer(
        &pob("JewelFunc"),
        &jewel(JewelFuncKind::Other, "M.lua:2")
    ));
    assert!(!same_answer(
        &pob("JewelFunc"),
        &jewel(JewelFuncKind::Threshold, "M.lua:1")
    ));
    let extra = ours("ExtraJewelFunc", JewelFuncKind::Other, "M.lua:1");
    assert!(!same_answer(&pob("ExtraJewelFunc"), &extra));
}
