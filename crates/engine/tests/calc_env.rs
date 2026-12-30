//! PLAN M3-16: the env a calculation builds from a build's XML is the env PoB's offence reads.
//! On every `trace.v2` fixture, the `CalcEnv` of `build.xml` equals the one decoded at the main
//! pass's player `offence.entry`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::fs;
use std::path::Path;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_crosscheck::attribution::parse_trace_captures;
use tc_crosscheck::injected::checkpoint_with;
use tc_engine::CalcEnv;
use tc_engine::setup::resolve;

use common::DATA;

/// The env decoded at the main pass's first player `offence.entry`.
fn traced(bytes: &[u8]) -> CalcEnv {
    let captures = parse_trace_captures(bytes).unwrap();
    let key = captures.iter().map(|capture| &capture.key).find(|key| {
        let (point, pass) = (key.point.as_str(), key.pass.as_str());
        (point, pass, key.actor.as_str()) == ("offence.entry", "main", "player")
    });
    let checkpoint = checkpoint_with(bytes, key.unwrap(), &DATA).unwrap();
    CalcEnv::try_from(&checkpoint.env.unwrap()).unwrap()
}

fn built(fixture: &Path) -> CalcEnv {
    let xml = fs::read(fixture.join("build.xml")).unwrap();
    let mut budget = RequestBudget::default();
    let build = Build::from_xml(&xml, &Limits::default(), &mut budget).unwrap();
    let setup = resolve(&build, &DATA, DATA.oracle(), &mut budget).unwrap();
    CalcEnv::new(&build, &DATA, &setup).unwrap()
}

#[test]
fn calc_env_from_build_xml_equals_the_traced_env_on_every_trace_v2_fixture() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4");
    let (mut compared, mut failures) = (0, Vec::new());
    for fixture in fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
    {
        let Ok(bytes) = fs::read(fixture.join("trace.json")) else {
            continue;
        };
        if !bytes.starts_with(br#"{"schema":"trace.v2""#) {
            continue;
        }
        compared += 1;
        let (ours, pob) = (built(&fixture), traced(&bytes));
        if ours != pob {
            let name = fixture.file_name().unwrap().to_string_lossy();
            failures.push(format!("{name}:\n  ours {ours:?}\n  pob  {pob:?}"));
        }
    }
    assert_eq!(compared, 48);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
