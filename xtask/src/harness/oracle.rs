//! The live oracle client (docs/design/crosscheck.md §11): requests to `oracle.lua` in the
//! pinned, hardened container, one at a time, under the live limits. A container that fails a
//! request (it exits or is killed, times out, breaks a cap or answers out of step) is removed and
//! the request is retried once on a fresh one; a session about to reach its in-container limit is
//! replaced before the next request.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tc_core::canon;

use super::argv::Invocation;
use super::container::{self, Container};
use super::prepare;
use super::relay::{Channel, LIVE_LIMITS, Limits};
use super::scripts::{Allowlist, Kind};
use super::staging::StagedInput;
use crate::fixture;
use crate::pob::PobLock;

/// The live script of `harness/scripts.toml`.
const SCRIPT: &str = "oracle";

/// How many containers a request is tried on before it fails.
const ATTEMPTS: usize = 2;

/// A request of `oracle-request.v1`, without its `request_id`.
#[derive(Debug, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request<'a> {
    /// Answers with the pin the oracle runs at.
    Hello,
    /// Builds a `fixture-l4.v1` fixture, in its JSON form, and answers with its golden files.
    Scenario {
        /// The fixture.
        scenario: &'a Value,
    },
    /// Loads build XML, applies an `l6-ops.v1` list to it and answers with the build saved.
    Build {
        /// The build XML.
        xml: &'a str,
        /// The ops.
        ops: &'a Value,
    },
    /// As [`Request::Build`], then makes PoB's own tree edit and answers with the build saved:
    /// the reference side of `crosscheck pathing` (docs/design/crosscheck.md §11).
    Edit {
        /// The build XML.
        xml: &'a str,
        /// The ops.
        ops: &'a Value,
        /// The edit: `{op: "alloc" | "dealloc" | "set_variant", node_id, effect_id}` or
        /// `{op: "set_ascendancy", ascendancy}`.
        edit: &'a Value,
    },
}

#[derive(Serialize)]
struct Envelope<'a> {
    request_id: u64,
    #[serde(flatten)]
    request: &'a Request<'a>,
}

/// The oracle's answer to a request it read and answered in step.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer<T> {
    /// `ok: true`, with the fields of the response.
    Served(T),
    /// `ok: false`, with the error the oracle reported.
    Refused(String),
}

/// The golden files the oracle built for a `scenario` request (§5): the bytes of `build.xml`,
/// `golden.json` and `mods.json`.
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct BuildFiles {
    /// `build.xml`.
    pub build_xml: String,
    /// `golden.json`.
    pub golden: String,
    /// `mods.json`.
    pub mods: String,
}

/// The build the oracle saved after a `build` request.
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct SavedBuild {
    /// The build XML.
    pub build_xml: String,
}

#[derive(Deserialize)]
struct Hello {
    pob: Value,
}

/// A running oracle container and its channel.
struct Session {
    channel: Channel,
    started: Instant,
    _container: Container,
}

impl Session {
    fn new(channel: Channel, container: Container) -> Self {
        Self {
            channel,
            started: Instant::now(),
            _container: container,
        }
    }
}

type Launch = Box<dyn FnMut() -> Result<Session>>;

/// A client of the live oracle. Dropping it removes its container and staged input.
pub struct Oracle {
    session: Option<Session>,
    launch: Launch,
    pin: Value,
    session_cap: Duration,
    limits: Limits,
    next_id: u64,
}

impl Oracle {
    /// Starts the oracle of the repository at `root` and checks that it runs at the pin of
    /// `harness/pob.lock.toml`. Needs Docker and `cargo xtask pob fetch`.
    pub fn start(root: &Path) -> Result<Self> {
        let root = root
            .canonicalize()
            .context("resolving the repository root")?;
        let allowlist = Allowlist::load(&root)?;
        let (entry, _) = allowlist.resolve(SCRIPT, &[])?;
        ensure!(entry.kind == Kind::Live, "{SCRIPT} is not a live script");
        let session_cap = entry.session_cap();
        container::install_signal_handler()?;
        let lock = PobLock::load(&root)?;
        let staged = StagedInput::create(&root)?;
        staged.stage_pin(&lock)?;
        let pin = serde_json::from_str(&canon::encode(&fixture::pin(&lock)))?;
        let launch = move || {
            let invocation = Invocation::Script {
                kind: Kind::Live,
                name: SCRIPT,
                args: &[],
            };
            let container = prepare(&root, &lock, &staged, &invocation, session_cap)?;
            let (channel, _stderr) = container.open(LIVE_LIMITS)?;
            Ok(Session::new(channel, container))
        };
        let mut oracle = Self::new(Box::new(launch), pin, session_cap, LIVE_LIMITS);
        oracle.session()?;
        Ok(oracle)
    }

    fn new(launch: Launch, pin: Value, session_cap: Duration, limits: Limits) -> Self {
        Self {
            session: None,
            launch,
            pin,
            session_cap,
            limits,
            next_id: 0,
        }
    }

    /// Builds `fixture`, a `fixture-l4.v1` fixture in its JSON form, and returns its golden files.
    pub fn scenario(&mut self, fixture: &Value) -> Result<Answer<BuildFiles>> {
        self.call(&Request::Scenario { scenario: fixture })
    }

    /// Loads `xml`, applies `ops`, an `l6-ops.v1` list, and returns the build PoB saved.
    pub fn build(&mut self, xml: &str, ops: &Value) -> Result<Answer<SavedBuild>> {
        self.call(&Request::Build { xml, ops })
    }

    /// Loads `xml`, applies `ops`, makes the tree edit `edit` as PoB's tree view does, and returns
    /// the build PoB saved. PoB chooses the path and dependents; a refused edit is
    /// [`Answer::Refused`].
    pub fn edit(&mut self, xml: &str, ops: &Value, edit: &Value) -> Result<Answer<SavedBuild>> {
        self.call(&Request::Edit { xml, ops, edit })
    }

    /// Sends `request` and decodes the fields of a served response as `T`.
    pub fn call<T: DeserializeOwned>(&mut self, request: &Request<'_>) -> Result<Answer<T>> {
        let line = self.line(request)?;
        let mut failures = Vec::new();
        for _ in 0..ATTEMPTS {
            match self.exchange(&line) {
                Ok(response) => return answer(&response),
                Err(err) => {
                    self.session = None;
                    failures.push(format!("{err:#}"));
                }
            }
        }
        bail!(
            "the oracle failed the request on {ATTEMPTS} containers: {}",
            failures.join("; ")
        )
    }

    fn line(&mut self, request: &Request<'_>) -> Result<String> {
        self.next_id += 1;
        let envelope = Envelope {
            request_id: self.next_id,
            request,
        };
        let line = serde_json::to_string(&envelope)?;
        let max = self.limits.max_request;
        ensure!(line.len() <= max, "request exceeds {max} bytes");
        Ok(line)
    }

    fn exchange(&mut self, line: &str) -> Result<Vec<u8>> {
        self.session()?.channel.exchange(line)
    }

    /// The current session, after replacing one that could reach its in-container limit during
    /// the next request and starting one if there is none. A new session must answer `hello`
    /// with the pin.
    fn session(&mut self) -> Result<&Session> {
        let deadline = self.session_cap.saturating_sub(self.limits.request_timeout);
        if self
            .session
            .as_ref()
            .is_some_and(|session| session.started.elapsed() >= deadline)
        {
            self.session = None;
        }
        if self.session.is_none() {
            let session = (self.launch)().context("starting the oracle")?;
            let hello = self.line(&Request::Hello)?;
            let response = session.channel.exchange(&hello)?;
            match answer::<Hello>(&response)? {
                Answer::Served(Hello { pob }) if pob == self.pin => {}
                Answer::Served(_) => bail!("the oracle runs at another pin"),
                Answer::Refused(err) => bail!("the oracle refused hello: {err}"),
            }
            self.session = Some(session);
        }
        self.session
            .as_ref()
            .ok_or_else(|| anyhow!("no oracle session"))
    }
}

/// Decodes a response line: its fields as `T` if it is `ok`, else its error.
fn answer<T: DeserializeOwned>(response: &[u8]) -> Result<Answer<T>> {
    let value: Value = serde_json::from_slice(response).context("response is not JSON")?;
    match value.get("ok") {
        Some(Value::Bool(true)) => serde_json::from_value(value)
            .map(Answer::Served)
            .context("decoding a served response"),
        Some(Value::Bool(false)) => match value.get("error") {
            Some(Value::String(err)) => Ok(Answer::Refused(err.clone())),
            _ => bail!("a refusal without an error string"),
        },
        _ => bail!("response has no boolean ok"),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, PipeWriter, Write, pipe};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    use serde_json::json;

    use super::*;

    fn limits() -> Limits {
        Limits {
            request_timeout: Duration::from_millis(300),
            max_request: 1 << 10,
            max_response: 1 << 10,
            max_output: 1 << 20,
        }
    }

    /// A fake oracle on in-process pipes: `respond` gets each request and writes its answer, and
    /// returns whether to keep serving.
    fn session(respond: impl Fn(&Value, &mut PipeWriter) -> bool + Send + 'static) -> Session {
        let (req_r, req_w) = pipe().unwrap();
        let (resp_r, mut resp_w) = pipe().unwrap();
        thread::spawn(move || {
            for line in BufReader::new(req_r).lines() {
                let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
                if !respond(&request, &mut resp_w) {
                    break;
                }
            }
        });
        Session::new(
            Channel::new(req_w, resp_r, limits()),
            Container::fake("true"),
        )
    }

    /// Answers `hello` with `pin` and a scenario with its fixture's id as every file.
    fn serve(pin: Value) -> impl Fn(&Value, &mut PipeWriter) -> bool + Send + 'static {
        move |request, w| {
            let id = &request["request_id"];
            let response = match request["op"].as_str() {
                Some("hello") => json!({"request_id": id, "ok": true, "op": "hello", "pob": pin}),
                Some("scenario") if request["scenario"]["id"] == "bad" => {
                    json!({"request_id": id, "ok": false, "error": "bad build"})
                }
                Some("scenario") => {
                    let name = &request["scenario"]["id"];
                    json!({"request_id": id, "ok": true, "op": "scenario",
                           "build_xml": name, "golden": name, "mods": name})
                }
                Some("build") => {
                    let xml = format!("{}{}", request["xml"].as_str().unwrap(), request["ops"]);
                    json!({"request_id": id, "ok": true, "op": "build", "build_xml": xml})
                }
                Some("edit") => {
                    let (xml, ops) = (request["xml"].as_str().unwrap(), &request["ops"]);
                    let xml = format!("{xml}{ops}{}", request["edit"]);
                    json!({"request_id": id, "ok": true, "op": "edit", "build_xml": xml})
                }
                _ => json!({"request_id": id, "ok": false, "error": "unknown op"}),
            };
            writeln!(w, "{response}").is_ok()
        }
    }

    fn pin() -> Value {
        json!({"commit": "c"})
    }

    /// An oracle whose `n`th launch (from 0) gets the session `sessions(n)`, counting launches.
    fn fake_oracle(
        session_cap: Duration,
        sessions: impl Fn(usize) -> Session + 'static,
    ) -> (Oracle, Arc<AtomicUsize>) {
        let launches = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&launches);
        let launch = move || Ok(sessions(count.fetch_add(1, Ordering::SeqCst)));
        let oracle = Oracle::new(Box::new(launch), pin(), session_cap, limits());
        (oracle, launches)
    }

    const HOUR: Duration = Duration::from_secs(3600);

    fn files(name: &str) -> Answer<BuildFiles> {
        let name = name.to_owned();
        Answer::Served(BuildFiles {
            build_xml: name.clone(),
            golden: name.clone(),
            mods: name,
        })
    }

    #[test]
    fn serves_requests_on_one_session() {
        let (mut oracle, launches) = fake_oracle(HOUR, |_| session(serve(pin())));
        for name in ["a", "b"] {
            let fixture = json!({"id": name});
            assert_eq!(oracle.scenario(&fixture).unwrap(), files(name));
        }
        assert_eq!(launches.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn build_answers_with_the_saved_build() {
        let (mut oracle, _) = fake_oracle(HOUR, |_| session(serve(pin())));
        let saved = oracle.build("<x/>", &json!([])).unwrap();
        let build_xml = "<x/>[]".to_owned();
        assert_eq!(saved, Answer::Served(SavedBuild { build_xml }));
        let edit = json!({"op": "alloc", "node_id": 1});
        let edited = oracle.edit("<x/>", &json!([]), &edit).unwrap();
        let build_xml = r#"<x/>[]{"node_id":1,"op":"alloc"}"#.to_owned();
        assert_eq!(edited, Answer::Served(SavedBuild { build_xml }));
    }

    #[test]
    fn a_refusal_is_an_answer_and_keeps_the_session() {
        let (mut oracle, launches) = fake_oracle(HOUR, |_| session(serve(pin())));
        let refused = oracle.scenario(&json!({"id": "bad"})).unwrap();
        assert_eq!(refused, Answer::Refused("bad build".to_owned()));
        assert_eq!(oracle.scenario(&json!({"id": "a"})).unwrap(), files("a"));
        assert_eq!(launches.load(Ordering::SeqCst), 1);
    }

    /// The first container dies after `hello`, as a killed one does: the request is retried on a
    /// second, which serves it and the requests after it.
    #[test]
    fn a_container_that_dies_is_replaced_and_the_request_retried() {
        let (mut oracle, launches) = fake_oracle(HOUR, |n| {
            let serve = serve(pin());
            session(move |request, w| serve(request, w) && (n > 0 || request["op"] != "hello"))
        });
        for name in ["a", "b"] {
            let fixture = json!({"id": name});
            assert_eq!(oracle.scenario(&fixture).unwrap(), files(name));
        }
        assert_eq!(launches.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_container_that_stalls_is_replaced_and_the_request_retried() {
        let (mut oracle, launches) = fake_oracle(HOUR, |n| {
            let serve = serve(pin());
            session(move |request, w| {
                let stalled = n == 0 && request["op"] == "scenario";
                stalled || serve(request, w)
            })
        });
        let fixture = json!({"id": "a"});
        assert_eq!(oracle.scenario(&fixture).unwrap(), files("a"));
        assert_eq!(launches.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_request_failing_on_every_container_fails_and_the_next_gets_a_fresh_one() {
        let (mut oracle, launches) = fake_oracle(HOUR, |_| {
            let serve = serve(pin());
            session(move |request, w| request["op"] != "scenario" && serve(request, w))
        });
        let err = oracle.scenario(&json!({"id": "a"})).unwrap_err();
        assert!(format!("{err:#}").contains("on 2 containers"), "{err:#}");
        assert_eq!(launches.load(Ordering::SeqCst), 2);
        assert!(oracle.call::<Value>(&Request::Hello).is_ok());
        assert_eq!(launches.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn an_out_of_step_response_replaces_the_container() {
        let (mut oracle, launches) = fake_oracle(HOUR, |n| {
            let serve = serve(pin());
            session(move |request, w| {
                if n == 0 && request["op"] == "scenario" {
                    return writeln!(w, "{{\"request_id\":999,\"ok\":true}}").is_ok();
                }
                serve(request, w)
            })
        });
        assert_eq!(oracle.scenario(&json!({"id": "a"})).unwrap(), files("a"));
        assert_eq!(launches.load(Ordering::SeqCst), 2);
    }

    /// With a session limit of one request timeout, every session is too old for a request.
    #[test]
    fn a_session_that_could_reach_its_limit_is_replaced_before_the_next_request() {
        let (mut oracle, launches) =
            fake_oracle(limits().request_timeout, |_| session(serve(pin())));
        for launched in 1..=2 {
            assert!(oracle.call::<Value>(&Request::Hello).is_ok());
            assert_eq!(launches.load(Ordering::SeqCst), launched);
        }
        let (mut oracle, launches) = fake_oracle(HOUR, |_| session(serve(pin())));
        for _ in 0..2 {
            assert!(oracle.call::<Value>(&Request::Hello).is_ok());
        }
        assert_eq!(launches.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn an_oracle_at_another_pin_is_refused() {
        let (mut oracle, _) = fake_oracle(HOUR, |_| session(serve(json!({"commit": "other"}))));
        let err = oracle.call::<Value>(&Request::Hello).unwrap_err();
        assert!(format!("{err:#}").contains("another pin"), "{err:#}");
    }

    #[test]
    fn an_oversized_request_is_refused_before_any_container_starts() {
        let (mut oracle, launches) = fake_oracle(HOUR, |_| session(serve(pin())));
        let fixture = json!({"id": "x".repeat(2000)});
        let err = oracle.scenario(&fixture).unwrap_err();
        assert!(
            err.to_string().contains("request exceeds 1024 bytes"),
            "{err}"
        );
        assert_eq!(launches.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn requests_carry_increasing_ids_and_their_op() {
        let (mut oracle, _) = fake_oracle(HOUR, |_| session(serve(pin())));
        let first = oracle.line(&Request::Hello).unwrap();
        let fixture = json!({"id": "a"});
        let second = oracle
            .line(&Request::Scenario { scenario: &fixture })
            .unwrap();
        assert_eq!(first, r#"{"request_id":1,"op":"hello"}"#);
        assert_eq!(
            second,
            r#"{"request_id":2,"op":"scenario","scenario":{"id":"a"}}"#
        );
    }

    #[test]
    fn requests_satisfy_the_request_schema_and_malformed_ones_do_not() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let schema = crate::schema::Schema::load(&root, "oracle-request.v1").unwrap();
        let (mut oracle, _) = fake_oracle(HOUR, |_| session(serve(pin())));
        let fixture = json!({"schema": "fixture-l4.v1", "id": "a"});
        let ops = json!([{"op": "alloc", "node_id": 1}]);
        let edit = json!({"op": "set_variant", "node_id": 635, "effect_id": 20051});
        for request in [
            Request::Hello,
            Request::Scenario { scenario: &fixture },
            Request::Build {
                xml: "<x/>",
                ops: &ops,
            },
            Request::Edit {
                xml: "<x/>",
                ops: &ops,
                edit: &edit,
            },
        ] {
            let line = oracle.line(&request).unwrap();
            schema
                .validate(&serde_json::from_str(&line).unwrap())
                .unwrap();
        }
        for bad in [
            json!({"op": "hello"}),
            json!({"request_id": -1, "op": "hello"}),
            json!({"request_id": 1, "op": "hello", "line": "x"}),
            json!({"request_id": 1, "op": "parse"}),
            json!({"request_id": 1, "op": "scenario", "scenario": {"id": "a"}}),
            json!({"request_id": 1, "op": "build", "xml": "<x/>"}),
            json!({"request_id": 1, "op": "edit", "xml": "<x/>", "ops": []}),
            json!({"request_id": 1, "op": "edit", "xml": "<x/>", "ops": [], "edit": {"op": "jump", "node_id": 1}}),
            json!({"request_id": 1, "op": "nope"}),
        ] {
            assert!(schema.validate(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn answers_need_a_boolean_ok_and_a_refusal_needs_an_error() {
        for bad in [&br#"{"request_id":1}"#[..], br#"{"ok":false}"#, b"nope"] {
            assert!(answer::<Value>(bad).is_err(), "{bad:?}");
        }
        assert!(answer::<BuildFiles>(br#"{"ok":true,"golden":"g"}"#).is_err());
    }
}
