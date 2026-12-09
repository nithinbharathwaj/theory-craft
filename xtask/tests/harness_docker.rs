//! Smoke tests of docs/design/crosscheck.md §2 under the full flag set. They need Docker and the
//! pinned checkout, so they are ignored by default. Run them with
//! `cargo xtask pob fetch && cargo test -p xtask --test harness_docker -- --ignored`.

use std::io::Write;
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

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn batch_hello_prints_json() -> Result<()> {
    let stdout = stdout_of(&["harness", "run", "hello"], "")?;
    let value: serde_json::Value = serde_json::from_str(&stdout)?;
    assert_eq!(value["ok"], true);
    assert_eq!(value["tree_version"], "0_5");
    Ok(())
}

#[test]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn test_canon_passes_every_case() -> Result<()> {
    let stdout = stdout_of(&["harness", "run", "test_canon"], "")?;
    let value: serde_json::Value = serde_json::from_str(&stdout)?;
    assert_eq!(value["ok"], true, "{stdout}");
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
