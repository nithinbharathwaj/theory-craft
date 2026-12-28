#![no_main]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_data::{GameData, ParserTables};
use tc_modparser::Error;
use tc_modparser::fuzzing::Parser;

// The input is one mod line; invalid UTF-8 is replaced, as a caller decoding bytes would. The
// rules are the committed ones of the pin, compiled once before the first input, outside its
// timeout.
//
// Oracle: no panic, and the cache answers and charges as the cold parse does, so both run out of
// the same small budget or neither does. A full intern namespace is the one exception: it depends
// on what the process interned before, and a cached answer interns nothing.
static PARSER: LazyLock<Parser> = LazyLock::new(parser);

#[expect(
    clippy::expect_used,
    reason = "without the committed rules nothing is fuzzed"
)]
fn parser() -> Parser {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let lock = fs::read_to_string(repo.join(tc_data::POB_LOCK)).expect("the pin is committed");
    let name = tc_data::locked_data_dir(&lock).expect("the pin names a commit");
    let dir = repo.join("data").join(name);
    let mut files = BTreeMap::new();
    read_files(&dir, &dir, &mut files);
    let file = |path: &str| files.get(path).map(Vec::as_slice);
    let data = GameData::load(file("manifest.json").unwrap_or_default(), file)
        .expect("the committed game data loads");
    let tables = ParserTables::load(data.manifest(), file).expect("the committed tables load");
    Parser::new(&data, tables).expect("the committed rules compile")
}

fn read_files(root: &Path, dir: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    for path in entries.map(|entry| entry.path()) {
        if path.is_dir() {
            read_files(root, &path, files);
        } else if let (Ok(name), Ok(bytes)) = (path.strip_prefix(root), fs::read(&path)) {
            files.insert(name.to_string_lossy().into_owned(), bytes);
        }
    }
}

fn budget() -> RequestBudget {
    let limits = (BudgetLimits::default())
        .with(Counter::Iterations, 1 << 20)
        .with(Counter::Memory, 1 << 24);
    RequestBudget::new(limits)
}

fn used(budget: &RequestBudget) -> [u64; 7] {
    Counter::ALL.map(|counter| budget.used(counter))
}

fuzz_target!(init: { LazyLock::force(&PARSER); }, |data: &[u8]| {
    let line = String::from_utf8_lossy(data);
    let cold_budget = &mut budget();
    let cold = PARSER.parse_cold(&line, cold_budget);
    for _ in 0..2 {
        let warm_budget = &mut budget();
        let warm = PARSER.parse_cached(&line, warm_budget);
        #[expect(clippy::panic, reason = "a broken oracle is the crash to report")]
        match (&cold, &warm) {
            (Ok(want), Ok(got)) if want == got && used(cold_budget) == used(warm_budget) => {}
            (Err(Error::Budget(_)), Err(Error::Budget(_)))
            | (Err(Error::Intern(_)), _)
            | (_, Err(Error::Intern(_))) => {}
            _ => panic!("{line:?}: cold {cold:?}, cached {warm:?}"),
        }
    }
});
