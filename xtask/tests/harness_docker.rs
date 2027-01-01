//! Smoke tests of docs/design/crosscheck.md §2 under the full flag set. They need Docker and the
//! pinned checkout, so they are ignored by default. Run them with
//! `cargo xtask pob fetch && cargo test -p xtask --test harness_docker -- --ignored`.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;
use xtask::crosscheck::repro::compare;
use xtask::pob::PobLock;

fn xtask(args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Result<(Output, u32)> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let pid = child.id();
    let mut input = child.stdin.take().context("no stdin pipe")?;
    input.write_all(stdin.as_bytes())?;
    drop(input);
    Ok((child.wait_with_output()?, pid))
}

fn stdout_of(args: &[&str], stdin: &str) -> Result<String> {
    let (output, _) = xtask(args, stdin, &[])?;
    assert!(output.status.success(), "{output:?}");
    Ok(String::from_utf8(output.stdout)?)
}

/// The repository root.
fn repo_root() -> Result<PathBuf> {
    Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("no repository root")?
        .to_path_buf())
}

/// Held by the tests that write `.cache/harness/dump_data`, which share that directory.
static DUMP_DATA: Mutex<()> = Mutex::new(());

const DUMP_FILES: [&str; 18] = [
    "constants.json",
    "enums.json",
    "classes.json",
    "high_precision_mods.json",
    "tree.json",
    "nodes/part-000.jsonl",
    "bases.jsonl",
    "uniques.jsonl",
    "rares.jsonl",
    "item_mods.jsonl",
    "runes.jsonl",
    "skills.jsonl",
    "gems.jsonl",
    "skill_stat_map.jsonl",
    "minions.jsonl",
    "config_defaults.json",
    "config_options.jsonl",
    "manifest.json",
];

/// Runs the batch `script` with `args` after removing its output directory, checks that stdout
/// lists exactly `paths`, and returns the output directory.
fn emitted(script: &str, args: &[&str], paths: &[&str]) -> Result<PathBuf> {
    let (dir, written) = run_fresh(script, args)?;
    assert_eq!(written, paths);
    Ok(dir)
}

fn run_fresh(script: &str, args: &[&str]) -> Result<(PathBuf, Vec<String>)> {
    let repo = repo_root()?;
    let dir = repo.join(".cache/harness").join(script);
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    let argv: Vec<&str> = ["harness", "run", script]
        .iter()
        .chain(args)
        .copied()
        .collect();
    let stdout = stdout_of(&argv, "")?;
    let prefix = format!(".cache/harness/{script}/");
    let written = stdout
        .lines()
        .map(|line| line.strip_prefix(&prefix).unwrap_or(line).to_owned())
        .collect();
    Ok((dir, written))
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn batch_hello_writes_json() -> Result<()> {
    let dir = emitted("hello", &[], &["hello.json"])?;
    let value: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("hello.json"))?)?;
    assert_eq!(value["ok"], true);
    let lock = PobLock::load(&repo_root()?)?;
    assert_eq!(value["tree_version"], lock.tree_version.as_str());
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn test_canon_passes_every_case() -> Result<()> {
    let dir = emitted("test_canon", &[], &["result.json"])?;
    let text = fs::read_to_string(dir.join("result.json"))?;
    let value: serde_json::Value = serde_json::from_str(&text)?;
    assert_eq!(value["ok"], true, "{text}");
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn test_scenario_passes_every_case() -> Result<()> {
    let dir = emitted("test_scenario", &[], &["result.json"])?;
    let text = fs::read_to_string(dir.join("result.json"))?;
    let value: serde_json::Value = serde_json::from_str(&text)?;
    assert_eq!(value["ok"], true, "{text}");
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn golden_emits_the_build_files_of_a_fixture() -> Result<()> {
    let files = ["build.xml.txt", "golden.json", "mods.json"];
    let paths = files.map(|file| format!("L4/empty-warrior-l1/{file}"));
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let dir = emitted("golden", &["L4/empty-warrior-l1.toml"], &paths)?;
    let dir = dir.join("L4/empty-warrior-l1");
    let committed = repo_root()?.join("tests/crosscheck/golden/L4/empty-warrior-l1");
    for (emitted, golden) in [
        ("build.xml.txt", "build.xml"),
        ("golden.json", "golden.json"),
        ("mods.json", "mods.json"),
    ] {
        assert!(
            fs::read(dir.join(emitted))? == fs::read(committed.join(golden))?,
            "{emitted} differs from the committed {golden}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn framed_output_reproduces_text_binary_and_empty_files() -> Result<()> {
    let dir = emitted("emit_test", &[], &["a.txt", "bin/bytes.bin", "empty.txt"])?;
    assert_eq!(fs::read(dir.join("a.txt"))?, b"framed output\n");
    assert_eq!(
        fs::read(dir.join("bin/bytes.bin"))?,
        (0..=255).collect::<Vec<u8>>()
    );
    assert_eq!(fs::read(dir.join("empty.txt"))?, b"");
    Ok(())
}

/// The mods at `path`, a mod path of the dump manifest in which `*` matches any one key or index.
fn mods_at<'a>(value: &'a Value, path: &[&str], out: &mut Vec<&'a Value>) {
    let Some((first, rest)) = path.split_first() else {
        if value.get("name").is_some() && value.get("type").is_some() {
            out.push(value);
        }
        return;
    };
    match (value, *first) {
        (Value::Object(map), "*") => map.values().for_each(|v| mods_at(v, rest, out)),
        (Value::Array(items), "*") => items.iter().for_each(|v| mods_at(v, rest, out)),
        (Value::Object(map), key) => {
            if let Some(v) = map.get(key) {
                mods_at(v, rest, out);
            }
        }
        _ => {}
    }
}

/// The committed data directory, whose content counts `tc-data`'s committed tests pin.
struct Committed {
    dir: PathBuf,
    manifest: Value,
}

impl Committed {
    fn load() -> Result<Self> {
        let dir = tc_crosscheck::data::committed_dir(&repo_root()?)?;
        let manifest = serde_json::from_slice(&fs::read(dir.join("manifest.json"))?)?;
        Ok(Self { dir, manifest })
    }

    /// The text of the file the manifest names `name`.
    fn text(&self, name: &str) -> Result<String> {
        let files = self.manifest["files"].as_array().context("no files")?;
        let file = files
            .iter()
            .find(|file| file["name"] == name)
            .with_context(|| format!("no committed {name}"))?;
        let path = file["path"].as_str().context("file path is not a string")?;
        Ok(fs::read_to_string(self.dir.join(path))?)
    }

    fn count(&self, name: &str) -> &Value {
        &self.manifest["counts"][name]
    }
}

/// Parses node lines.
fn parse_nodes(text: &str) -> Result<Vec<Value>> {
    Ok(text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?)
}

/// The §15 counts of `nodes`: nodes, nodes with a keystone mod and with options, and nodes
/// flagged unknown and extra.
fn node_counts(nodes: &[Value]) -> [usize; 5] {
    let count = |field: &str| {
        nodes
            .iter()
            .filter(|node| node.get(field).is_some())
            .count()
    };
    let flagged = |field: &str| nodes.iter().filter(|node| node[field] == true).count();
    [
        nodes.len(),
        count("keystoneMod"),
        count("options"),
        flagged("unknown"),
        flagged("extra"),
    ]
}

/// Parses the node lines and checks their ids, the §15 counts of the committed data and spot
/// node 4.
fn check_nodes(text: &str, committed: &Committed) -> Result<Vec<Value>> {
    let nodes = parse_nodes(text)?;
    let ids: Vec<u64> = nodes
        .iter()
        .filter_map(|node| node["id"].as_u64())
        .collect();
    assert_eq!(ids.len(), nodes.len());
    assert!(
        ids.windows(2).all(|pair| pair[0] < pair[1]),
        "ids not ascending"
    );
    let want = node_counts(&parse_nodes(&committed.text("nodes")?)?);
    assert_eq!(node_counts(&nodes), want);
    let mod_list_len: usize = nodes
        .iter()
        .filter_map(|node| node["modList"].as_array())
        .map(Vec::len)
        .sum();
    assert_eq!(mod_list_len, 5992);

    // Node 4: its only mod, and PoB's x/y exactly as canon writes them (%.17g).
    let node4 = text
        .lines()
        .find(|line| line.contains(r#""id":4,"#))
        .context("no node 4")?;
    let node4_value: Value = serde_json::from_str(node4)?;
    assert_eq!(node4_value["modList"][0]["name"], "EnemyShockChance");
    assert!(
        node4.ends_with(r#""x":3249.4099999999999,"y":4552.8199999999997}"#),
        "{node4}"
    );
    Ok(nodes)
}

/// Checks the manifest against its schema and that each of its node mod paths finds a mod.
fn check_manifest(manifest: &Value, nodes: &[Value], committed: &Committed) -> Result<()> {
    assert_eq!(&manifest["counts"]["nodes"], committed.count("nodes"));
    let schema: Value = serde_json::from_slice(&fs::read(
        repo_root()?.join("tests/crosscheck/schema/dump-data-manifest.v0.json"),
    )?)?;
    let validator = jsonschema::validator_for(&schema)?;
    let errors: Vec<String> = validator
        .iter_errors(manifest)
        .map(|err| err.to_string())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    for path in manifest["mod_paths"]["nodes"]
        .as_array()
        .context("no node mod paths")?
    {
        let path = path.as_str().context("mod path is not a string")?;
        let segments: Vec<&str> = path.split('/').skip(1).collect();
        let mut found = Vec::new();
        nodes
            .iter()
            .for_each(|node| mods_at(node, &segments, &mut found));
        assert!(!found.is_empty(), "no mod at {path}");
    }
    Ok(())
}

/// Checks that each record file of the dump holds as many records as the committed data, and
/// the skills and config options as many embedded functions.
fn check_record_files(dir: &Path, manifest: &Value, committed: &Committed) -> Result<()> {
    let items = [
        "bases",
        "uniques",
        "rares",
        "item_mods",
        "runes",
        "skills",
        "gems",
        "skill_stat_map",
        "minions",
        "config_options",
    ];
    for name in items {
        let count = committed.count(name);
        assert_eq!(&manifest["counts"][name], count, "{name}");
        let lines = fs::read_to_string(dir.join(format!("{name}.jsonl")))?;
        assert_eq!(
            u64::try_from(lines.lines().count()).ok(),
            count.as_u64(),
            "{name}"
        );
    }
    let functions = |text: &str| text.matches(r#"{"$fn":"#).count();
    for name in ["skills", "config_options"] {
        let dumped = fs::read_to_string(dir.join(format!("{name}.jsonl")))?;
        assert_eq!(
            functions(&dumped),
            functions(&committed.text(name)?),
            "{name}"
        );
    }
    Ok(())
}

/// PLAN M1-01 at the pin: every tree `1_0` node and class, the content counts of crosscheck.md
/// §15 that the committed data holds, a schema-valid manifest whose mod paths each find mods,
/// and byte-identical node lines from a second run in a fresh container.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn dump_data_has_every_node_and_class() -> Result<()> {
    let _dump = DUMP_DATA.lock();
    let dir = emitted("dump_data", &[], &DUMP_FILES)?;
    let read =
        |name: &str| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(dir.join(name))?)?) };

    let committed = Committed::load()?;
    let text = fs::read_to_string(dir.join("nodes/part-000.jsonl"))?;
    let nodes = check_nodes(&text, &committed)?;
    let enums = read("enums.json")?;
    for table in ["ModFlag", "KeywordFlag"] {
        assert!(
            enums[table].as_object().is_some_and(|map| !map.is_empty()),
            "{table} is empty"
        );
    }
    assert!(
        read("constants.json")?
            .as_object()
            .is_some_and(|map| !map.is_empty())
    );

    let manifest = read("manifest.json")?;
    check_manifest(&manifest, &nodes, &committed)?;

    let classes = read("classes.json")?;
    let mut names: Vec<&str> = classes["classes"]
        .as_object()
        .context("classes is not an object")?
        .values()
        .filter_map(|class| class["name"].as_str())
        .collect();
    names.sort_unstable();
    let expected = [
        "Druid",
        "Duelist",
        "Huntress",
        "Mercenary",
        "Monk",
        "Ranger",
        "Shadow",
        "Sorceress",
        "Warrior",
        "Witch",
    ];
    assert_eq!(names, expected);
    assert_eq!(manifest["counts"]["classes"], expected.len());
    check_record_files(&dir, &manifest, &committed)?;
    assert_eq!(manifest["counts"]["functions"], 569);

    emitted("dump_data", &[], &DUMP_FILES)?;
    assert!(
        fs::read_to_string(dir.join("nodes/part-000.jsonl"))? == text,
        "node lines differ between two runs"
    );
    Ok(())
}

/// The files `dump_parser` writes, in order.
const PARSER_FILES: [&str; 5] = [
    "patterns.jsonl",
    "locals.json",
    "globals.json",
    "functions.jsonl",
    "manifest.json",
];

/// PLAN M2-05 at the pin (design note 0007 §3.1): every table `parseMod` reads with the entries
/// Lua counts, a record for every function, the locals and `data` fields they read, and the same
/// bytes from a second run in a fresh container, whose string hash seed differs.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn dump_parser_has_every_pattern_table() -> Result<()> {
    let dir = emitted("dump_parser", &[], &PARSER_FILES)?;
    let read = |name: &str| -> Result<String> { Ok(fs::read_to_string(dir.join(name))?) };
    let manifest: Value = serde_json::from_str(&read("manifest.json")?)?;
    let tables = [
        ("baseCostTypes", 34),
        ("costTypes", 34),
        ("degenTypes", 34),
        ("dmgTypes", 5),
        ("flagTypes", 26),
        ("formList", 96),
        ("jewelFuncList", 125),
        ("modFlagList", 209),
        ("modNameList", 788),
        ("modTagList", 714),
        ("penTypes", 6),
        ("preFlagList", 221),
        ("preSkillNameList", 2248),
        ("regenTypes", 34),
        ("skillNameList", 524),
        ("specialModList", 2721),
        ("statusToEffectMap", 13),
        ("suffixTypes", 41),
        ("unsupportedModList", 1),
    ];
    let counts: Vec<(&str, u64)> = manifest["counts"]
        .as_object()
        .context("no counts")?
        .iter()
        .map(|(table, count)| (table.as_str(), count.as_u64().unwrap_or(0)))
        .collect();
    assert_eq!(counts, tables);
    let patterns = read("patterns.jsonl")?;
    let entries: u64 = tables.iter().map(|(_, count)| count).sum();
    assert_eq!(u64::try_from(patterns.lines().count())?, entries);
    assert_eq!(patterns.matches(r#"{"$fn":"#).count(), 1678);
    let functions = read("functions.jsonl")?;
    check_parser_functions(&functions)?;
    let locals: Value = serde_json::from_str(&read("locals.json")?)?;
    let names: Vec<&String> = locals.as_object().context("no locals")?.keys().collect();
    assert_eq!(
        names,
        ["conquerorList", "gemIdLookup", "triggeredGemIdLookup"]
    );
    let globals: Value = serde_json::from_str(&read("globals.json")?)?;
    let dumped: Vec<&String> = globals["data"]
        .as_object()
        .context("no data")?
        .keys()
        .collect();
    assert_eq!(dumped, ["gemForBaseName", "nonDamagingAilmentTypeList"]);

    let first = PARSER_FILES.map(read);
    emitted("dump_parser", &[], &PARSER_FILES)?;
    for (name, before) in PARSER_FILES.into_iter().zip(first) {
        assert!(read(name)? == before?, "{name} differs between two runs");
    }
    Ok(())
}

/// The parser dump's function records: 1,678 functions of the tables, 30 closures they capture
/// (the jewelOtherFuncs entries each radius jewel function wraps), distinct, with their
/// arguments, and 20 helpers they share.
fn check_parser_functions(functions: &str) -> Result<()> {
    assert_eq!(functions.lines().count(), 1728);
    let mut jewel_closures = std::collections::BTreeSet::new();
    for line in functions.lines() {
        let record: Value = serde_json::from_str(line)?;
        let digest = record["source_digest"]
            .as_str()
            .context("no source digest")?;
        assert!(
            digest.len() == 16 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
            "{line}"
        );
        let key = record["key"].as_str().context("no key")?;
        if key.ends_with("/func/upvalue:v") {
            jewel_closures.insert((digest.to_owned(), record["upvalues"].to_string()));
        }
    }
    assert_eq!(jewel_closures.len(), 30, "jewel closures are not distinct");
    // The arguments of each wrapped getSimpleConv are in its closure's record, so an edit to one
    // changes the dump.
    let str_to_dex = "parser:jewelFuncList/strength from passives in radius is transformed to \
                      dexterity/func/upvalue:v";
    let record = functions
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .find(|record| record["key"] == str_to_dex)
        .context("no Str to Dex closure")?;
    let upvalue = |name: &str| {
        record["upvalues"]
            .as_array()
            .and_then(|all| all.iter().find(|upvalue| upvalue["name"] == name))
            .cloned()
    };
    assert_eq!(
        upvalue("srcList").map(|u| u["value"].clone()),
        Some(serde_json::json!(["Str"]))
    );
    assert_eq!(
        upvalue("dst").map(|u| u["value"].clone()),
        Some(serde_json::json!("Dex"))
    );
    assert_eq!(
        upvalue("factor").map(|u| u["nil"].clone()),
        Some(Value::Bool(true))
    );
    for helper in [
        "local:extraSupport",
        "local:explodeFunc",
        "local:getThreshold",
    ] {
        let line = format!(r#"{{"key":"{helper}","#);
        assert!(
            functions.lines().any(|record| record.starts_with(&line)),
            "{helper}"
        );
    }
    Ok(())
}

/// PLAN M1-02 at the pin: every mod of a fresh dump converts to the model and back to the same
/// bytes, with no `UnexpectedShape` tag and flag tables equal to PoB's.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn model_roundtrip_converts_every_dumped_mod() -> Result<()> {
    let _dump = DUMP_DATA.lock();
    emitted("dump_data", &[], &DUMP_FILES)?;
    let stdout = stdout_of(&["model-roundtrip"], "")?;
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.first().copied(),
        Some("model-roundtrip: 14817 mods at the mod paths, 661 nested in them, 0 failures"),
        "{stdout}"
    );
    assert!(lines.contains(&"  UnexpectedShape tags: 0 ()"), "{stdout}");
    assert!(
        lines.contains(&"  flag tables equal to PoB's both ways: 64 (KeywordFlag 30, ModFlag 34)"),
        "{stdout}"
    );
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn live_hello_gets_its_response() -> Result<()> {
    let requests = "{\"request_id\":7,\"op\":\"hello\"}\n{\"request_id\":8,\"op\":\"nope\"}\n";
    let stdout = stdout_of(&["harness", "run", "oracle"], requests)?;
    let pin = tc_core::canon::encode(&xtask::fixture::pin(&PobLock::load(&repo_root()?)?));
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        [
            format!(r#"{{"request_id":7,"ok":true,"op":"hello","pob":{pin}}}"#),
            r#"{"request_id":8,"ok":false,"error":"unknown op \"nope\""}"#.to_owned(),
        ]
    );
    Ok(())
}

/// Kills every container this process owns, as an OOM kill or a crash would.
fn kill_own_containers() -> Result<()> {
    let filter = format!("label=tc-harness.owner={}", std::process::id());
    let ps = Command::new("docker")
        .args(["ps", "-q", "--filter", &filter])
        .output()?;
    let ids = String::from_utf8(ps.stdout)?;
    let ids: Vec<&str> = ids.split_whitespace().collect();
    assert_eq!(ids.len(), 1, "{ids:?}");
    let killed = Command::new("docker").arg("kill").args(&ids).output()?;
    assert!(killed.status.success(), "{killed:?}");
    Ok(())
}

/// The live client restarts a killed container and retries the request on the new one, whose
/// build of a fixture reproduces its committed goldens.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn the_oracle_client_recovers_from_a_killed_container() -> Result<()> {
    use xtask::harness::oracle::{Answer, Oracle, Request};

    let repo = repo_root()?;
    let id = "empty-warrior-l1";
    let text = fs::read_to_string(repo.join(format!("tests/crosscheck/fixtures/L4/{id}.toml")))?;
    let fixture = xtask::fixture::Fixture::parse(&repo, &text, id)?;
    let mut oracle = Oracle::start(&repo)?;
    assert!(matches!(
        oracle.call::<Value>(&Request::Hello)?,
        Answer::Served(_)
    ));
    kill_own_containers()?;
    let Answer::Served(files) = oracle.scenario(fixture.json())? else {
        panic!("the oracle refused {id}");
    };
    let golden = repo.join("tests/crosscheck/golden/L4").join(id);
    assert_eq!(
        files.golden,
        fs::read_to_string(golden.join("golden.json"))?
    );
    assert_eq!(files.mods, fs::read_to_string(golden.join("mods.json"))?);
    assert_eq!(
        files.build_xml,
        fs::read_to_string(golden.join("build.xml"))?
    );
    Ok(())
}

/// Live mode builds every active L4 fixture and reproduces all of its goldens.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`; takes several minutes"]
fn live_mode_reproduces_every_golden() -> Result<()> {
    let stdout = stdout_of(&["crosscheck", "live"], "")?;
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(!lines.is_empty());
    for line in lines {
        assert!(line.ends_with(": match"), "{line}");
    }
    Ok(())
}

/// `hello` takes about 2.5 s to boot PoB, so a 1 s limit makes it a hanging script. Its container
/// must be gone when xtask exits and stay gone, so nothing starts it after the removal.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn a_script_past_its_timeout_is_killed() -> Result<()> {
    let env = [("TC_HARNESS_TIMEOUT_SECS", "1")];
    let (output, pid) = xtask(&["harness", "run", "hello"], "", &env)?;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("timed out and was killed"));
    let filter = format!("name=tc-harness-{pid}-");
    for _ in 0..25 {
        let ps = Command::new("docker")
            .args(["ps", "-a", "-q", "--filter", &filter])
            .output()?;
        assert!(ps.stdout.is_empty(), "container listed after exit: {ps:?}");
        thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`; takes about 2 minutes"]
fn selftest_passes_every_busted_test() -> Result<()> {
    let stdout = stdout_of(&["harness", "selftest"], "")?;
    assert!(stdout.contains("selftest: 1035/1035 passed"), "{stdout}");
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn test_dump_parser_passes_every_case() -> Result<()> {
    let dir = emitted("test_dump_parser", &[], &["result.json"])?;
    let text = fs::read_to_string(dir.join("result.json"))?;
    let value: Value = serde_json::from_str(&text)?;
    assert_eq!(value["ok"], true, "{text}");
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn test_l0_passes_every_case() -> Result<()> {
    let dir = emitted("test_l0", &[], &["result.json"])?;
    let text = fs::read_to_string(dir.join("result.json"))?;
    let value: Value = serde_json::from_str(&text)?;
    assert_eq!(value["ok"], true, "{text}");
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn test_l1_parse_passes_every_case() -> Result<()> {
    let dir = emitted("test_l1_parse", &[], &["result.json"])?;
    let text = fs::read_to_string(dir.join("result.json"))?;
    let value: Value = serde_json::from_str(&text)?;
    assert_eq!(value["ok"], true, "{text}");
    Ok(())
}

/// A compiled schema from tests/crosscheck/schema/.
fn schema(name: &str) -> Result<jsonschema::Validator> {
    let path = repo_root()?.join("tests/crosscheck/schema").join(name);
    let schema: Value = serde_json::from_slice(&fs::read(path)?)?;
    jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .map_err(|err| anyhow::anyhow!("{name}: {err}"))
}

/// PLAN M1-06 at the pin: every record matches `l0-moddb.v1`, the committed slices are the
/// generated ones and match `slice.v1`, and a second run in a fresh container is byte-identical.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`; takes about 2 minutes"]
fn gen_l0_records_validate_and_reproduce() -> Result<()> {
    let files = [
        "moddb-0001.jsonl",
        "moddb-0002.jsonl",
        "moddb-0003.jsonl",
        "moddb-u0001.jsonl",
        "moddb-s0001.jsonl",
        "moddb_targeted.jsonl",
        "L0-M1.toml",
        "L0-M1-untagged.toml",
        "summary.json",
    ];
    let dir = emitted("gen_l0", &[], &files)?;
    let first: Vec<Vec<u8>> = files
        .iter()
        .map(|name| fs::read(dir.join(name)))
        .collect::<std::io::Result<_>>()?;

    let records = schema("l0-moddb.v1.json")?;
    let mut count = 0;
    for name in files.iter().filter(|name| name.ends_with(".jsonl")) {
        for line in fs::read_to_string(dir.join(name))?.lines() {
            let record: Value = serde_json::from_str(line)?;
            let errors: Vec<String> = records
                .iter_errors(&record)
                .map(|e| e.to_string())
                .collect();
            assert!(errors.is_empty(), "{}: {errors:?}", record["id"]);
            count += 1;
        }
    }
    assert_eq!(count, 5044);

    let slices = schema("slice.v1.json")?;
    let committed = repo_root()?.join("tests/crosscheck/fixtures-inventory/slices");
    for name in ["L0-M1.toml", "L0-M1-untagged.toml"] {
        let text = fs::read_to_string(dir.join(name))?;
        assert!(
            fs::read_to_string(committed.join(name))? == text,
            "{name} differs from the generated slice"
        );
        let slice: Value = toml::from_str(&text)?;
        assert!(slices.is_valid(&slice), "{name} does not match slice.v1");
    }

    emitted("gen_l0", &[], &files)?;
    for (name, bytes) in files.iter().zip(&first) {
        assert!(
            &fs::read(dir.join(name))? == bytes,
            "{name} differs between two runs"
        );
    }
    Ok(())
}

fn read_tree(dir: &std::path::Path) -> Result<std::collections::BTreeMap<String, Vec<u8>>> {
    let mut files = std::collections::BTreeMap::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|n| anyhow::anyhow!("{n:?}"))?;
        files.insert(name, fs::read(entry.path())?);
    }
    Ok(files)
}

/// Each `harness run` is a fresh container, so two runs that agree byte for byte show the corpus
/// depends only on its seeds; the committed inventory must then be current and covered.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`; takes about 2 minutes"]
fn gen_numerics_is_reproducible_and_covers_the_committed_inventory() -> Result<()> {
    let repo = repo_root()?;
    let dir = repo.join(".cache/harness/gen_numerics");
    stdout_of(&["harness", "run", "gen_numerics"], "")?;
    let first = read_tree(&dir)?;
    stdout_of(&["harness", "run", "gen_numerics"], "")?;
    let second = read_tree(&dir)?;
    assert_eq!(
        first.keys().collect::<Vec<_>>(),
        second.keys().collect::<Vec<_>>()
    );
    for (name, bytes) in &first {
        assert!(second[name] == *bytes, "{name} differs between runs");
    }
    let stdout = stdout_of(&["numerics-scan", "--check"], "")?;
    assert!(stdout.contains("is current"), "{stdout}");
    Ok(())
}

/// PLAN M0-11: `repro` finds the stable selftest producer byte-identical over three runs, and
/// reports the planted one, whose `pairs()` order changes with the per-process string seed, by
/// producer, path, offset and each run's bytes.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn repro_passes_the_stable_producer_and_reports_the_planted_one() -> Result<()> {
    let root = repo_root()?;
    let manifest = fs::read_to_string(root.join("harness/producers.toml"))?;
    let names = ["selftest-producer".to_owned()];
    let stable = compare(&root, &manifest, &names, 3)?;
    assert!(stable.differences.is_empty(), "{:?}", stable.differences);

    let planted = manifest.replace(r#"args = ["stable"]"#, r#"args = ["planted"]"#);
    assert_ne!(planted, manifest);
    let unstable = compare(&root, &planted, &names, 3)?;
    let [difference] = unstable.differences.as_slice() else {
        panic!("{:?}", unstable.differences);
    };
    assert_eq!(difference.producer, "selftest-producer");
    assert_eq!(
        difference.path,
        ".cache/harness/selftest_producer/planted.json"
    );
    let prefix = r#"{"keys":["key"#;
    assert!(difference.offset.is_some_and(|at| at >= prefix.len()));
    let excerpts: BTreeSet<&str> = difference
        .runs
        .iter()
        .map(|run| run.excerpt.as_deref().unwrap_or_default())
        .collect();
    assert!(excerpts.len() > 1, "{excerpts:?}");
    assert!(excerpts.iter().all(|excerpt| excerpt.contains("\"key")));
    Ok(())
}

/// PLAN M0-12: the trace of each empty fixture validates against the trace schema it names, its
/// traced `golden.json` and the trace equal the committed ones byte for byte, its captures are at
/// points of `meta/capture_points.toml`, and the script's own completeness and validity checks
/// passed (it exits non-zero otherwise).
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`; takes about 2 minutes"]
fn trace_of_each_empty_fixture_is_valid_and_matches_its_golden() -> Result<()> {
    let validators = [
        ("trace.v1", schema("trace.v1.json")?),
        ("trace.v2", schema("trace.v2.json")?),
    ];
    let points: toml::Table = toml::from_str(&fs::read_to_string(
        repo_root()?.join("tests/crosscheck/meta/capture_points.toml"),
    )?)?;
    let declared: BTreeSet<&str> = points["point"]
        .as_array()
        .context("no points")?
        .iter()
        .filter_map(|point| point["id"].as_str())
        .collect();
    for id in ["empty-sorceress-l90", "empty-warrior-l1"] {
        let paths = [
            format!("L4/{id}/trace.json"),
            format!("L4/{id}/golden.json"),
        ];
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let dir = emitted("trace", &[&format!("L4/{id}.toml")], &paths)?
            .join("L4")
            .join(id);
        let golden = repo_root()?.join("tests/crosscheck/golden/L4").join(id);
        assert!(
            fs::read(dir.join("golden.json"))? == fs::read(golden.join("golden.json"))?,
            "{id}: the traced golden.json differs from the committed one"
        );
        assert!(
            fs::read(dir.join("trace.json"))? == fs::read(golden.join("trace.json"))?,
            "{id}: the trace differs from the committed one"
        );
        let trace: Value = serde_json::from_slice(&fs::read(dir.join("trace.json"))?)?;
        let (_, validator) = validators
            .iter()
            .find(|(name, _)| trace["schema"] == *name)
            .with_context(|| format!("{id}: the trace names no known schema"))?;
        let errors: Vec<String> = validator
            .iter_errors(&trace)
            .map(|err| err.to_string())
            .collect();
        assert!(errors.is_empty(), "{id}: {errors:?}");
        assert_eq!(trace["input"]["id"], id);
        assert_eq!(trace["calls"][0]["fn"], "calcs.buildOutput");
        let writes = trace["writes"].as_array().context("no writes")?;
        assert!(writes.iter().any(|write| write["path"] == "/Life"));
        let points: BTreeSet<&str> = trace["captures"]
            .as_array()
            .context("no captures")?
            .iter()
            .filter_map(|capture| capture["point"].as_str())
            .collect();
        assert!(points.contains("defence.exit") && points.contains("perform.exit"));
        assert!(points.is_subset(&declared), "{id}: {points:?}");
    }
    Ok(())
}

/// PLAN M0-12: planted writes through aliases of an output are recorded with their writer, and
/// writes that bypass the proxies make the trace fail.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn test_trace_passes_every_case() -> Result<()> {
    let dir = emitted(
        "test_trace",
        &["L4/empty-warrior-l1.toml"],
        &["result.json"],
    )?;
    let text = fs::read_to_string(dir.join("result.json"))?;
    let value: Value = serde_json::from_str(&text)?;
    assert_eq!(value["ok"], true, "{text}");
    Ok(())
}

/// PLAN M0-12: the trace of every active fixture is byte-identical over three fresh containers.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`; takes about 6 minutes"]
fn repro_passes_the_trace_producer() -> Result<()> {
    let root = repo_root()?;
    let manifest = fs::read_to_string(root.join("harness/producers.toml"))?;
    let report = compare(&root, &manifest, &["trace".to_owned()], 3)?;
    assert!(report.differences.is_empty(), "{:?}", report.differences);
    Ok(())
}

/// The JSON lines of `text`, checked to be in strictly ascending `id` order.
fn records_by_id(text: &str) -> Result<Vec<Value>> {
    let records: Vec<Value> = text
        .lines()
        .map(serde_json::from_str)
        .collect::<serde_json::Result<_>>()?;
    for pair in records.windows(2) {
        assert!(
            pair[0]["id"].as_str() < pair[1]["id"].as_str(),
            "{}",
            pair[1]["id"]
        );
    }
    Ok(records)
}

type Lines = std::collections::BTreeMap<String, Value>;

/// Runs `gen_l1` and checks its records; returns them by line, and the summary.
/// The sha256 of `gen_l1`'s `parse.jsonl` at the pin, the active L4 fixtures and the `forms` and
/// `bindings` lines, recorded when the `jewelFuncList` groups joined the `bindings` lines, which
/// answer with their function's result, and every other record was shown to be unchanged but for
/// its `bindings` origin. A change of pin, fixtures, `forms` or `bindings` lines updates it.
const GEN_L1_PARSE_SHA256: &str =
    "a2de32311bf3c46085335e828911a3dcbb1cb109e71f655f72c0822dde90eb2f";

fn gen_l1_records() -> Result<(Lines, Value)> {
    let dir = emitted("gen_l1", &["L4"], &["parse.jsonl", "summary.json"])?;
    let bytes = fs::read(dir.join("parse.jsonl"))?;
    assert_eq!(xtask::sha256_hex(&bytes), GEN_L1_PARSE_SHA256);
    let parse = records_by_id(std::str::from_utf8(&bytes)?)?;
    let summary: Value = serde_json::from_slice(&fs::read(dir.join("summary.json"))?)?;
    assert_eq!(summary["records"], parse.len());
    assert!(summary["special"].as_u64() > Some(0));
    let validator = schema("l1-parse.v1.json")?;
    let mut lines = Lines::new();
    for record in parse {
        assert_valid(&validator, &record);
        if !record["special_pattern"].is_null() {
            assert!(
                record["form"].is_null() && record["extra"].is_null(),
                "{record}"
            );
        }
        let line = record["line"].as_str().context("no line")?.to_owned();
        lines.insert(line, record);
    }
    Ok((lines, summary))
}

/// The ids a summary lists under `name`; canon encodes an empty list as `{"$t":"empty"}`.
fn summary_ids<'a>(summary: &'a Value, name: &str) -> BTreeSet<&'a str> {
    let ids = summary[name].as_array().into_iter().flatten();
    ids.filter_map(Value::as_str).collect()
}

/// PLAN M2-03: at least 10,000 lines, every origin present, `forms` raise lines checked, and tie
/// results, `uncached` answers and the summary's id lists consistent with the records.
fn check_sources_ties_and_cache(lines: &Lines, summary: &Value) -> Result<()> {
    assert!(lines.len() >= 10_000, "{} lines", lines.len());
    let origins = [
        "modcache", "tree", "unique", "rare", "itemmod", "gem", "fixture", "forms", "bindings",
    ];
    for origin in origins {
        assert!(
            summary["origins"][origin].as_u64() > Some(0),
            "no {origin} line"
        );
    }
    assert!(summary["raised"].as_u64() > Some(0), "no forms line raises");
    let tied = summary_ids(summary, "order_dependent");
    let differs = summary_ids(summary, "cache_differs");
    let ids: BTreeSet<&str> = lines.values().filter_map(|r| r["id"].as_str()).collect();
    for record in lines.values() {
        let id = record["id"].as_str().context("no id")?;
        let own = serde_json::json!({ "extra": record["extra"], "mods": record["mods"] });
        let results = record["tie_results"].as_array();
        assert_eq!(results.is_some(), tied.contains(id), "{record}");
        if let Some(results) = results {
            assert!(results.contains(&own), "{record}");
            let distinct: BTreeSet<String> = results.iter().map(Value::to_string).collect();
            assert_eq!(distinct.len(), results.len(), "{record}");
        }
        assert_eq!(
            record.get("uncached").is_some(),
            differs.contains(id),
            "{record}"
        );
        if let Some(uncached) = record.get("uncached") {
            assert_ne!(uncached, &own, "{record}");
        }
    }
    for id in summary_ids(summary, "mutates_tables") {
        assert!(
            ids.contains(id),
            "{id} changed a parser table but has no record"
        );
    }
    let rounded = "5% of Physical Damage from Hits taken as Damage of a Random Element";
    let record = lines.get(rounded).context("no ModCache-rounded line")?;
    assert!(
        has_origin(record, "modcache") && record.get("uncached").is_some(),
        "{record}"
    );
    Ok(())
}

fn assert_valid(validator: &jsonschema::Validator, record: &Value) {
    let errors: Vec<String> = validator
        .iter_errors(record)
        .map(|e| e.to_string())
        .collect();
    assert!(errors.is_empty(), "{}: {errors:?}", record["id"]);
}

fn has_origin(record: &Value, origin: &str) -> bool {
    record["origin"]
        .as_array()
        .is_some_and(|o| o.iter().any(|v| v == origin))
}

/// PoB's `StripEscapes` (`^<digit>` and `^x<6 hex>` colour codes removed), then the `%s` trim
/// of `ConfigTab`.
fn strip_custom_mod(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'^' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
            i += 2;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let mut stripped = Vec::new();
    let mut i = 0;
    while i < out.len() {
        let hex = out.get(i + 2..i + 8);
        if out[i] == b'^'
            && out.get(i + 1) == Some(&b'x')
            && hex.is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit))
        {
            i += 8;
        } else {
            stripped.push(out[i]);
            i += 1;
        }
    }
    let lua_space = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c');
    String::from_utf8_lossy(&stripped)
        .trim_matches(lua_space)
        .to_owned()
}

/// Every non-blank custom-mod line of the active L4 fixtures is a fully parsed `fixture` line.
fn check_fixture_lines(lines: &Lines) -> Result<()> {
    let root = repo_root()?;
    let path = root.join("tests/crosscheck/fixtures-inventory/fixtures.toml");
    let inventory: toml::Table = toml::from_str(&fs::read_to_string(path)?)?;
    let entries = inventory["fixture"].as_array().context("no fixtures")?;
    let active = entries
        .iter()
        .filter(|e| e["level"].as_str() == Some("L4") && e["status"].as_str() == Some("active"));
    for entry in active {
        let id = entry["id"].as_str().context("no id")?;
        let file = root.join(format!("tests/crosscheck/fixtures/L4/{id}.toml"));
        let fixture: toml::Table = toml::from_str(&fs::read_to_string(file)?)?;
        let text = fixture["config"]["custom_mods"]
            .as_str()
            .context("no custom_mods")?;
        for line in text
            .split('\n')
            .map(strip_custom_mod)
            .filter(|l| !l.is_empty())
        {
            let record = lines
                .get(&line)
                .with_context(|| format!("{line:?} is not in L1"))?;
            assert!(has_origin(record, "fixture"), "{record}");
            let mods = record["mods"].as_array().is_some_and(|m| !m.is_empty());
            assert!(mods && record["extra"].is_null(), "{record}");
        }
    }
    Ok(())
}

fn fully_parsed(record: &Value) -> bool {
    record["mods"].is_array() && record["extra"].is_null()
}

/// Walks a node's stat lines as `ProcessStats` does: each line it reaches is an L1 tree line, and
/// one PoB does not fully parse is joined with the following lines, each attempt an L1 line, up
/// to the first that parses, whose lines PoB then skips. Returns the number of pairs tried.
fn check_stats(lines: &Lines, stats: &[String]) -> Result<usize> {
    let (mut i, mut pairs) = (0, 0);
    while i < stats.len() {
        let record = lines.get(&stats[i]);
        assert!(
            record.is_some_and(|r| has_origin(r, "tree")),
            "{:?} is not in L1",
            stats[i]
        );
        let mut next = i + 1;
        if !record.is_some_and(fully_parsed) {
            for end in i + 1..stats.len() {
                let comb = stats[i..=end].join(" ");
                let tried = lines
                    .get(&comb)
                    .with_context(|| format!("{comb:?} is not in L1"))?;
                pairs += usize::from(end == i + 1);
                if fully_parsed(tried) {
                    next = end + 1;
                    break;
                }
            }
        }
        i = next;
    }
    Ok(pairs)
}

/// Runs `gen_l2`, validates its records and checks their stat lines against L1.
fn check_l2(lines: &Lines) -> Result<()> {
    let dir = emitted("gen_l2", &[], &["nodes.jsonl", "summary.json"])?;
    let nodes = records_by_id(&fs::read_to_string(dir.join("nodes.jsonl"))?)?;
    let strings = |value: &Value| -> Vec<String> {
        let items = value.as_array().into_iter().flatten();
        items
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    };
    let validator = schema("l2-nodes.v1.json")?;
    let mut pairs = 0;
    for node in &nodes {
        assert_valid(&validator, node);
        let stats = strings(&node["stats"]);
        pairs += check_stats(lines, &stats)?;
        for line in strings(&node["unparsed"]) {
            assert!(stats.contains(&line) && lines.contains_key(&line), "{node}");
        }
    }
    eprintln!("gen_l2: {pairs} stat lines tried with the next");
    assert!(pairs > 0, "no stat line was combined with the next");
    let option = nodes.iter().find(|node| node["id"] == "node:10100/1");
    assert_eq!(option.context("no option")?["mods"][0]["name"], "Str");
    let inc = lines.get("15% increased Damage with Hits against Blinded Enemies");
    assert_eq!(inc.context("no INC line")?["form"], "INC");
    Ok(())
}

/// PLAN M1-12 and M2-03 at the pin: every record matches its schema, the corpus has every origin
/// and consistent tie and cache records, every non-blank custom-mod line of the active fixtures
/// parses fully, every L2 stat line is covered by L1, and both producers reproduce over three
/// fresh containers.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`; takes about 10 minutes"]
fn gen_l1_and_gen_l2_cover_the_tree_and_fixtures_and_reproduce() -> Result<()> {
    let (lines, summary) = gen_l1_records()?;
    check_sources_ties_and_cache(&lines, &summary)?;
    check_fixture_lines(&lines)?;
    check_l2(&lines)?;
    let root = repo_root()?;
    let manifest = fs::read_to_string(root.join("harness/producers.toml"))?;
    let producers = ["gen_l1".to_owned(), "gen_l2".to_owned()];
    let report = compare(&root, &manifest, &producers, 3)?;
    assert!(report.differences.is_empty(), "{:?}", report.differences);
    Ok(())
}

/// The keys of PoB's `Data/ModCache.lua` at the pin: each `c["<key>"]=` line, unescaped.
fn modcache_keys() -> Result<BTreeSet<String>> {
    let root = repo_root()?;
    let path = PobLock::load(&root)?
        .checkout(&root)
        .join("src/Data/ModCache.lua");
    let mut keys = BTreeSet::new();
    for line in fs::read_to_string(path)?.lines() {
        let Some(rest) = line.strip_prefix("c[\"") else {
            continue;
        };
        let (quoted, _) = rest.split_once("\"]=").context("no end of key")?;
        let mut key = String::new();
        let mut chars = quoted.chars();
        while let Some(c) = chars.next() {
            let c = if c == '\\' {
                match chars.next() {
                    Some('n') => '\n',
                    Some(e @ ('\\' | '"')) => e,
                    other => anyhow::bail!("escape {other:?} in {line}"),
                }
            } else {
                c
            };
            key.push(c);
        }
        keys.insert(key);
    }
    Ok(keys)
}

/// The cases of `synthetic.jsonl` (docs/design/crosscheck.md §8.3).
const SYNTHETIC_CASES: [&str; 9] = [
    "ambiguous",
    "retry_order1",
    "retry_order2",
    "unmatched_suffix",
    "no_match",
    "tie_index",
    "tie_end",
    "tie_patlen",
    "tie_full",
];

/// PLAN M2-04 at the pin: every record matches its schema and is no ModCache key, its candidates
/// come in PoB's order of preference, every case but `tie_full` has at least 50 lines, `tie_full`
/// has none because no two patterns of equal length overlap, tied lines carry their tie results,
/// and the producer reproduces over three fresh containers.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`; takes about 15 minutes"]
fn gen_l1_synth_covers_every_case_apart_from_modcache_and_reproduces() -> Result<()> {
    let dir = emitted("gen_l1_synth", &[], &["synthetic.jsonl", "summary.json"])?;
    let records = records_by_id(&fs::read_to_string(dir.join("synthetic.jsonl"))?)?;
    let summary: Value = serde_json::from_slice(&fs::read(dir.join("summary.json"))?)?;
    assert_eq!(summary["records"], records.len());
    let validator = schema("l1-parse.v1.json")?;
    let modcache = modcache_keys()?;
    assert!(modcache.len() > 10_000, "{} ModCache keys", modcache.len());
    let tied = summary_ids(&summary, "order_dependent");
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    for record in &records {
        assert_valid(&validator, record);
        assert_eq!(
            record["origin"],
            serde_json::json!(["synthetic"]),
            "{record}"
        );
        let line = record["line"].as_str().context("no line")?;
        assert!(!modcache.contains(line), "a ModCache key: {line:?}");
        let id = record["id"].as_str().context("no id")?;
        let case = record["case"].as_str().context("no case")?;
        assert_eq!(
            record.get("tie_results").is_some(),
            tied.contains(id),
            "{record}"
        );
        assert!(case != "tie_full" || tied.contains(id), "{record}");
        *counts.entry(case).or_default() += 1;
        let candidates = record["candidates"].as_array().context("no candidates")?;
        let rank = |c: &Value| {
            let length = c["pattern"].as_str().map(str::len);
            (
                c["start"].as_u64(),
                Reverse(c["end"].as_u64()),
                Reverse(length),
            )
        };
        assert!(
            candidates.windows(2).all(|w| rank(&w[0]) <= rank(&w[1])),
            "{record}"
        );
    }
    let overlaps = summary["overlaps"].as_object().context("no overlaps")?;
    let full: u64 = overlaps.values().filter_map(|t| t["full"].as_u64()).sum();
    for case in SYNTHETIC_CASES {
        let count = counts.get(case).copied().unwrap_or(0);
        assert_eq!(summary["cases"][case], count, "{case}");
        if case == "tie_full" && full == 0 {
            assert_eq!(count, 0, "a full tie without an equal-length overlap");
        } else {
            assert!(count >= 50, "{case}: {count} lines");
        }
    }
    repro_passes(&["gen_l1_synth"])
}

/// A checkout at `target/` holding this repository's `harness/` and the pinned PoB checkout,
/// world-searchable as the container user needs.
fn harness_copy() -> Result<tempfile::TempDir> {
    let repo = repo_root()?;
    let target = repo.join("target");
    fs::create_dir_all(&target)?;
    let root = tempfile::Builder::new()
        .prefix("tree-pin-")
        .tempdir_in(&target)?;
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o755))?;
    let pob = PobLock::load(&repo)?.checkout(&repo);
    let pob_parent = root.path().join(".cache/pob");
    fs::create_dir_all(&pob_parent)?;
    for (src, dest) in [
        (repo.join("harness"), root.path()),
        (pob, pob_parent.as_path()),
    ] {
        let status = Command::new("cp").arg("-a").arg(&src).arg(dest).status()?;
        assert!(status.success(), "copying {}", src.display());
    }
    Ok(root)
}

/// The harness stages the lock's pin for every run, and a script that reads the tree stops before
/// it writes anything when the lock names another tree than PoB's latest.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`; takes about 1 minute"]
fn gen_l2_under_a_lock_naming_another_tree_writes_nothing() -> Result<()> {
    let root = harness_copy()?;
    let out = root.path().join(".cache/harness/gen_l2");
    xtask::harness::run(root.path(), "gen_l2", &[])?;
    assert!(out.join("summary.json").is_file());
    fs::remove_dir_all(&out)?;
    let lock_path = root.path().join("harness/pob.lock.toml");
    let lock = fs::read_to_string(&lock_path)?;
    let pinned = format!(
        "tree_version = \"{}\"",
        PobLock::load(root.path())?.tree_version
    );
    assert!(lock.contains(&pinned), "{lock}");
    fs::write(&lock_path, lock.replace(&pinned, "tree_version = \"0_0\""))?;
    let err = xtask::harness::run(root.path(), "gen_l2", &[]).unwrap_err();
    assert!(
        format!("{err:#}").contains("nothing was written"),
        "{err:#}"
    );
    assert!(!out.exists());
    Ok(())
}

/// PLAN M0-13: the dumped headline keys, and the generator that reads them, are byte-identical
/// over three runs.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn repro_passes_the_dump_meta_and_headline_keys_producers() -> Result<()> {
    repro_passes(&["dump-meta", "headline-keys"])
}

/// PLAN M0-13: the host generators of the M0-13 meta files are byte-identical over three runs.
#[test]
#[ignore = "needs `cargo xtask pob fetch`"]
fn repro_passes_the_meta_generators() -> Result<()> {
    repro_passes(&[
        "trace-aggregate",
        "stages-static",
        "parser-sections",
        "mechanic-discovery",
    ])
}

fn repro_passes(names: &[&str]) -> Result<()> {
    let root = repo_root()?;
    let manifest = fs::read_to_string(root.join("harness/producers.toml"))?;
    let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
    let report = compare(&root, &manifest, &names, 3)?;
    assert!(report.differences.is_empty(), "{:?}", report.differences);
    Ok(())
}

/// PLAN M2-02 at the pin: the luapat corpus samples every pattern list parseMod searches, has
/// hand-picked and random cases, reaches the depth limit and every other matcher error, and
/// reproduces over three fresh containers.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`; takes about 3 minutes"]
fn gen_luapat_covers_every_pattern_list_and_error_and_reproduces() -> Result<()> {
    let dir = emitted("gen_luapat", &[], &["luapat.jsonl", "summary.json"])?;
    let summary: Value = serde_json::from_str(&fs::read_to_string(dir.join("summary.json"))?)?;
    for source in [
        "jewelFuncList",
        "specialModList",
        "preFlagList",
        "preSkillNameList",
        "formList",
        "modTagList",
        "skillNameList",
        "flagTypes",
        "penTypes",
        "modNameList",
        "baseCostTypes",
        "costTypes",
        "modFlagList",
        "suffixTypes",
        "targeted",
        "random",
    ] {
        let tally = &summary["sources"][source];
        assert!(tally["match"].as_u64() > Some(0), "{source}: {tally}");
        assert!(tally["miss"].as_u64() > Some(0), "{source}: {tally}");
    }
    let errors = summary["errors"].as_object().context("no errors")?;
    assert_eq!(errors.len(), 9, "{errors:?}");
    assert!(errors.contains_key("pattern too complex"), "{errors:?}");
    let mut last = String::new();
    for line in fs::read_to_string(dir.join("luapat.jsonl"))?.lines() {
        let record: Value = serde_json::from_str(line)?;
        let id = record["id"].as_str().context("no id")?.to_owned();
        assert!(id > last, "{id} after {last}");
        assert!(
            record["init"].is_i64() && record["plain"].is_boolean(),
            "{record}"
        );
        assert!(
            record["pattern"].is_string() && record["subject"].is_string(),
            "{record}"
        );
        last = id;
    }
    let root = repo_root()?;
    let manifest = fs::read_to_string(root.join("harness/producers.toml"))?;
    let report = compare(&root, &manifest, &["gen_luapat".to_owned()], 3)?;
    assert!(report.differences.is_empty(), "{:?}", report.differences);
    Ok(())
}

/// PLAN M2-27 at the pin: every record matches `l3-items.v1`, each variant of a unique is its own
/// record with that variant selected, every item of the active fixtures is recorded, and the
/// producer reproduces over three fresh containers.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`; takes about 15 minutes"]
fn gen_l3_records_every_variant_and_fixture_item_and_reproduces() -> Result<()> {
    let (dir, written) = run_fresh("gen_l3", &["L4", "L3/paste.jsonl"])?;
    let (parts, rest) = written.split_at(written.len().saturating_sub(2));
    assert_eq!(rest, ["summary.json", "parse.jsonl"]);
    let mut text = String::new();
    for (n, part) in (1..).zip(parts) {
        assert_eq!(*part, format!("items/{n:03}.jsonl"));
        let part_text = fs::read_to_string(dir.join(part))?;
        assert!(
            part_text.len() <= 64 << 20,
            "{part}: {} bytes",
            part_text.len()
        );
        text.push_str(&part_text);
    }
    let items = records_by_id(&text)?;
    let summary: Value = serde_json::from_slice(&fs::read(dir.join("summary.json"))?)?;
    assert_eq!(summary["total"], items.len());
    let validator = schema("l3-items.v1.json")?;
    for item in &items {
        assert_valid(&validator, item);
    }
    let by_id = |id: &str| items.iter().find(|item| item["id"] == id);
    for v in 1..=3 {
        let anvil = by_id(&format!("unique:The Anvil, Bloodstone Amulet#v{v}"));
        assert_eq!(anvil.context("no Anvil variant")?["parsed"]["variant"], v);
    }
    let club = by_id("fixture:proj-dual-wield-warrior-l50#1").context("no fixture item")?;
    assert_eq!(club["parsed"]["baseName"], "Wooden Club");
    assert!(summary["records"]["rare"].as_u64() > Some(100), "{summary}");
    let root = repo_root()?;
    let pastes = records_by_id(&fs::read_to_string(
        root.join("tests/crosscheck/fixtures/L3/paste.jsonl"),
    )?)?;
    let paste_schema = schema("l3-paste.v1.json")?;
    for paste in &pastes {
        assert_valid(&paste_schema, paste);
    }
    assert_eq!(summary["records"]["paste"], pastes.len());
    let pasted = by_id("paste:game-rare-armour-runes-fractured-desecrated").context("no paste")?;
    let parsed = &pasted["parsed"];
    assert_eq!(
        (&parsed["fractured"], &parsed["desecrated"]),
        (&Value::Bool(true), &Value::Bool(true))
    );
    assert_eq!(parsed["itemSocketCount"], 2);
    let manifest = fs::read_to_string(root.join("harness/producers.toml"))?;
    let report = compare(&root, &manifest, &["gen_l3".to_owned()], 3)?;
    assert!(report.differences.is_empty(), "{:?}", report.differences);
    Ok(())
}
