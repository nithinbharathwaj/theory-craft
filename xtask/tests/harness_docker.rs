//! Smoke tests of docs/design/crosscheck.md §2 under the full flag set. They need Docker and the
//! pinned checkout, so they are ignored by default. Run them with
//! `cargo xtask pob fetch && cargo test -p xtask --test harness_docker -- --ignored`.

use std::io::Write;
use std::process::{Command, Output, Stdio};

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
