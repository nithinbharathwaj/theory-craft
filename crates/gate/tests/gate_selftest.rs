//! Runs `tc-gate selftest` end to end: the real guard, `plan`, `collect` and `evaluate` over
//! every probe, with the probe candidate on the host.
#![cfg(unix)]

use std::process::Command;

use tc_gate::gate::probes::Probe;

#[test]
fn gate_selftest_every_probe_ends_as_expected() {
    let work = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tc-gate"))
        .args(["selftest", "--candidate"])
        .arg(env!("CARGO_BIN_EXE_probe_candidate"))
        .arg("--work")
        .arg(work.path().join("selftest"))
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for probe in Probe::ALL {
        let expected = probe.expected();
        let line = format!(
            "gate-selftest: {}: expected {expected:?}, observed {expected:?}\n",
            probe.name()
        );
        assert!(stdout.contains(&line), "{line}{stdout}");
    }
    let all = format!(
        "gate-selftest: all {} probes ended as expected\n",
        Probe::ALL.len()
    );
    assert!(stdout.ends_with(&all), "{stdout}");
}
