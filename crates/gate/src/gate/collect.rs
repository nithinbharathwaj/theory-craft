//! `cargo xtask gate collect`: runs the candidate on the planned items in the sandbox and writes
//! `results.json` (docs/design/crosscheck.md §14.2, job `collect`).
//!
//! The plan is trusted only if its sha256 equals the value the `plan` job passed on. Its inputs
//! are copied into a fresh directory, verified file by file; the candidate is copied next to them
//! and hashed here, so `results.json` names exactly the binary that ran.

use std::fs::{self, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use tc_judge::driver::plan::{PLAN_CAP, Plan, PlanItem};
use tc_judge::driver::protocol::Request;
use tc_judge::driver::results::{ItemResult, Results, ResultsSchema};
use tc_judge::driver::sandbox::{Launch, SANDBOX_IMAGE, Sandbox};
use tc_judge::driver::session::{self, Limits};
use tc_judge::driver::sha256_hex;
use tc_judge::driver::staging::stage_verified;

use super::read_file_capped;
use crate::flags::Flags;

/// The largest candidate binary accepted.
pub const CANDIDATE_CAP: u64 = 256 << 20;

const FLAGS: &[&str] = &["plan", "plan-sha256", "inputs", "candidate", "work", "out"];

/// A plan whose inputs and candidate are staged for the sandbox.
#[derive(Debug)]
pub struct Staged {
    /// The verified plan.
    pub plan: Plan,
    /// sha256 of the plan's bytes.
    pub plan_sha256: String,
    /// The staged inputs, mounted at `/in`.
    pub inputs: PathBuf,
    /// The staged candidate, mounted at `/tc`.
    pub candidate: PathBuf,
    /// sha256 of the staged candidate.
    pub candidate_sha256: String,
}

/// Parses the flags, stages, pulls the pinned image, runs the sandbox and writes the results.
pub fn run(args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, FLAGS)?;
    let staged = stage(
        &flags.path("plan")?,
        flags.get("plan-sha256")?,
        &flags.path("inputs")?,
        &flags.path("candidate")?,
        &flags.path("work")?,
    )?;
    let results = collect(&staged, SANDBOX_IMAGE)?;
    let bytes = serde_json::to_vec(&results).context("serialising results.json")?;
    fs::write(flags.path("out")?, bytes).context("writing results.json")
}

/// Pulls `image` (the sandbox runs with `--pull never`), then runs every planned item in it.
pub fn collect(staged: &Staged, image: &str) -> Result<Results> {
    let identity = &staged.plan.identity;
    let prefix = format!("tc-cand-{}-{}", identity.run_id, identity.run_attempt);
    let sandbox = Sandbox::new(image, &staged.candidate, &staged.inputs, &prefix)?;
    pull(image)?;
    Ok(run_items(staged, |spawn| sandbox.launch(spawn)))
}

/// Pulls `image`, which the sandbox runs with `--pull never`.
pub fn pull(image: &str) -> Result<()> {
    let status = Command::new("docker")
        .args(["pull", "--quiet", image])
        .stdin(Stdio::null())
        .status()
        .context("starting docker pull")?;
    ensure!(status.success(), "docker pull {image} failed: {status}");
    Ok(())
}

/// Verifies the plan against `plan_sha256`, then stages its inputs and the candidate into the
/// fresh directory `work`, readable by the sandbox's unprivileged user.
pub fn stage(
    plan_file: &Path,
    plan_sha256: &str,
    inputs: &Path,
    candidate: &Path,
    work: &Path,
) -> Result<Staged> {
    let plan_bytes = read_file_capped(plan_file, PLAN_CAP)?;
    let actual = sha256_hex(&plan_bytes);
    ensure!(
        actual == plan_sha256,
        "plan.json has sha256 {actual}, the plan job recorded {plan_sha256}"
    );
    let plan = Plan::parse(&plan_bytes)?;
    fs::create_dir(work).with_context(|| format!("creating {}", work.display()))?;
    let staged_inputs = work.join("in");
    stage_verified(&plan, inputs, &staged_inputs)?;
    make_world_readable(&staged_inputs)?;
    let (candidate, candidate_sha256) = stage_candidate(candidate, work)?;
    Ok(Staged {
        plan,
        plan_sha256: actual,
        inputs: staged_inputs,
        candidate,
        candidate_sha256,
    })
}

/// Copies the binary `candidate` to `work/tc`, executable by the sandbox's unprivileged user,
/// and returns that path and the binary's sha256.
pub fn stage_candidate(candidate: &Path, work: &Path) -> Result<(PathBuf, String)> {
    let binary = read_file_capped(candidate, CANDIDATE_CAP)?;
    let staged = work.join("tc");
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o555)
        .open(&staged)
        .and_then(|mut file| file.write_all(&binary))
        .context("staging the candidate")?;
    fs::set_permissions(&staged, Permissions::from_mode(0o555))
        .context("making the candidate executable")?;
    Ok((staged, sha256_hex(&binary)))
}

/// Runs every planned item through a session started by `launch`; candidate stderr goes to this
/// process's stderr, escaped, and nowhere else.
pub fn run_items(staged: &Staged, launch: impl FnMut(u32) -> Launch) -> Results {
    Results {
        schema: ResultsSchema::V1,
        plan_sha256: staged.plan_sha256.clone(),
        identity: staged.plan.identity.clone(),
        candidate_sha256: staged.candidate_sha256.clone(),
        items: answers(&staged.plan.items, launch),
    }
}

/// The answers to `items`, in order, from a session started by `launch`; candidate stderr goes
/// to this process's stderr, escaped, and nowhere else.
pub fn answers(items: &[PlanItem], launch: impl FnMut(u32) -> Launch) -> Vec<ItemResult> {
    let requests: Vec<Request> = items
        .iter()
        .map(|item| Request {
            id: item.id.clone(),
            kind: item.kind.clone(),
            input: item.input.clone(),
            data: item.data.clone(),
        })
        .collect();
    session::run(&requests, launch, &Limits::default(), io::stderr())
}

/// Sets directories under `dir` (and `dir` itself) to 0755 and files to 0644. `stage_verified`
/// refuses symlinks, so everything here is a plain directory or file.
pub(crate) fn make_world_readable(dir: &Path) -> Result<()> {
    fs::set_permissions(dir, Permissions::from_mode(0o755))
        .with_context(|| format!("setting permissions on {}", dir.display()))?;
    for entry in fs::read_dir(dir).with_context(|| format!("listing {}", dir.display()))? {
        let path = entry
            .with_context(|| format!("listing {}", dir.display()))?
            .path();
        if path.is_dir() {
            make_world_readable(&path)?;
        } else {
            fs::set_permissions(&path, Permissions::from_mode(0o644))
                .with_context(|| format!("setting permissions on {}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use tc_judge::driver::identity::RunIdentity;
    use tc_judge::driver::plan::{PlanItem, PlanSchema, RunName, StagedFile};
    use tc_judge::driver::results::Outcome;

    use super::*;
    use crate::git::tests::scratch;

    /// A plan with items `a` and `b` reading `items/x.json`, which holds `{}`.
    pub(crate) fn plan() -> Plan {
        let item = |id: &str| PlanItem {
            id: id.to_owned(),
            run: RunName::Regression,
            kind: "selftest".to_owned(),
            input: "items/x.json".to_owned(),
            data: None,
        };
        Plan {
            schema: PlanSchema::V1,
            identity: RunIdentity {
                repository: "owner/theory-craft".to_owned(),
                pr_number: 7,
                head_sha: "a".repeat(40),
                base_sha: "b".repeat(40),
                run_id: 100,
                run_attempt: 1,
            },
            items: vec![item("a"), item("b")],
            files: vec![StagedFile {
                path: "items/x.json".to_owned(),
                sha256: sha256_hex(b"{}"),
            }],
            proposed: None,
        }
    }

    /// Writes `plan()` as `plan.json`, its inputs and a candidate into `dir`. Returns the plan's
    /// sha256.
    pub(crate) fn artifacts(dir: &Path) -> String {
        let bytes = serde_json::to_vec(&plan()).unwrap();
        fs::write(dir.join("plan.json"), &bytes).unwrap();
        fs::create_dir_all(dir.join("artifact/items")).unwrap();
        fs::write(dir.join("artifact/items/x.json"), b"{}").unwrap();
        fs::write(dir.join("candidate"), b"#!/bin/sh\n").unwrap();
        sha256_hex(&bytes)
    }

    fn stage_in(dir: &Path, plan_sha256: &str) -> Result<Staged> {
        stage(
            &dir.join("plan.json"),
            plan_sha256,
            &dir.join("artifact"),
            &dir.join("candidate"),
            &dir.join("work"),
        )
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn stage_copies_verified_inputs_and_hashes_the_candidate_it_staged() {
        let tmp = scratch("collect-stage");
        let dir = tmp.path();
        let plan_sha256 = artifacts(dir);
        let staged = stage_in(dir, &plan_sha256).unwrap();
        assert_eq!(staged.plan, plan());
        assert_eq!(staged.plan_sha256, plan_sha256);
        assert_eq!(staged.candidate_sha256, sha256_hex(b"#!/bin/sh\n"));
        assert_eq!(fs::read(&staged.candidate).unwrap(), b"#!/bin/sh\n");
        assert_eq!(mode(&staged.candidate), 0o555);
        assert_eq!(mode(&staged.inputs), 0o755);
        assert_eq!(mode(&staged.inputs.join("items")), 0o755);
        assert_eq!(mode(&staged.inputs.join("items/x.json")), 0o644);
    }

    #[test]
    fn stage_rejects_a_plan_with_another_sha256_or_a_reused_work_directory() {
        let tmp = scratch("collect-reject");
        let dir = tmp.path();
        let plan_sha256 = artifacts(dir);
        let err = stage_in(dir, &"0".repeat(64)).unwrap_err();
        assert!(err.to_string().contains("the plan job recorded"), "{err}");
        assert!(!dir.join("work").exists());
        fs::create_dir(dir.join("work")).unwrap();
        assert!(stage_in(dir, &plan_sha256).is_err());
    }

    #[test]
    fn stage_rejects_inputs_that_do_not_match_the_plan() {
        let tmp = scratch("collect-inputs");
        let dir = tmp.path();
        let plan_sha256 = artifacts(dir);
        fs::write(dir.join("artifact/items/x.json"), b"{ }").unwrap();
        let err = stage_in(dir, &plan_sha256).unwrap_err();
        assert!(
            err.to_string().contains("does not match its sha256"),
            "{err}"
        );
    }

    #[test]
    fn run_items_answers_every_item_with_the_staged_identity() {
        let tmp = scratch("collect-run-items");
        let dir = tmp.path();
        let staged = stage_in(dir, &artifacts(dir)).unwrap();
        let crash = |_| Launch {
            argv: vec!["sh".to_owned(), "-c".to_owned(), "exit 3".to_owned()],
            kill_argv: None,
            remove_argv: None,
        };
        let results = run_items(&staged, crash);
        assert_eq!(results.plan_sha256, staged.plan_sha256);
        assert_eq!(results.identity, plan().identity);
        assert_eq!(results.candidate_sha256, staged.candidate_sha256);
        let ids: Vec<&str> = results.items.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        let exited = Outcome::Error {
            reason: "candidate exited without responding".to_owned(),
        };
        assert!(results.items.iter().all(|r| r.outcome == exited));
    }
}
