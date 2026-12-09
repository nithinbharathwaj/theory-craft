//! Runs a child process and reads its stdout under a byte cap.

use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use tc_crosscheck::driver::read_capped;

/// Runs `command` with no stdin and returns its stdout. It reads at most `cap + 1` bytes, and
/// kills the child and fails if there are more. Fails if the child exits unsuccessfully. `what`
/// names the command in errors. Stderr is left as the caller configured it.
pub fn stdout_capped(command: &mut Command, what: &str, cap: u64) -> Result<Vec<u8>> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {what}"))?;
    let stdout = child.stdout.take().context("stdout is piped")?;
    let out = match read_capped("process output", stdout, cap) {
        Ok(out) => out,
        Err(err) => {
            // The read already failed; the child is only being cleaned up.
            let _ = child.kill();
            let _ = child.wait();
            return Err(err).with_context(|| format!("reading the output of {what}"));
        }
    };
    let status = child
        .wait()
        .with_context(|| format!("waiting for {what}"))?;
    ensure!(status.success(), "{what} failed: {status}");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn stdout_capped_returns_output_up_to_the_cap() {
        let out = stdout_capped(&mut sh("printf 1234"), "printf", 4).unwrap();
        assert_eq!(out, b"1234");
    }

    #[test]
    fn stdout_capped_over_the_cap_or_failing_is_an_error() {
        let err = stdout_capped(&mut sh("printf 12345"), "printf", 4).unwrap_err();
        assert!(format!("{err:#}").contains("over the cap of 4"), "{err:#}");
        assert!(stdout_capped(&mut sh("exec yes"), "yes", 1 << 16).is_err());
        let err = stdout_capped(&mut sh("exit 3"), "exit", 4).unwrap_err();
        assert!(err.to_string().contains("exit failed"), "{err}");
        assert!(stdout_capped(&mut Command::new("/nonexistent/x"), "x", 4).is_err());
    }
}
