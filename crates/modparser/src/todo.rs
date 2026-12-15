//! The L1 todo report (PLAN M2-24): the parser's answers over the whole L1 corpus, and the
//! unanswered lines ranked by the function that blocks them and its handler group (design note
//! 0007 §7.4).
//!
//! `TC_L1_CORPUS=<parse.jsonl> cargo test -p tc-modparser --lib todo -- --ignored --nocapture`
//! reads `gen_l1`'s output (by default `.cache/harness/gen_l1/parse.jsonl`), prints the totals
//! and writes `.cache/parser-todo/todo.jsonl`, one cluster per line.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tc_core::canon::{self, CanonValue};
use tc_core::model::Modifier;
use tc_core::{ParseResult, RequestBudget};
use tc_data::{Entry, Fragment, HandlerRef, ParserTables};

use crate::driver::parse_line;
use crate::handlers::{
    Args, Bound, FragmentHandler, GemData, HandlerCx, HandlerError, Registry, SpecialHandler,
};
use crate::testing::{committed_files, load, same_answer};
use crate::{Rules, bind};

/// The handler tasks of §7.4, each with the index of its last `specialModList` section.
const TASKS: [(&str, usize); 13] = [
    ("M2-11 explode_keystones", 2),
    ("M2-12 masteries", 7),
    ("M2-13 ascendancy_a", 19),
    ("M2-14 ascendancy_b", 36),
    ("M2-15 ascendancy_c", 51),
    ("M2-16 item_skill", 58),
    ("M2-17 extra_skill_conversion_crit", 61),
    ("M2-18 ailments", 63),
    ("M2-19 bleed_poison_deflection", 68),
    ("M2-20 buffs", 69),
    ("M2-21 traps_minions", 74),
    ("M2-22 projectiles_defences", 78),
    ("M2-23 remaining", 91),
];

/// The task of the `preFlagList` and `modTagList` functions.
const FRAGMENTS: &str = "M2-10 fragments";

/// The group of a line no function blocks: a form, value or raise of the engine.
const ENGINE: &str = "engine";

/// The task of the `jewelFuncList` lines, whose answer holds a function (design note 0007 §4.6).
const RADIUS_JEWELS: &str = "M5-20 radius_jewels";

/// The key of the function a probe last stood in for.
type Last = Arc<Mutex<Option<Box<str>>>>;

/// Stands in for a function without a handler: notes its key, then leaves the line unanswered
/// as the unbound function does.
struct Probe {
    key: Box<str>,
    last: Last,
}

impl Probe {
    fn leak(entry: &Entry<impl Sized>, last: &Last) -> Option<&'static Self> {
        let Entry::Function(function) = entry else {
            return None;
        };
        let probe = Self {
            key: function.key.clone(),
            last: Arc::clone(last),
        };
        Some(Box::leak(Box::new(probe)))
    }

    fn hit(&self) -> HandlerError {
        *self.last.lock().unwrap() = Some(self.key.clone());
        HandlerError::Lua
    }
}

impl SpecialHandler for Probe {
    fn apply(&self, _: &Args<'_>, _: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        Err(self.hit())
    }
}

impl FragmentHandler for Probe {
    fn apply(&self, _: &Args<'_>, _: &mut HandlerCx<'_>) -> Result<Option<Fragment>, HandlerError> {
        Err(self.hit())
    }
}

/// Binds every function `registry` leaves unanswered to a probe that notes its key in `last`.
fn probe(rules: &mut Rules, last: &Last, registry: fn(&ParserTables) -> Registry<'_>) {
    let mut registry = registry(&rules.tables);
    let specials = bind(&rules.tables.specials, |entry| {
        match registry.special(entry) {
            Bound::Unanswered => Probe::leak(entry, last).map_or(Bound::Unanswered, |probe| {
                Bound::Handler(probe as &dyn SpecialHandler)
            }),
            bound => bound,
        }
    });
    let mut fragment = |entry: &Entry<Fragment>| match registry.fragment(entry) {
        Bound::Unanswered => Probe::leak(entry, last).map_or(Bound::Unanswered, |probe| {
            Bound::Handler(probe as &dyn FragmentHandler)
        }),
        bound => bound,
    };
    let pre_flags = bind(&rules.tables.pre_flags, &mut fragment);
    let mod_tags = bind(&rules.tables.mod_tags, &mut fragment);
    rules.specials = specials.unwrap();
    rules.pre_flags = pre_flags.unwrap();
    rules.mod_tags = mod_tags.unwrap();
}

/// The committed rules with every function `registry` leaves unanswered bound to a probe noting
/// its key.
fn probed(registry: fn(&ParserTables) -> Registry<'_>) -> (Rules, Last) {
    let (data, tables) = load(&committed_files());
    let (mut rules, _) = Rules::compile(tables, GemData::new(&data).unwrap()).unwrap();
    let last = Last::default();
    probe(&mut rules, &last, registry);
    (rules, last)
}

/// A registry that binds no function.
fn unbound(tables: &ParserTables) -> Registry<'_> {
    Registry::new(&[], "", tables).unwrap()
}

/// The repository root.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The `first`/`last` line ranges of `parser_sections.toml`, in order.
fn sections(root: &Path) -> Vec<(u64, u64)> {
    let text = fs::read_to_string(root.join("tests/crosscheck/meta/parser_sections.toml")).unwrap();
    let table: toml::Table = toml::from_str(&text).unwrap();
    let line =
        |section: &toml::Value, field: &str| u64::try_from(section[field].as_integer().unwrap());
    (table["section"].as_array().unwrap().iter())
        .map(|section| {
            (
                line(section, "first").unwrap(),
                line(section, "last").unwrap(),
            )
        })
        .collect()
}

/// The task of the function `key`: by the section that holds its site, `remaining` outside
/// every section.
fn task(
    key: &str,
    functions: &BTreeMap<Box<str>, HandlerRef>,
    sections: &[(u64, u64)],
) -> &'static str {
    if !key.starts_with("parser:specialModList/") {
        return FRAGMENTS;
    }
    let (_, site) = functions[key].site.rsplit_once(':').unwrap();
    let site: u64 = site.parse().unwrap();
    let index = sections
        .iter()
        .position(|&(first, last)| (first..=last).contains(&site));
    let remaining = TASKS.last().unwrap().0;
    index
        .and_then(|index| TASKS.iter().find(|&&(_, last)| index <= last))
        .map_or(remaining, |&(task, _)| task)
}

/// An answer of a record: `{mods, extra}`.
fn answer(value: &Value) -> ParseResult {
    let decode = |list: &Vec<Value>| {
        let decoded = list
            .iter()
            .map(|value| canon::decode(value.to_string().as_bytes()).unwrap());
        decoded
            .map(|value| Modifier::try_from(&value).unwrap())
            .collect()
    };
    ParseResult {
        mods: value["mods"].as_array().map(decode),
        extra: value["extra"].as_str().map(Box::from),
    }
}

/// Whether PoB's answer is the `JewelFunc` mod of a `jewelFuncList` line.
fn is_jewel_func(record: &Value) -> bool {
    let mut mods = record["mods"].as_array().into_iter().flatten();
    mods.any(|modifier| modifier["name"] == "JewelFunc")
}

/// Whether `got` is a result PoB's record allows: its answer, its uncached answer (a
/// divergence of ModCache, crosscheck §8.3) or one of its tie results (§8.4).
fn agrees(record: &Value, got: &ParseResult) -> bool {
    let ties = record["tie_results"].as_array().into_iter().flatten();
    std::iter::once(record)
        .chain(record.get("uncached"))
        .chain(ties)
        .any(|allowed| same_answer(&answer(allowed), got))
}

/// The unanswered lines of one blocker.
#[derive(Default)]
struct Cluster {
    task: &'static str,
    lines: Vec<String>,
}

/// The parser's answers over a corpus.
#[derive(Default)]
struct Report {
    records: usize,
    answered: usize,
    /// Answered lines whose answer PoB's record does not allow.
    disagree: Vec<String>,
    /// Records and answered records by origin.
    origins: BTreeMap<String, (usize, usize)>,
    /// The unanswered lines by blocker: a function key, `jewelFuncList`, or the line's form.
    clusters: BTreeMap<String, Cluster>,
}

impl Report {
    /// Parses every record of `corpus` with `rules`, whose unbound functions are probes noting
    /// their key in `last`.
    fn measure(rules: &Rules, last: &Last, sections: &[(u64, u64)], corpus: &str) -> Self {
        let mut report = Self::default();
        for text in corpus.lines() {
            let record: Value = serde_json::from_str(text).unwrap();
            let line = record["line"].as_str().unwrap();
            *last.lock().unwrap() = None;
            let got = parse_line(rules, line, &mut RequestBudget::default()).unwrap();
            report.records += 1;
            for origin in record["origin"].as_array().unwrap() {
                let counts = report.origins.entry(origin.as_str().unwrap().into());
                let counts = counts.or_default();
                counts.0 += 1;
                counts.1 += usize::from(got.is_some());
            }
            let Some(got) = got else {
                let (target, task) = match last.lock().unwrap().take() {
                    Some(key) => (
                        key.to_string(),
                        task(&key, &rules.tables.functions, sections),
                    ),
                    None if is_jewel_func(&record) => ("jewelFuncList".into(), RADIUS_JEWELS),
                    None => {
                        let form = record["form"].as_str().unwrap_or("none");
                        (format!("form:{form}"), ENGINE)
                    }
                };
                let cluster = report.clusters.entry(target).or_default();
                cluster.task = task;
                cluster.lines.push(line.into());
                continue;
            };
            report.answered += 1;
            if !agrees(&record, &got) {
                report.disagree.push(line.to_owned());
            }
        }
        report
    }

    /// `todo.jsonl`, one `{rank, target, group, records, examples}` line per cluster ranked by
    /// record count, then by target; and the summary: the first 30 clusters, the answered share
    /// overall and by origin, and the lines and targets of each group.
    fn render(&self) -> (String, String) {
        let mut ranked: Vec<_> = self.clusters.iter().collect();
        ranked.sort_by(|(a, x), (b, y)| y.lines.len().cmp(&x.lines.len()).then(a.cmp(b)));
        let (mut todo, mut summary) = (String::new(), String::new());
        let mut tasks: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for (rank, (target, cluster)) in (1..).zip(ranked) {
            let (task, records) = (cluster.task, cluster.lines.len());
            let examples = &cluster.lines[..records.min(5)];
            let line = json!({"rank": rank, "target": target, "group": task,
                "records": records, "examples": examples});
            todo += &format!("{line}\n");
            let counts = tasks.entry(task).or_default();
            counts.0 += records;
            counts.1 += 1;
            if rank <= 30 {
                summary += &format!("{rank:>3} {records:>5}  {task:<34} {target}\n");
            }
        }
        let (records, answered) = (self.records, self.answered);
        let disagree = self.disagree.len();
        let share = percent(answered, records);
        summary +=
            &format!("records {records}, answered {answered} ({share}), disagree {disagree}\n");
        for (origin, &(all, some)) in &self.origins {
            let share = percent(some, all);
            summary += &format!("origin {origin:<9} {some:>6} / {all:<6} ({share})\n");
        }
        for (task, (lines, targets)) in &tasks {
            summary += &format!("group {task:<34} {lines:>5} lines, {targets:>4} targets\n");
        }
        (todo, summary)
    }
}

/// `part` of `whole` in percent, to two places.
fn percent(part: usize, whole: usize) -> String {
    let hundredths = part * 10_000 / whole.max(1);
    format!("{}.{:02}%", hundredths / 100, hundredths % 100)
}

#[test]
#[ignore = "reads gen_l1's corpus from .cache; run with --ignored"]
fn todo_report_ranks_the_unanswered_l1_lines_by_blocking_function() {
    let root = root();
    let corpus = std::env::var_os("TC_L1_CORPUS").map_or_else(
        || root.join(".cache/harness/gen_l1/parse.jsonl"),
        PathBuf::from,
    );
    let (rules, last) = probed(|tables| Registry::all(tables).unwrap());
    let corpus = fs::read_to_string(&corpus).unwrap();
    let report = Report::measure(&rules, &last, &sections(&root), &corpus);
    let (todo, summary) = report.render();
    let out = root.join(".cache/parser-todo");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("todo.jsonl"), todo).unwrap();
    print!("{summary}");
    assert!(report.disagree.is_empty(), "{:#?}", report.disagree);
}

#[test]
fn probe_notes_the_unbound_function_that_leaves_a_committed_line_unanswered() {
    let (rules, last) = probed(unbound);
    let got = parse_line(
        &rules,
        "Grants Skill: Level 20 Galvanic Field",
        &mut RequestBudget::default(),
    );
    assert_eq!(got.unwrap(), None);
    let key = last.lock().unwrap().take().unwrap();
    let tag = Probe::leak(
        &Entry::<Fragment>::Function(crate::testing::function()),
        &last,
    );
    let cx = &mut HandlerCx {
        budget: &mut RequestBudget::default(),
        tables: &rules.tables,
        gems: &GemData::default(),
    };
    let raised = FragmentHandler::apply(tag.unwrap(), &Args::pre_flag(&[]), cx);
    assert!(matches!(raised, Err(HandlerError::Lua)));
    assert_eq!(last.lock().unwrap().as_deref(), Some("parser:x"));
    assert_eq!(
        &*key,
        "parser:specialModList/^grants skill: level (%d+) (.+)$"
    );
    let sections: Vec<_> = (0..92).map(|index| (index * 10, index * 10 + 9)).collect();
    let tasks: Vec<_> = [29, 30, 919, 920]
        .into_iter()
        .map(|site| {
            let mut functions = BTreeMap::new();
            let function = HandlerRef {
                site: format!("Modules/ModParser.lua:{site}").into(),
                ..crate::testing::function()
            };
            functions.insert(key.clone(), function);
            task(&key, &functions, &sections)
        })
        .collect();
    let want = [
        "M2-11 explode_keystones",
        "M2-12 masteries",
        "M2-23 remaining",
        "M2-23 remaining",
    ];
    assert_eq!(tasks, want);
    assert_eq!(
        task("parser:modTagList/x", &BTreeMap::new(), &sections),
        FRAGMENTS
    );
}

/// `record` with PoB's answer `answer`.
fn with_answer(mut record: Value, answer: &ParseResult) -> Value {
    let encode = |modifier: &Modifier| canon::encode(&CanonValue::from(modifier));
    let mods = answer.mods.as_ref().map(|mods| {
        let mods = mods
            .iter()
            .map(|modifier| serde_json::from_str(&encode(modifier)));
        mods.collect::<Result<Vec<Value>, _>>().unwrap()
    });
    record["mods"] = json!(mods);
    record["extra"] = json!(answer.extra);
    record
}

#[test]
fn report_ranks_each_blocker_and_lists_the_answers_pob_does_not_allow() {
    let (rules, last) = probed(unbound);
    let line = "10% increased Fire Damage";
    let got = parse_line(&rules, line, &mut RequestBudget::default()).unwrap();
    let got = got.unwrap();
    let wrong = ParseResult {
        mods: Some(Vec::new()),
        extra: None,
    };
    let tie = with_answer(json!({}), &got);
    let galvanic = "Grants Skill: Level 20 Galvanic Field";
    let radius = "With at least 40 Intelligence in Radius, Projectiles gain radius as they travel \
        farther, up to a maximum of +1.5 metres to radius";
    let tornado = "Tornado Shot fires an additional secondary Projectile";
    let records = [
        with_answer(json!({"line": line, "origin": ["tree"]}), &got),
        with_answer(
            json!({"line": line, "origin": ["item"], "tie_results": [tie]}),
            &wrong,
        ),
        with_answer(json!({"line": line, "origin": ["item"]}), &wrong),
        json!({"line": galvanic, "origin": ["item"]}),
        json!({"line": "Grants Skill: Level 1 Arc", "origin": ["item"]}),
        json!({"line": radius, "origin": ["tree"], "mods": [{"name": "JewelFunc"}]}),
        json!({"line": tornado, "origin": ["item"], "form": "FLAG"}),
    ];
    let corpus = records.map(|record| format!("{record}\n")).concat();
    let report = Report::measure(&rules, &last, &sections(&root()), &corpus);
    assert_eq!(report.disagree, [line]);
    let (todo, summary) = report.render();
    let grants = "parser:specialModList/^grants skill: level (%d+) (.+)$";
    let group = "M2-17 extra_skill_conversion_crit";
    let want_todo = [
        json!({"rank": 1, "target": grants, "group": group, "records": 2,
            "examples": [galvanic, "Grants Skill: Level 1 Arc"]}),
        json!({"rank": 2, "target": "form:FLAG", "group": ENGINE, "records": 1,
            "examples": [tornado]}),
        json!({"rank": 3, "target": "jewelFuncList", "group": RADIUS_JEWELS, "records": 1,
            "examples": [radius]}),
    ];
    assert_eq!(todo, want_todo.map(|line| format!("{line}\n")).concat());
    let want_summary = [
        format!("  1     2  {group:<34} {grants}"),
        format!("  2     1  {ENGINE:<34} form:FLAG"),
        format!("  3     1  {RADIUS_JEWELS:<34} jewelFuncList"),
        "records 7, answered 3 (42.85%), disagree 1".into(),
        "origin item           2 / 5      (40.00%)".into(),
        "origin tree           1 / 2      (50.00%)".into(),
        format!("group {group:<34}     2 lines,    1 targets"),
        format!("group {RADIUS_JEWELS:<34}     1 lines,    1 targets"),
        format!("group {ENGINE:<34}     1 lines,    1 targets"),
    ];
    assert_eq!(summary, want_summary.map(|line| line + "\n").concat());
}

#[test]
fn render_keeps_five_examples_a_cluster_and_prints_the_first_30_clusters() {
    let lines = |count: usize| (0..count).map(|n| format!("line {n}")).collect();
    let clusters = (0..31).map(|n| {
        let cluster = Cluster {
            task: ENGINE,
            lines: lines(if n == 0 { 6 } else { 1 }),
        };
        (format!("t{n:02}"), cluster)
    });
    let report = Report {
        clusters: clusters.collect(),
        ..Report::default()
    };
    let (todo, summary) = report.render();
    let todo: Vec<Value> = (todo.lines().map(serde_json::from_str))
        .collect::<Result<_, _>>()
        .unwrap();
    let ranked: Vec<_> = todo
        .iter()
        .map(|line| line["target"].as_str().unwrap())
        .collect();
    assert_eq!(ranked.len(), 31);
    assert_eq!((ranked[0], ranked[1], ranked[30]), ("t00", "t01", "t30"));
    let examples = json!(["line 0", "line 1", "line 2", "line 3", "line 4"]);
    assert_eq!(
        (&todo[0]["examples"], &todo[0]["records"]),
        (&examples, &json!(6))
    );
    assert!(summary.contains(" t29\n") && !summary.contains(" t30\n"));
    assert!(summary.contains("records 0, answered 0 (0.00%), disagree 0\n"));
}
