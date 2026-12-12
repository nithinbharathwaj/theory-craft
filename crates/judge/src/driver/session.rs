//! Runs a candidate over protocol v1 with the driver's timeouts and byte caps.
//!
//! Any protocol violation, crash, timeout or cap hit makes that item an `ERROR` outcome; the
//! candidate is then killed and a fresh one serves the next item. Nothing here blocks without a
//! deadline: requests go through a writer thread and responses through a reader thread.

use std::io::{self, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::excerpt;
use super::log::{Log, drain_stderr};
use super::protocol::{self, Request, Response};
use super::results::{ItemResult, Outcome};
use super::sandbox::{Launch, cleanup};
use crate::{Error, Mismatch};

/// Timeouts and byte caps of one run (design note §14.2).
#[derive(Debug, Clone)]
pub struct Limits {
    /// The longest wait for one response.
    pub per_item: Duration,
    /// The longest whole run.
    pub per_run: Duration,
    /// The largest response frame, and the largest re-serialised output of one item.
    pub response_cap: u32,
    /// The most response bytes over the run, across restarts.
    pub run_cap: u64,
    /// The most bytes of escaped candidate stderr and cleanup errors logged over the run.
    pub log_cap: usize,
    /// The longest one cleanup command (`docker kill`, `docker rm`) may take.
    pub cleanup: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            per_item: Duration::from_secs(30),
            per_run: Duration::from_secs(30 * 60),
            response_cap: 4 << 20,
            run_cap: 512 << 20,
            log_cap: 64 << 10,
            cleanup: Duration::from_secs(10),
        }
    }
}

/// Evaluates `requests` in order, starting candidates with `launch(n)` as needed. Candidate
/// stderr and cleanup failures go to `log`, escaped, within `limits.log_cap` for the whole run.
pub fn run(
    requests: &[Request],
    launch: impl FnMut(u32) -> Launch,
    limits: &Limits,
    log: impl Write + Send + 'static,
) -> Vec<ItemResult> {
    let mut session = Session {
        launch,
        limits,
        deadline: Instant::now() + limits.per_run,
        used: 0,
        spawned: 0,
        current: None,
        log: Arc::new(Mutex::new(Log::new(Box::new(log), limits.log_cap))),
    };
    let results = requests
        .iter()
        .map(|request| {
            let outcome = session.evaluate(request).unwrap_or_else(|failure| {
                session.stop();
                Outcome::Error {
                    reason: failure.reason(),
                }
            });
            ItemResult {
                id: request.id.clone(),
                outcome,
            }
        })
        .collect();
    session.stop();
    results
}

/// Why an item failed; [`Failure::reason`] is the only place it becomes text.
#[derive(Debug)]
enum Failure {
    RunTimeout,
    RunCap,
    EmptyArgv,
    Start(io::ErrorKind),
    InputClosed,
    InputBlocked,
    ItemTimeout(Duration),
    Exited,
    EncodeRequest,
    ReadFailed(io::ErrorKind),
    FrameTooLarge,
    Truncated(&'static str),
    Malformed,
    WrongId,
    OutputTooLarge,
}

impl Failure {
    fn reason(&self) -> String {
        excerpt(&match self {
            Self::RunTimeout => "run timeout exceeded".to_owned(),
            Self::RunCap => "run byte cap exceeded".to_owned(),
            Self::EmptyArgv => "empty candidate argv".to_owned(),
            Self::Start(kind) => format!("candidate failed to start: {kind}"),
            Self::InputClosed => "candidate closed its input".to_owned(),
            Self::InputBlocked => "candidate is not reading its input".to_owned(),
            Self::ItemTimeout(wait) => format!("no response within {}ms", wait.as_millis()),
            Self::Exited => "candidate exited without responding".to_owned(),
            Self::EncodeRequest => "request could not be encoded".to_owned(),
            Self::ReadFailed(kind) => format!("reading the response failed: {kind}"),
            Self::FrameTooLarge => "response frame over the cap".to_owned(),
            Self::Truncated(what) => format!("truncated {what}"),
            Self::Malformed => "malformed response".to_owned(),
            Self::WrongId => "response for another item".to_owned(),
            Self::OutputTooLarge => "output over the cap".to_owned(),
        })
    }
}

struct Session<'a, L> {
    launch: L,
    limits: &'a Limits,
    deadline: Instant,
    used: u64,
    spawned: u32,
    current: Option<Running>,
    log: Arc<Mutex<Log>>,
}

impl<L: FnMut(u32) -> Launch> Session<'_, L> {
    fn evaluate(&mut self, request: &Request) -> Result<Outcome, Failure> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Failure::RunTimeout);
        }
        if self.used > self.limits.run_cap {
            return Err(Failure::RunCap);
        }
        let running = match self.current.take() {
            Some(running) => self.current.insert(running),
            None => {
                let launch = (self.launch)(self.spawned);
                self.spawned += 1;
                let running = Running::start(launch, self.limits.response_cap, &self.log)?;
                self.current.insert(running)
            }
        };
        let (response, frame_bytes) = running.exchange(request, left.min(self.limits.per_item))?;
        let output_bytes = match &response {
            Response::Ok { output, .. } => {
                serde_json::to_vec(output).map_or(u64::MAX, |v| v.len() as u64)
            }
            Response::Error { .. } => 0,
        };
        if output_bytes > u64::from(self.limits.response_cap) {
            return Err(Failure::OutputTooLarge);
        }
        self.used += frame_bytes.max(output_bytes);
        if self.used > self.limits.run_cap {
            return Err(Failure::RunCap);
        }
        Ok(match response {
            Response::Ok { output, .. } => Outcome::Ok { output },
            Response::Error { message, .. } => Outcome::Error {
                reason: excerpt(&format!("candidate: {message}")),
            },
        })
    }

    fn stop(&mut self) {
        if let Some(running) = self.current.take() {
            running.stop(&self.log, self.limits.cleanup);
        }
    }
}

struct Running {
    child: Child,
    requests: SyncSender<Vec<u8>>,
    frames: Receiver<Result<Vec<u8>, Error>>,
    stderr_done: Receiver<()>,
    kill_argv: Option<Vec<String>>,
    remove_argv: Option<Vec<String>>,
}

impl Running {
    fn start(launch: Launch, cap: u32, log: &Arc<Mutex<Log>>) -> Result<Self, Failure> {
        let (program, args) = launch.argv.split_first().ok_or(Failure::EmptyArgv)?;
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Failure::Start(e.kind()))?;
        let (Some(mut stdin), Some(mut stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failure::Start(io::ErrorKind::BrokenPipe));
        };
        // Capacity 1 on both channels bounds what is queued for or read ahead from the candidate.
        let (requests, queued) = sync_channel::<Vec<u8>>(1);
        thread::spawn(move || {
            for payload in queued {
                if protocol::write_frame(&mut stdin, &payload).is_err() {
                    break;
                }
            }
        });
        let (sender, frames) = sync_channel(1);
        thread::spawn(move || {
            while let Some(frame) = protocol::read_frame(&mut stdout, cap).transpose() {
                let last = frame.is_err();
                if sender.send(frame).is_err() || last {
                    break;
                }
            }
        });
        let (done, stderr_done) = sync_channel(1);
        let log = Arc::clone(log);
        thread::spawn(move || {
            drain_stderr(stderr, &log);
            let _ = done.send(());
        });
        Ok(Self {
            child,
            requests,
            frames,
            stderr_done,
            kill_argv: launch.kill_argv,
            remove_argv: launch.remove_argv,
        })
    }

    fn exchange(&mut self, request: &Request, wait: Duration) -> Result<(Response, u64), Failure> {
        let payload = serde_json::to_vec(request).map_err(|_| Failure::EncodeRequest)?;
        // The writer still holding an earlier request means the candidate stopped reading.
        self.requests.try_send(payload).map_err(|e| match e {
            TrySendError::Full(_) => Failure::InputBlocked,
            TrySendError::Disconnected(_) => Failure::InputClosed,
        })?;
        let frame = match self.frames.recv_timeout(wait) {
            // read_frame fails only with these three variants.
            Ok(Err(Error::TooLarge { .. })) => return Err(Failure::FrameTooLarge),
            Ok(Err(Error::Truncated { what })) => return Err(Failure::Truncated(what)),
            Ok(Err(Error::Io { source, .. })) => return Err(Failure::ReadFailed(source.kind())),
            Ok(Err(_)) => return Err(Failure::Malformed),
            Ok(Ok(frame)) => frame,
            Err(RecvTimeoutError::Timeout) => return Err(Failure::ItemTimeout(wait)),
            Err(RecvTimeoutError::Disconnected) => return Err(Failure::Exited),
        };
        let response = protocol::decode_response(&frame, &request.id).map_err(|e| match e {
            Error::Mismatch(Mismatch::ResponseId(_)) => Failure::WrongId,
            _ => Failure::Malformed,
        })?;
        Ok((response, frame.len() as u64 + 4))
    }

    /// Kills the candidate (its container first), reaps it, then removes the container. Killing
    /// the child also unblocks the writer thread with a broken pipe.
    fn stop(mut self, log: &Mutex<Log>, timeout: Duration) {
        if let Some(argv) = &self.kill_argv {
            let _ = cleanup(argv, timeout);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = self.stderr_done.recv_timeout(Duration::from_secs(1));
        let Some(Err(failure)) = self
            .remove_argv
            .as_deref()
            .map(|argv| cleanup(argv, timeout))
        else {
            return;
        };
        if !String::from_utf8_lossy(&failure).contains("No such container")
            && let Ok(mut log) = log.lock()
        {
            log.line("container cleanup failed", &failure);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::log::tests::Shared;

    fn sh(script: &str) -> Launch {
        Launch {
            argv: vec!["sh".into(), "-c".into(), script.into()],
            kill_argv: None,
            remove_argv: None,
        }
    }

    fn requests(ids: &[&str]) -> Vec<Request> {
        let request = |id: &str| Request {
            id: id.into(),
            kind: "selftest".into(),
            input: "x".into(),
            data: None,
        };
        ids.iter().map(|id| request(id)).collect()
    }

    /// Test limits: 300 ms per item, then `edit`.
    fn limits(edit: fn(&mut Limits)) -> Limits {
        let mut limits = Limits {
            per_item: Duration::from_millis(300),
            ..Limits::default()
        };
        edit(&mut limits);
        limits
    }

    /// Runs `ids` with test limits and no log, returning "ok" or the reason per item.
    fn eval(ids: &[&str], launch: impl FnMut(u32) -> Launch) -> Vec<String> {
        outcomes(&run(&requests(ids), launch, &limits(|_| ()), io::sink()))
    }

    /// The shell command consuming one framed request with a one-character id.
    fn read_request() -> String {
        let len = serde_json::to_vec(&requests(&["a"])[0]).unwrap().len();
        format!("head -c {} >/dev/null", len + 4)
    }

    /// A shell `printf` writing one frame of `body` (under 256 bytes, no `%`, `\\` or `'`).
    fn frame(body: &str) -> String {
        format!("printf '\\000\\000\\000\\{:03o}{body}'", body.len())
    }

    fn ok(id: &str) -> String {
        format!(r#"{{"status":"ok","id":"{id}","output":1}}"#)
    }

    /// A candidate answering every request with `body`.
    fn answering(body: &str) -> String {
        format!("while {}; do {}; done", read_request(), frame(body))
    }

    fn outcomes(results: &[ItemResult]) -> Vec<String> {
        let text = |r: &ItemResult| match &r.outcome {
            Outcome::Ok { .. } => "ok".to_owned(),
            Outcome::Error { reason } => reason.clone(),
        };
        results.iter().map(text).collect()
    }

    #[test]
    fn a_well_behaved_candidate_answers_every_item_in_one_spawn() {
        let mut spawns = 0;
        let launch = |_| {
            spawns += 1;
            sh(&answering(&ok("a")))
        };
        let results = run(&requests(&["a", "a"]), launch, &limits(|_| ()), io::sink());
        assert_eq!(
            results[1].outcome,
            Outcome::Ok {
                output: serde_json::json!(1)
            }
        );
        assert_eq!(outcomes(&results), ["ok", "ok"]);
        assert_eq!(spawns, 1);
    }

    #[test]
    fn candidate_errors_are_excerpted_error_outcomes_in_one_spawn() {
        let mut spawns = 0;
        let body = r#"{"status":"error","id":"a","message":"no <kind> [x](y)"}"#;
        let launch = |_| {
            spawns += 1;
            sh(&answering(body))
        };
        assert_eq!(
            eval(&["a", "a"], launch),
            ["candidate: no ?kind? ?x?(y)"; 2]
        );
        assert_eq!(spawns, 1);
    }

    #[test]
    fn malformed_oversized_and_truncated_frames_are_errors() {
        let cases = [
            (
                "printf '\\000\\000\\000\\003abc'; exec sleep 5",
                "malformed response",
            ),
            (
                "printf '\\377\\377\\377\\377'; exec sleep 5",
                "response frame over the cap",
            ),
            ("printf '\\000\\000\\000\\011ab'", "truncated frame payload"),
            ("printf '\\000\\000'", "truncated frame header"),
            (
                &format!("{}; exec sleep 5", frame(&ok("b"))),
                "response for another item",
            ),
        ];
        for (script, expected) in cases {
            let launch = |_| sh(&format!("{}; {script}", read_request()));
            assert_eq!(eval(&["a"], launch), [expected], "{script}");
        }
    }

    #[test]
    fn after_a_crash_or_hang_a_fresh_candidate_serves_the_next_item() {
        for (first, reason) in [
            ("exit 3", "candidate exited without responding"),
            ("exec sleep 5", "no response within 300ms"),
        ] {
            let answer = answering(&ok("a"));
            let launch = |n| sh(if n == 0 { first } else { &answer });
            assert_eq!(eval(&["a", "a"], launch), [reason, "ok"]);
        }
        let missing = |_| Launch {
            argv: vec!["/nonexistent/tc".into()],
            ..sh("")
        };
        assert_eq!(
            eval(&["a"], missing),
            ["candidate failed to start: entity not found"]
        );
        assert_eq!(
            eval(&["a"], |_| Launch {
                argv: vec![],
                ..sh("")
            }),
            ["empty candidate argv"]
        );
    }

    #[test]
    fn the_run_byte_cap_counts_across_restarts_and_accepts_its_exact_value() {
        let once = format!("{}; {}; exit 0", read_request(), frame(&ok("a")));
        let answer = answering(&ok("a"));
        let frame_bytes = ok("a").len() as u64 + 4;
        for (run_cap, last) in [
            (2 * frame_bytes, "ok"),
            (2 * frame_bytes - 1, "run byte cap exceeded"),
        ] {
            let launch = |n| sh(if n == 0 { &once } else { &answer });
            let limits = Limits {
                run_cap,
                ..limits(|_| ())
            };
            let results = run(&requests(&["a", "a", "a"]), launch, &limits, io::sink());
            assert_eq!(
                outcomes(&results),
                ["ok", "candidate exited without responding", last]
            );
        }
    }

    #[test]
    fn run_timeout_ends_the_run_and_the_item_wait_is_clipped_to_it() {
        let answer = answering(&ok("a"));
        let zero_run = limits(|l| l.per_run = Duration::ZERO);
        let results = run(&requests(&["a"]), |_| sh(&answer), &zero_run, io::sink());
        assert_eq!(outcomes(&results), ["run timeout exceeded"]);

        let short_run = limits(|l| {
            (l.per_item, l.per_run) = (Duration::from_secs(5), Duration::from_millis(200))
        });
        let started = Instant::now();
        let results = run(
            &requests(&["a"]),
            |_| sh("exec sleep 5"),
            &short_run,
            io::sink(),
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        let reason = &outcomes(&results)[0];
        let waited = reason
            .strip_prefix("no response within ")
            .and_then(|r| r.strip_suffix("ms"));
        assert!(waited.unwrap().parse::<u64>().unwrap() <= 200, "{reason}");
    }

    #[test]
    fn re_serialised_output_is_capped_per_item_and_counted_per_run() {
        // 1e9 re-serialises as 1000000000.0: the output outgrows its frame.
        let body = r#"{"status":"ok","id":"a","output":[1e9,1e9,1e9,1e9,1e9]}"#;
        let output: serde_json::Value = serde_json::from_str("[1e9,1e9,1e9,1e9,1e9]").unwrap();
        let out_len = serde_json::to_vec(&output).unwrap().len();
        let frame_bytes = body.len() + 4;
        assert!(frame_bytes < out_len);
        let answer = answering(body);
        type Edit = fn(&mut Limits, u32);
        let cases: [(Edit, &str); 3] = [
            (|l, n| l.response_cap = n, "ok"),
            (|l, n| l.response_cap = n - 1, "output over the cap"),
            (|l, n| l.run_cap = u64::from(n) - 1, "run byte cap exceeded"),
        ];
        for (edit, expected) in cases {
            let mut limits = limits(|_| ());
            edit(&mut limits, u32::try_from(out_len).unwrap());
            let results = run(&requests(&["a"]), |_| sh(&answer), &limits, io::sink());
            assert_eq!(outcomes(&results), [expected]);
        }
    }

    #[test]
    fn a_candidate_that_never_reads_cannot_block_the_driver() {
        let ids: Vec<String> = (0..3000).map(|i| format!("i{i}")).collect();
        let mut responses = Vec::new();
        for id in &ids {
            protocol::write_frame(&mut responses, ok(id).as_bytes()).unwrap();
        }
        let path = std::env::temp_dir().join(format!("tc-session-{}.bin", std::process::id()));
        std::fs::write(&path, responses).unwrap();
        let script = format!("cat {}; exec sleep 60", path.display());
        let big = |id: &String| Request {
            id: id.clone(),
            kind: "selftest".into(),
            input: "x".repeat(200),
            data: None,
        };
        let requests: Vec<Request> = ids.iter().map(big).collect();
        let limits =
            limits(|l| (l.per_item, l.per_run) = (Duration::from_secs(1), Duration::from_secs(3)));
        // On a thread, so a regression fails the test instead of hanging the job.
        let (done, finished) = sync_channel(1);
        thread::spawn(move || {
            let _ = done.send(outcomes(&run(
                &requests,
                |_| sh(&script),
                &limits,
                io::sink(),
            )));
        });
        let outcomes = finished
            .recv_timeout(Duration::from_secs(10))
            .expect("run blocked");
        assert!(outcomes.contains(&"candidate is not reading its input".to_owned()));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn candidate_stderr_is_logged_escaped_under_one_cap_for_the_whole_run() {
        let noisy = format!("printf '::error::{}' >&2; exit 1", "x".repeat(100));
        let log = Shared::default();
        run(
            &requests(&["a", "a"]),
            |_| sh(&noisy),
            &limits(|l| l.log_cap = 150),
            log.clone(),
        );
        assert!(
            log.text().starts_with("candidate stderr: :\\:error:\\:xxx"),
            "{}",
            log.text()
        );
        assert_eq!(log.text().len(), 150);
    }

    #[test]
    fn cleanup_failures_are_logged_and_missing_containers_ignored() {
        for (remove, expected) in [
            ("echo boom >&2; exit 1", "container cleanup failed: boom\n"),
            ("echo 'Error: No such container: c' >&2; exit 1", ""),
            ("exit 0", ""),
            ("exec sleep 5", "container cleanup failed: timed out\n"),
        ] {
            let launch = |_| Launch {
                kill_argv: Some(vec!["true".into()]),
                remove_argv: Some(vec!["sh".into(), "-c".into(), remove.into()]),
                ..sh("exit 1")
            };
            let log = Shared::default();
            let started = Instant::now();
            run(
                &requests(&["a"]),
                launch,
                &limits(|l| l.cleanup = Duration::from_millis(300)),
                log.clone(),
            );
            assert!(
                started.elapsed() < Duration::from_secs(3),
                "{:?}",
                started.elapsed()
            );
            assert_eq!(log.text(), expected);
        }
    }
}
