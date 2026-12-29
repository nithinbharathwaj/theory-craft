//! Eval kind `l1-parser`: hand records of committed lines scored by the cold parser over the
//! committed parser tables, and the self-test that an oracle-only line fails (crosscheck §9.7).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde_json::{Value, json};
use tc_core::budget::Counter;
use tc_core::canon;
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_crosscheck::l1_parser::{SECTIONS, Scores, Tally, errored, report, score, sections, wrong};
use tc_crosscheck::{Error, data};
use tc_data::OracleModSource;
use tc_modparser::{ORACLE_FALLBACK, Rules, RustModParser};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let dir = root().join("data/pob-868135ae");
    data::load_rules(&dir, &data::load_dir(&dir).unwrap()).unwrap()
});

static SECTION_LINES: LazyLock<Vec<(u64, u64)>> =
    LazyLock::new(|| sections(&fs::read_to_string(root().join(SECTIONS)).unwrap()).unwrap());

const STRENGTH: &str = "+.5 to Strength";

fn strength_mods() -> Value {
    json!([{"flags": 0, "keywordFlags": 0, "name": "Str", "type": "BASE", "value": 0.5}])
}

fn life_mods() -> Value {
    json!([{"flags": 0, "keywordFlags": 0, "name": "Life", "type": "BASE", "value": 1}])
}

fn record(line: &str, mods: &Value) -> Value {
    json!({"id": "0", "line": line, "origin": ["tree"], "mods": mods, "extra": null,
        "special_pattern": null, "form": "BASE"})
}

fn scored(records: &[Value]) -> Scores {
    let text = records.iter().map(|r| format!("{r}\n")).collect::<String>();
    let mut scores = Scores::default();
    let parser = RustModParser::new(&RULES);
    score(&text, &parser, RULES.tables(), &SECTION_LINES, &mut scores).unwrap();
    scores
}

/// A source that answers no line, or ends every request.
struct Silent(Option<Counter>);

impl ModSource for Silent {
    fn parse(
        &self,
        _: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        match self.0 {
            Some(counter) => Err(budget.exceeded(counter).into()),
            None => Ok(None),
        }
    }
}

fn tally(pass: usize, divergence: usize, unanswered: usize, wrong: usize) -> Tally {
    Tally {
        pass,
        divergence,
        unanswered,
        errored: 0,
        wrong,
    }
}

#[test]
fn score_passes_pob_s_answer_and_fails_a_wrong_one() {
    let scores = scored(&[
        record(STRENGTH, &strength_mods()),
        record(STRENGTH, &life_mods()),
    ]);
    assert_eq!(scores.overall, tally(1, 0, 0, 1));
    assert_eq!(scores.wrong, [STRENGTH]);
    assert_eq!(wrong(&scores), 1);
}

#[test]
fn score_counts_the_uncached_answer_and_a_tie_result_as_divergences() {
    let answer = json!({"mods": strength_mods(), "extra": null});
    let other = json!({"mods": life_mods(), "extra": null});
    let mut uncached = record(STRENGTH, &life_mods());
    uncached["uncached"] = answer.clone();
    let mut tied = record(STRENGTH, &strength_mods());
    tied["order_dependent"] = json!(true);
    tied["tie_results"] = json!([other, answer]);
    let mut untied = record(STRENGTH, &strength_mods());
    untied["order_dependent"] = json!(true);
    untied["tie_results"] = json!([other]);
    let scores = scored(&[uncached, tied, untied]);
    assert_eq!(scores.overall, tally(0, 2, 0, 1));
}

/// The self-test of crosscheck §9.7: a line only the oracle table answers, which our parser
/// answers as PoB's "no form", without a mod list, scores `FAIL` in parser mode, and no fallback
/// is compiled in.
#[test]
fn score_fails_an_oracle_only_line_and_the_fallback_is_compiled_out() {
    const { assert!(!ORACLE_FALLBACK) };
    let line = "Zz oracle-only line";
    let oracle = format!(
        r#"{{"line":"{line}","mods":{},"origin":"tree"}}"#,
        life_mods()
    );
    let oracle = OracleModSource::from_records(&[canon::decode(oracle.as_bytes()).unwrap()]);
    let answer = oracle.unwrap().parse(line, &mut RequestBudget::default());
    assert!(answer.unwrap().unwrap().mods.is_some());
    let scores = scored(&[record(line, &life_mods())]);
    assert_eq!(scores.overall, tally(0, 0, 0, 1));
    assert_eq!(scores.wrong, [line]);
}

#[test]
fn score_groups_by_origin_form_special_and_case() {
    let ring = json!([{"flags": 0, "keywordFlags": 0, "name": "AdditionalRingSlot",
        "type": "FLAG", "value": true}]);
    let bounty = json!([{"flags": 0, "keywordFlags": 0, "name": "ExtraSkill", "type": "LIST",
        "value": {"level": 20, "skillId": "SupportLifeFlaskPlayer"}}]);
    let mut ring = record("+1 Ring Slot", &ring);
    ring["special_pattern"] = json!("^%+1 ring slot$");
    ring["form"] = json!(null);
    let mut bounty = record("Grants Skill: Level 20 Life Bounty", &bounty);
    bounty["special_pattern"] = json!("^grants skill: level (%d+) (.+)$");
    bounty["form"] = json!(null);
    bounty["origin"] = json!(["gem", "unique"]);
    let mut synthetic = record(STRENGTH, &strength_mods());
    synthetic["origin"] = json!(["synthetic"]);
    synthetic["case"] = json!("no_match");
    synthetic["candidates"] = json!([]);
    let scores = scored(&[ring, bounty, synthetic]);
    let names = |rows: &std::collections::BTreeMap<String, Tally>| -> Vec<String> {
        rows.keys().cloned().collect()
    };
    assert_eq!(scores.overall, tally(3, 0, 0, 0));
    assert_eq!(
        names(&scores.origins),
        ["gem", "synthetic", "tree", "unique"]
    );
    assert_eq!(names(&scores.forms), ["BASE", "none"]);
    assert_eq!(scores.forms["none"], tally(2, 0, 0, 0));
    let groups = ["M2-17 extra_skill_conversion_crit", "none", "static"];
    assert_eq!(names(&scores.groups), groups);
    assert_eq!(names(&scores.cases), ["no_match"]);
}

fn scored_by(source: &dyn ModSource) -> Scores {
    let text = format!("{}\n", record(STRENGTH, &strength_mods()));
    let mut scores = Scores::default();
    score(&text, source, RULES.tables(), &SECTION_LINES, &mut scores).unwrap();
    scores
}

#[test]
fn score_counts_a_line_without_an_answer_as_unanswered() {
    let scores = scored_by(&Silent(None));
    assert_eq!(scores.overall, tally(0, 0, 1, 0));
    assert_eq!(
        (scores.unanswered.as_slice(), errored(&scores)),
        (&[STRENGTH.to_owned()][..], 0)
    );
    let report = report(&scores);
    assert_eq!(report.lines().last(), Some("none: +.5 to Strength"));
}

#[test]
fn score_counts_a_line_whose_request_fails_as_errored_not_unanswered() {
    let scores = scored_by(&Silent(Some(Counter::Memory)));
    let want = Tally {
        errored: 1,
        ..Tally::default()
    };
    assert_eq!(scores.overall, want);
    assert_eq!(errored(&scores), 1);
    assert!(scores.unanswered.is_empty());
    let report = report(&scores);
    let last = report.lines().last().unwrap();
    assert!(last.starts_with("error: +.5 to Strength: "), "{last}");
    let overall = report.lines().nth(1).unwrap();
    assert!(overall.ends_with("      0      1      0"), "{overall}");
}

#[test]
fn score_rejects_a_malformed_record_or_mod() {
    let mut scores = Scores::default();
    for text in [
        "{\n",
        &format!("{}\n", record(STRENGTH, &json!([{"name": 1}]))),
    ] {
        let parser = RustModParser::new(&RULES);
        let got = score(text, &parser, RULES.tables(), &SECTION_LINES, &mut scores);
        assert!(matches!(got, Err(Error::Invalid { .. })), "{got:?}");
    }
}

#[test]
fn report_prints_each_row_with_its_pass_share_and_the_wrong_lines() {
    let scores = scored(&[
        record(STRENGTH, &strength_mods()),
        record(STRENGTH, &life_mods()),
        record("Zz oracle-only line", &life_mods()),
    ]);
    let report = report(&scores);
    let lines: Vec<&str> = report.lines().collect();
    let row = |name: &str, cells: &str| format!("{name:<40} {cells}");
    assert_eq!(
        lines,
        [
            row(
                "row",
                "records    pass   pass % diverg   none  error  wrong"
            )
            .as_str(),
            &row(
                "overall",
                "      3       1   33.33%      0      0      0      2"
            ),
            &row(
                "origin tree",
                "      3       1   33.33%      0      0      0      2"
            ),
            &row(
                "form BASE",
                "      3       1   33.33%      0      0      0      2"
            ),
            &row(
                "group none",
                "      3       1   33.33%      0      0      0      2"
            ),
            "wrong: +.5 to Strength",
            "wrong: Zz oracle-only line",
        ]
    );
}

#[test]
fn sections_reads_the_first_and_last_line_of_each_section() {
    let text =
        "[[section]]\ntitle = \"a\"\nfirst = 1\nlast = 2\n\n[[section]]\nfirst = 3\nlast = 9\n";
    assert_eq!(sections(text).unwrap(), [(1, 2), (3, 9)]);
    assert!(matches!(
        sections("section = 1"),
        Err(Error::Invalid { .. })
    ));
    assert_eq!(SECTION_LINES.len(), 92);
}

#[test]
fn score_fails_a_jewel_func_of_another_entry_or_captures_than_the_record_names() {
    let line = "20% increased Effect of Small Passive Skills in Radius";
    let entry = "(%d+)%% increased effect of small passive skills in radius$";
    let mods = json!([{"flags": 0, "keywordFlags": 0, "name": "JewelFunc", "type": "LIST",
        "value": {"func": {"$fn": "Modules/ModParser.lua:7456", "key": "l1:0/value/func"},
        "type": "Other"}}]);
    let with = |jewel: Value| {
        let mut r = record(line, &mods);
        r["jewel"] = jewel;
        r
    };
    let scores = scored(&[
        record(line, &mods),
        with(json!({"entry": entry, "captures": ["20"]})),
        with(json!({"entry": entry, "captures": ["30"]})),
        with(json!({"entry": entry, "captures": ["20", "x"]})),
        with(json!({"entry": entry})),
        with(json!({"entry": "other", "captures": ["20"]})),
    ]);
    assert_eq!(scores.overall, tally(2, 0, 0, 4));
}
