//! Runs the real `tc` binary as a candidate through the driver's session, without Docker.

use std::io::{self, Write};
use std::process::{Command, Stdio};

use tc_crosscheck::driver::protocol::Request;
use tc_crosscheck::driver::results::Outcome;
use tc_crosscheck::driver::sandbox::Launch;
use tc_crosscheck::driver::session::{Limits, run};

const TC: &str = env!("CARGO_BIN_EXE_tc");

#[test]
fn tc_eval_answers_every_item_through_the_session_in_one_process_reading_inputs_at_in() {
    let request = |id: &str, kind: &str| Request {
        id: id.to_owned(),
        kind: kind.to_owned(),
        input: "items/x.json".to_owned(),
        data: None,
    };
    let requests = [
        request("a", "selftest"),
        request("b", "l4-oracle"),
        request("c", "l4-parser"),
    ];
    let mut spawns = 0;
    let launch = |_| {
        spawns += 1;
        Launch {
            argv: [TC, "eval", "--protocol", "1"].map(str::to_owned).to_vec(),
            kill_argv: None,
            remove_argv: None,
        }
    };
    let results = run(&requests, launch, &Limits::default(), io::sink());
    let outcomes: Vec<(&str, &Outcome)> = results
        .iter()
        .map(|r| (r.id.as_str(), &r.outcome))
        .collect();
    let error = |reason: &str| Outcome::Error {
        reason: format!("candidate: {reason}"),
    };
    assert_eq!(
        outcomes,
        [
            ("a", &error("input unreadable")),
            ("b", &error("no data directory")),
            ("c", &error("unsupported kind")),
        ]
    );
    assert_eq!(spawns, 1);
}

#[test]
fn tc_without_a_command_s_arguments_exits_with_usage() {
    let cases: [&[&str]; 9] = [
        &[],
        &["eval"],
        &["eval", "--protocol", "2"],
        &["run"],
        &["calc"],
        &["calc", "a", "b"],
        &["calc", "--mods", "cache", "a"],
        &["calc", "a", "--mods", "parser"],
        &["diff"],
    ];
    for args in cases {
        let out = Command::new(TC).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert_eq!(
            out.stderr,
            b"usage: tc eval --protocol 1 | tc calc [--mods oracle|parser] <xml|code|fixture-id> | tc diff <fixture-id>\n"
        );
    }
}

#[test]
fn tc_eval_with_a_malformed_request_exits_with_failure() {
    let mut child = Command::new(TC)
        .args(["eval", "--protocol", "1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(&[0, 0, 0, 2, b'{', b'}']).unwrap();
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(
        out.stderr
            .starts_with(b"tc eval: request does not match its schema")
    );
}
