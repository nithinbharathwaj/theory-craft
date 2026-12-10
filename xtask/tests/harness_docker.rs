//! Smoke tests of docs/design/crosscheck.md §2 under the full flag set. They need Docker and the
//! pinned checkout, so they are ignored by default. Run them with
//! `cargo xtask pob fetch && cargo test -p xtask --test harness_docker -- --ignored`.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};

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

/// Runs the batch `script` after removing its output directory, checks that stdout lists
/// exactly `paths`, and returns the output directory.
fn emitted(script: &str, paths: &[&str]) -> Result<PathBuf> {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("no repository root")?
        .to_path_buf();
    let dir = repo.join(".cache/harness").join(script);
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    let stdout = stdout_of(&["harness", "run", script], "")?;
    let prefix = format!(".cache/harness/{script}/");
    let expected: Vec<String> = paths.iter().map(|path| format!("{prefix}{path}")).collect();
    assert_eq!(stdout.lines().collect::<Vec<_>>(), expected);
    Ok(dir)
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn batch_hello_writes_json() -> Result<()> {
    let dir = emitted("hello", &["hello.json"])?;
    let value: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("hello.json"))?)?;
    assert_eq!(value["ok"], true);
    assert_eq!(value["tree_version"], "0_5");
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn test_canon_passes_every_case() -> Result<()> {
    let dir = emitted("test_canon", &["result.json"])?;
    let text = fs::read_to_string(dir.join("result.json"))?;
    let value: serde_json::Value = serde_json::from_str(&text)?;
    assert_eq!(value["ok"], true, "{text}");
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn framed_output_reproduces_text_binary_and_empty_files() -> Result<()> {
    let dir = emitted("emit_test", &["a.txt", "bin/bytes.bin", "empty.txt"])?;
    assert_eq!(fs::read(dir.join("a.txt"))?, b"framed output\n");
    assert_eq!(
        fs::read(dir.join("bin/bytes.bin"))?,
        (0..=255).collect::<Vec<u8>>()
    );
    assert_eq!(fs::read(dir.join("empty.txt"))?, b"");
    Ok(())
}

/// PLAN M1-01: the dump holds all 4,914 tree `0_5` nodes, once each, and every class; its manifest
/// satisfies `dump-data-manifest.v0`; and a second run in a fresh container writes the same node
/// bytes, so PoB's `linkedId` order (crosscheck.md §15) is stable.
#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn dump_data_has_every_node_and_class() -> Result<()> {
    let files = [
        "constants.json",
        "enums.json",
        "classes.json",
        "high_precision_mods.json",
        "tree.json",
        "nodes/part-000.jsonl",
        "manifest.json",
    ];
    let dir = emitted("dump_data", &files)?;
    let read = |name: &str| -> Result<serde_json::Value> {
        Ok(serde_json::from_slice(&fs::read(dir.join(name))?)?)
    };

    let nodes = fs::read(dir.join("nodes/part-000.jsonl"))?;
    let mut ids = Vec::new();
    for line in std::str::from_utf8(&nodes)?.lines() {
        let node: serde_json::Value = serde_json::from_str(line)?;
        ids.push(node["id"].as_u64().context("node without an integer id")?);
    }
    assert_eq!(ids.len(), 4914);
    assert!(
        ids.windows(2).all(|pair| pair[0] < pair[1]),
        "ids not ascending"
    );
    let manifest = read("manifest.json")?;
    assert_eq!(manifest["counts"]["nodes"], 4914);
    let schema: serde_json::Value = serde_json::from_slice(&fs::read(
        dir.join("../../../tests/crosscheck/schema/dump-data-manifest.v0.json"),
    )?)?;
    let validator = jsonschema::validator_for(&schema)?;
    let errors: Vec<String> = validator
        .iter_errors(&manifest)
        .map(|err| err.to_string())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");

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
        "Huntress",
        "Mercenary",
        "Monk",
        "Ranger",
        "Sorceress",
        "Warrior",
        "Witch",
    ];
    assert_eq!(names, expected);
    assert_eq!(manifest["counts"]["classes"], expected.len());

    emitted("dump_data", &files)?;
    assert!(
        fs::read(dir.join("nodes/part-000.jsonl"))? == nodes,
        "node lines differ between two runs"
    );
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn live_hello_gets_its_response() -> Result<()> {
    let requests = "{\"request_id\":7,\"op\":\"hello\"}\n{\"request_id\":8,\"op\":\"nope\"}\n";
    let stdout = stdout_of(&["harness", "run", "oracle"], requests)?;
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        [
            r#"{"request_id":7,"ok":true,"op":"hello"}"#,
            r#"{"request_id":8,"ok":false,"error":"unknown op \"nope\""}"#,
        ]
    );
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
