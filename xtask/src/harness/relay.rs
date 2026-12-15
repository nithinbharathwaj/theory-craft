//! The live JSON-lines protocol of docs/design/crosscheck.md §11 over a pair of streams, generic
//! so it is tested without Docker: [`Channel`] exchanges one request for its one response under
//! the limits, and [`forward`] relays request lines from a reader through it.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::Value;

/// Limits of the live protocol (§11).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) request_timeout: Duration,
    pub(crate) max_request: usize,
    pub(crate) max_response: u64,
    /// The oracle's total output over a session.
    pub(crate) max_output: u64,
}

pub(crate) const LIVE_LIMITS: Limits = Limits {
    request_timeout: Duration::from_secs(30),
    max_request: 4 << 20,
    max_response: 32 << 20,
    max_output: 1 << 30,
};

/// One oracle's input and output. Any error leaves it out of step with the oracle, which must
/// then be discarded.
pub(crate) struct Channel {
    writer: Sender<String>,
    responses: Receiver<Result<Vec<u8>>>,
    limits: Limits,
}

impl Channel {
    pub(crate) fn new<W, R>(to_oracle: W, from_oracle: R, limits: Limits) -> Self
    where
        W: Write + Send + 'static,
        R: Read + Send + 'static,
    {
        Self {
            writer: spawn_writer(to_oracle),
            responses: spawn_line_reader(from_oracle, limits.max_response, limits.max_output),
            limits,
        }
    }

    /// Sends `request`, one line of JSON, and returns its response line. The deadline runs while
    /// the request is written (on its own thread), so a stalled oracle cannot block the caller.
    pub(crate) fn exchange(&self, request: &str) -> Result<Vec<u8>> {
        let id = request_id(request, self.limits.max_request)?;
        match self.responses.try_recv() {
            Err(TryRecvError::Empty) => {}
            Ok(_) => bail!("the oracle sent a line nobody asked for"),
            Err(TryRecvError::Disconnected) => bail!("the oracle closed its output"),
        }
        self.writer
            .send(request.to_owned())
            .map_err(|_| anyhow!("the oracle stopped reading"))?;
        let line = match self.responses.recv_timeout(self.limits.request_timeout) {
            Ok(line) => line?,
            Err(RecvTimeoutError::Timeout) => {
                bail!("no response within {:?}", self.limits.request_timeout)
            }
            Err(RecvTimeoutError::Disconnected) => bail!("the oracle closed its output"),
        };
        check_response(&line, &id)?;
        Ok(line)
    }

    /// Closes the oracle's input; it must then close its output in time, sending nothing more.
    pub(crate) fn close(self) -> Result<()> {
        drop(self.writer);
        match self.responses.recv_timeout(self.limits.request_timeout) {
            Err(RecvTimeoutError::Disconnected) => Ok(()),
            Ok(_) => bail!("the oracle sent a line nobody asked for"),
            Err(RecvTimeoutError::Timeout) => {
                bail!("the oracle did not close its output after EOF")
            }
        }
    }
}

/// Sends each request line through `channel` and copies exactly one matching response line to
/// `out`. At EOF the oracle's stdin is closed and it must close its output in time.
pub(crate) fn forward(
    requests: impl BufRead,
    channel: Channel,
    out: &mut impl Write,
) -> Result<()> {
    for request in requests.lines() {
        let line = channel.exchange(&request.context("reading a request")?)?;
        out.write_all(&line)?;
        out.flush()?;
    }
    channel.close()
}

fn spawn_writer<W: Write + Send + 'static>(mut to_oracle: W) -> Sender<String> {
    let (tx, rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        for request in rx {
            if writeln!(to_oracle, "{request}")
                .and_then(|()| to_oracle.flush())
                .is_err()
            {
                break;
            }
        }
    });
    tx
}

/// Reads newline-terminated lines of at most `max` bytes (plus the newline), and at most `budget`
/// bytes in all. The channel holds one line, so a flood waits for the relay instead of filling
/// memory.
fn spawn_line_reader<R: Read + Send + 'static>(
    src: R,
    max: u64,
    budget: u64,
) -> Receiver<Result<Vec<u8>>> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut reader = BufReader::new(src);
        let mut left = budget;
        loop {
            let mut line = Vec::new();
            let item = match (&mut reader).take(max + 1).read_until(b'\n', &mut line) {
                Ok(0) => break,
                Ok(n) if n as u64 > left => {
                    Err(anyhow!("the oracle's output exceeds {budget} bytes"))
                }
                Ok(_) if line.ends_with(b"\n") => Ok(line),
                Ok(n) if n as u64 > max => Err(anyhow!("response exceeds {max} bytes")),
                Ok(_) => Err(anyhow!("response truncated at EOF")),
                Err(err) => Err(anyhow!("reading a response: {err}")),
            };
            if let Ok(line) = &item {
                left -= line.len() as u64;
            }
            let failed = item.is_err();
            if tx.send(item).is_err() || failed {
                break;
            }
        }
    });
    rx
}

/// A request is a JSON object of at most `max` bytes with an integer `request_id`.
fn request_id(request: &str, max: usize) -> Result<Value> {
    ensure!(request.len() <= max, "request exceeds {max} bytes");
    let value: Value = serde_json::from_str(request).context("request is not JSON")?;
    let id = value.get("request_id").cloned().unwrap_or(Value::Null);
    ensure!(
        id.is_i64() || id.is_u64(),
        "request needs an integer request_id"
    );
    Ok(id)
}

fn check_response(line: &[u8], id: &Value) -> Result<()> {
    let value: Value = serde_json::from_slice(line).context("response is not JSON")?;
    let got = value.get("request_id");
    ensure!(
        got == Some(id),
        "response request_id {got:?} does not match {id}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, PipeWriter, pipe};
    use std::time::Instant;

    use super::*;

    fn limits(max_response: u64) -> Limits {
        Limits {
            request_timeout: Duration::from_millis(300),
            max_request: 1 << 20,
            max_response,
            max_output: 1 << 20,
        }
    }

    /// A fake oracle: `respond` gets each request line and returns whether to keep serving.
    fn relay(
        requests: &str,
        limits: Limits,
        respond: impl Fn(&str, &mut PipeWriter) -> bool + Send + 'static,
    ) -> Result<String> {
        let (req_r, req_w) = pipe()?;
        let (resp_r, mut resp_w) = pipe()?;
        thread::spawn(move || {
            for line in BufReader::new(req_r).lines() {
                if !line.is_ok_and(|line| respond(&line, &mut resp_w)) {
                    break;
                }
            }
        });
        let mut out = Vec::new();
        let channel = Channel::new(req_w, resp_r, limits);
        forward(Cursor::new(requests.to_owned()), channel, &mut out)?;
        Ok(String::from_utf8(out)?)
    }

    /// `{"request_id":n}` → `{"request_id":n,"ok":true}`
    fn echo(line: &str, w: &mut PipeWriter) -> bool {
        writeln!(w, "{},\"ok\":true}}", &line[..line.len() - 1]).is_ok()
    }

    const TWO: &str = "{\"request_id\":1}\n{\"request_id\":2}\n";

    fn err(result: Result<String>) -> String {
        format!("{:#}", result.unwrap_err())
    }

    #[test]
    fn relays_one_response_per_request() {
        let out = relay(TWO, limits(64), echo).unwrap();
        assert_eq!(
            out,
            "{\"request_id\":1,\"ok\":true}\n{\"request_id\":2,\"ok\":true}\n"
        );
    }

    #[test]
    fn reassembles_split_writes() {
        let out = relay(TWO, limits(64), |line, w| {
            let id = &line[14..15];
            write!(w, "{{\"request_id\":").unwrap();
            w.flush().unwrap();
            thread::sleep(Duration::from_millis(20));
            writeln!(w, "{id}}}").is_ok()
        });
        assert_eq!(out.unwrap(), "{\"request_id\":1}\n{\"request_id\":2}\n");
    }

    #[test]
    fn rejects_truncated_oversized_and_invalid_responses() {
        let truncated = relay(TWO, limits(64), |_, w| {
            write!(w, "{{\"request_id\":1").is_err()
        });
        assert!(err(truncated).contains("truncated"));
        assert!(err(relay(TWO, limits(10), echo)).contains("exceeds 10 bytes"));
        let not_json = relay(TWO, limits(64), |_, w| writeln!(w, "hello").is_ok());
        assert!(err(not_json).contains("not JSON"));
        let wrong_id = relay(TWO, limits(64), |_, w| {
            writeln!(w, "{{\"request_id\":9}}").is_ok()
        });
        assert!(err(wrong_id).contains("does not match"));
    }

    #[test]
    fn rejects_an_extra_line() {
        let extra = relay("{\"request_id\":1}\n", limits(64), |line, w| {
            echo(line, w) && echo(line, w)
        });
        assert!(err(extra).contains("nobody asked for"));
    }

    #[test]
    fn times_out_and_detects_disconnect() {
        assert!(err(relay(TWO, limits(64), |_, _| true)).contains("no response within"));
        assert!(err(relay(TWO, limits(64), |_, _| false)).contains("closed its output"));
    }

    #[test]
    fn a_request_to_an_oracle_that_never_reads_times_out() {
        let (_req_r, req_w) = pipe().unwrap();
        let (resp_r, _resp_w) = pipe().unwrap();
        let big = format!("{{\"request_id\":1,\"pad\":\"{}\"}}\n", "x".repeat(900_000));
        let started = Instant::now();
        let channel = Channel::new(req_w, resp_r, limits(64));
        let result = forward(Cursor::new(big), channel, &mut Vec::new());
        assert!(format!("{:#}", result.unwrap_err()).contains("no response within"));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn rejects_invalid_requests_before_sending() {
        for request in ["nope\n", "{\"op\":\"hello\"}\n", "{\"request_id\":\"1\"}\n"] {
            assert!(relay(request, limits(64), echo).is_err(), "{request}");
        }
        let mut small = limits(64);
        small.max_request = 8;
        assert!(err(relay(TWO, small, echo)).contains("exceeds 8 bytes"));
    }

    #[test]
    fn stops_at_the_session_output_budget() {
        let mut budget = limits(64);
        budget.max_output = 40;
        assert!(relay("{\"request_id\":1}\n", budget, echo).is_ok());
        assert!(err(relay(TWO, budget, echo)).contains("output exceeds 40 bytes"));
    }
}
