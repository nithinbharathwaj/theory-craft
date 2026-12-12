//! Runs a child process and reads its stdout under a byte cap.

use std::io::Write as _;
use std::process::{Command, ExitStatus, Stdio};

use anyhow::{Context, Result, ensure};
use tc_judge::driver::read_capped;

/// Runs `command` with no stdin and returns its stdout. It reads at most `cap + 1` bytes, and
/// kills the child and fails if there are more. Fails if the child exits unsuccessfully. `what`
/// names the command in errors. Stderr is left as the caller configured it.
pub fn stdout_capped(command: &mut Command, what: &str, cap: u64) -> Result<Vec<u8>> {
    let (status, out) = output_capped(command, what, cap)?;
    ensure!(status.success(), "{what} failed: {status}");
    Ok(out)
}

/// [`stdout_capped`], returning the exit status instead of failing on an unsuccessful one.
pub fn output_capped(command: &mut Command, what: &str, cap: u64) -> Result<(ExitStatus, Vec<u8>)> {
    run_capped(command, None, what, cap)
}

/// [`stdout_capped`], with `input` written to the child's stdin and stdin closed after it.
pub fn stdout_capped_with_input(
    command: &mut Command,
    input: &[u8],
    what: &str,
    cap: u64,
) -> Result<Vec<u8>> {
    let (status, out) = run_capped(command, Some(input), what, cap)?;
    ensure!(status.success(), "{what} failed: {status}");
    Ok(out)
}

/// Runs `command` with `input` on its stdin, or none, and reads its stdout under `cap`.
fn run_capped(
    command: &mut Command,
    input: Option<&[u8]>,
    what: &str,
    cap: u64,
) -> Result<(ExitStatus, Vec<u8>)> {
    let stdin = if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    };
    let mut child = command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {what}"))?;
    let writer = child.stdin.take();
    let stdout = child.stdout.take().context("stdout is piped")?;
    let (written, out) = std::thread::scope(|scope| {
        let written = scope.spawn(move || match (writer, input) {
            (Some(mut writer), Some(input)) => writer.write_all(input),
            _ => Ok(()),
        });
        let out = read_capped("process output", stdout, cap);
        if out.is_err() {
            // The read already failed; the child is only being cleaned up, which also ends
            // a write blocked on its stdin.
            let _ = child.kill();
        }
        (written.join(), out)
    });
    let out = match out {
        Ok(out) => out,
        Err(err) => {
            let _ = child.wait();
            return Err(err).with_context(|| format!("reading the output of {what}"));
        }
    };
    let status = child
        .wait()
        .with_context(|| format!("waiting for {what}"))?;
    match written {
        Ok(Ok(())) => Ok((status, out)),
        Ok(Err(err)) => Err(err).with_context(|| format!("writing the input of {what}")),
        Err(_) => anyhow::bail!("writing the input of {what} panicked"),
    }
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
    fn stdout_capped_with_input_feeds_the_child_its_stdin() {
        let input = vec![b'x'; 1 << 20];
        let out = stdout_capped_with_input(&mut sh("wc -c"), &input, "wc", 64).unwrap();
        assert_eq!(String::from_utf8(out).unwrap().trim(), "1048576");
        let err = stdout_capped_with_input(&mut sh("cat"), &input, "cat", 16).unwrap_err();
        assert!(format!("{err:#}").contains("over the cap of 16"), "{err:#}");
        assert!(stdout_capped_with_input(&mut sh("cat >/dev/null; exit 3"), b"x", "f", 8).is_err());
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

    #[test]
    fn output_capped_returns_a_failing_status_with_its_output() {
        let (status, out) = output_capped(&mut sh("printf ab; exit 3"), "sh", 4).unwrap();
        assert_eq!((status.code(), out.as_slice()), (Some(3), &b"ab"[..]));
    }
}
