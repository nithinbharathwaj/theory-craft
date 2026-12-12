//! Runs `gate collect` against the real sandbox with the `tc` candidate.
//!
//! Needs Docker, network access for the pinned image, and the `x86_64-unknown-linux-musl` target:
//! `cargo test -p tc-gate --test gate_docker -- --ignored`.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tc_gate::gate::collect::{collect, stage};
use tc_judge::driver::identity::RunIdentity;
use tc_judge::driver::plan::{Plan, PlanItem, PlanSchema, RunName, StagedFile};
use tc_judge::driver::results::Outcome;
use tc_judge::driver::sandbox::SANDBOX_IMAGE;
use tc_judge::driver::sha256_hex;

const MUSL: &str = "x86_64-unknown-linux-musl";

/// A `selftest` input the candidate reads from `/in`.
const INPUT: &[u8] = br#"{"terms":[0.1,0.2]}"#;

/// Removes its directory when dropped, even if the test panics.
struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "needs Docker and the musl target"]
fn collect_runs_tc_in_the_sandbox_on_the_staged_selftest_input() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let status = Command::new(env!("CARGO"))
        .current_dir(root)
        .args([
            "build",
            "--locked",
            "--release",
            "-p",
            "tc-cli",
            "--bin",
            "tc",
        ])
        .args(["--target", MUSL])
        .status()
        .unwrap();
    assert!(status.success(), "building tc for {MUSL}");
    let candidate = root.join("target").join(MUSL).join("release/tc");
    let dir = std::env::temp_dir().join(format!("tc-gate-docker-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _cleanup = RemoveOnDrop(dir.clone());
    fs::create_dir_all(dir.join("artifact/items")).unwrap();
    fs::write(dir.join("artifact/items/x.json"), INPUT).unwrap();
    let item = |id: &str| PlanItem {
        id: id.to_owned(),
        run: RunName::Regression,
        kind: "selftest".to_owned(),
        input: "items/x.json".to_owned(),
        data: None,
    };
    let plan = Plan {
        schema: PlanSchema::V1,
        identity: RunIdentity {
            repository: "owner/theory-craft".to_owned(),
            pr_number: 7,
            head_sha: "a".repeat(40),
            base_sha: "b".repeat(40),
            run_id: u64::from(std::process::id()),
            run_attempt: 1,
        },
        items: vec![item("a"), item("b")],
        files: vec![StagedFile {
            path: "items/x.json".to_owned(),
            sha256: sha256_hex(INPUT),
        }],
        proposed: None,
    };
    let bytes = serde_json::to_vec(&plan).unwrap();
    fs::write(dir.join("plan.json"), &bytes).unwrap();

    let staged = stage(
        &dir.join("plan.json"),
        &sha256_hex(&bytes),
        &dir.join("artifact"),
        &candidate,
        &dir.join("work"),
    )
    .unwrap();
    let results = collect(&staged, SANDBOX_IMAGE).unwrap();

    assert_eq!(
        results.candidate_sha256,
        sha256_hex(&fs::read(&candidate).unwrap())
    );
    let answer = Outcome::Ok {
        output: serde_json::json!({ "count": 2, "sum": 0.30000000000000004, "product": 0.020000000000000004 }),
    };
    let ids: Vec<&str> = results.items.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["a", "b"]);
    assert!(
        results.items.iter().all(|r| r.outcome == answer),
        "{results:?}"
    );
}
