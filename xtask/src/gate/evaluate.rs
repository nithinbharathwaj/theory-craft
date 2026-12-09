//! `cargo xtask gate evaluate`: verifies the results against the exact plan and the PR as it is
//! now, writes `report.md` and publishes `crosscheck/gate` for the plan's head SHA
//! (docs/design/crosscheck.md §14.2, job `evaluate`).
//!
//! A moved head or base makes the run stale: nothing is written or published, and the job exits
//! successfully so that the fresh run decides.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use tc_crosscheck::driver::identity::Observed;
use tc_crosscheck::driver::plan::{PLAN_CAP, Plan};
use tc_crosscheck::driver::results::{RESULTS_CAP, Results, verify};
use tc_crosscheck::driver::{excerpt, sha256_hex};

use super::collect::CANDIDATE_CAP;
use super::github::{Api, GhCli, observe, post_status};
use super::read_file_capped;
use super::report::{Verdict, render};
use crate::flags::Flags;

const FLAGS: &[&str] = &[
    "repository",
    "pr",
    "run-id",
    "run-attempt",
    "plan",
    "plan-sha256",
    "results",
    "candidate",
    "report",
];

/// The inputs of one evaluation.
#[derive(Debug)]
pub struct Evaluate {
    /// `owner/name` of the repository running the workflow.
    pub repository: String,
    /// The pull request the workflow was triggered for.
    pub pr_number: u64,
    /// `github.run_id` of this job.
    pub run_id: u64,
    /// `github.run_attempt` of this job.
    pub run_attempt: u32,
    /// The downloaded `plan.json`.
    pub plan: PathBuf,
    /// The sha256 of `plan.json` that the `plan` job recorded in its outputs.
    pub plan_sha256: String,
    /// The downloaded `results.json`.
    pub results: PathBuf,
    /// The downloaded `candidate-bin` binary.
    pub candidate: PathBuf,
    /// Where to write `report.md`.
    pub report: PathBuf,
}

/// What `evaluate` did.
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    /// The PR moved since the plan; nothing was published.
    Stale,
    /// The verdict was written to the report and published as the commit status.
    Published(Verdict),
}

/// Parses the flags and evaluates through `gh`. Fails the job unless the gate passed or the run
/// is stale.
pub fn run(args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, FLAGS)?;
    let job = Evaluate {
        repository: flags.get("repository")?.to_owned(),
        pr_number: flags.parse_value("pr")?,
        run_id: flags.parse_value("run-id")?,
        run_attempt: flags.parse_value("run-attempt")?,
        plan: flags.path("plan")?,
        plan_sha256: flags.get("plan-sha256")?.to_owned(),
        results: flags.path("results")?,
        candidate: flags.path("candidate")?,
        report: flags.path("report")?,
    };
    match evaluate(&GhCli, &job)? {
        Decision::Stale | Decision::Published(Verdict::Pass) => Ok(()),
        Decision::Published(verdict) => bail!("crosscheck/gate: {}", verdict.description()),
    }
}

/// Evaluates `job`, observing the PR through `api` and publishing the status there.
///
/// These are errors that publish nothing, because there is no trusted head SHA to publish for
/// and the missing status keeps the PR blocked:
/// - a plan that is unreadable, invalid, not the bytes the `plan` job recorded, or for another
///   PR;
/// - a plan from another run whose head or base differs from the PR's.
pub fn evaluate(api: &impl Api, job: &Evaluate) -> Result<Decision> {
    let plan_bytes = read_file_capped(&job.plan, PLAN_CAP)?;
    let actual = sha256_hex(&plan_bytes);
    ensure!(
        actual == job.plan_sha256,
        "plan.json has sha256 {actual}, the plan job recorded {}",
        job.plan_sha256
    );
    let plan = Plan::parse(&plan_bytes)?;
    let identity = &plan.identity;
    ensure!(
        identity.pr_number == job.pr_number,
        "the plan is for PR {}, this run is for PR {}",
        identity.pr_number,
        job.pr_number
    );
    let now = observe(
        api,
        &job.repository,
        identity.pr_number,
        job.run_id,
        job.run_attempt,
    )?;
    if let Err(err) = identity.check_observed(&now) {
        if err.is_stale() {
            println!("evaluate: {err}; publishing nothing");
            return Ok(Decision::Stale);
        }
        let unmoved = identity.head_sha == now.head_sha && identity.base_sha == now.base_sha;
        ensure!(unmoved, "{err}, and the PR has moved; publishing nothing");
    }
    let (verdict, report) = match check(&plan_bytes, job, &now) {
        Ok(results) => {
            let verdict = score(&results);
            let report = render(identity, &verdict, Some((&plan, &results)));
            (verdict, report)
        }
        Err(reason) => {
            let verdict = Verdict::Rejected(reason);
            let report = render(identity, &verdict, None);
            (verdict, report)
        }
    };
    fs::write(&job.report, report).context("writing report.md")?;
    post_status(
        api,
        &job.repository,
        &identity.head_sha,
        verdict.state(),
        &verdict.description(),
    )?;
    Ok(Decision::Published(verdict))
}

/// Verifies the results against the plan and the PR now (already known not to be stale), and
/// that they name the candidate binary this job downloaded. The rejection reason is an excerpt.
fn check(plan_bytes: &[u8], job: &Evaluate, now: &Observed) -> Result<Results, String> {
    let read =
        |path: &Path, cap| read_file_capped(path, cap).map_err(|e| excerpt(&format!("{e:#}")));
    let results_bytes = read(&job.results, RESULTS_CAP)?;
    let candidate = read(&job.candidate, CANDIDATE_CAP)?;
    let (_, results) =
        verify(plan_bytes, &results_bytes, now).map_err(|err| excerpt(&err.to_string()))?;
    if results.candidate_sha256 == sha256_hex(&candidate) {
        Ok(results)
    } else {
        Err("results name another binary than candidate-bin".to_owned())
    }
}

/// No comparator is in BASE yet (PLAN M0-07), so no item can pass: an `ERROR` is a non-pass and
/// an answer cannot be scored. Only an empty selection passes.
fn score(results: &Results) -> Verdict {
    match results.items.len() {
        0 => Verdict::Pass,
        not_passing => Verdict::Fail(not_passing),
    }
}

#[cfg(test)]
mod tests {
    use tc_crosscheck::driver::results::{ItemResult, Outcome, ResultsSchema};

    use super::*;
    use crate::gate::collect::tests::plan;
    use crate::gate::github::tests::FakeApi;
    use crate::git::tests::{Scratch, scratch};

    const CANDIDATE: &[u8] = b"\x7fELF candidate";

    /// Writes `plan` and results answering it, edited by `edit`, plus a candidate, into a scratch
    /// directory; returns it and the job for PR 7, run 100, attempt 1.
    fn job(name: &str, plan: &Plan, edit: impl FnOnce(&mut Results)) -> (Scratch, Evaluate) {
        let tmp = scratch(name);
        let dir = tmp.path();
        let plan_bytes = serde_json::to_vec(plan).unwrap();
        let mut results = Results {
            schema: ResultsSchema::V1,
            plan_sha256: sha256_hex(&plan_bytes),
            identity: plan.identity.clone(),
            candidate_sha256: sha256_hex(CANDIDATE),
            items: plan
                .items
                .iter()
                .map(|item| ItemResult {
                    id: item.id.clone(),
                    outcome: Outcome::Error {
                        reason: "candidate: unsupported kind".to_owned(),
                    },
                })
                .collect(),
        };
        edit(&mut results);
        let plan_sha256 = sha256_hex(&plan_bytes);
        fs::write(dir.join("plan.json"), plan_bytes).unwrap();
        fs::write(
            dir.join("results.json"),
            serde_json::to_vec(&results).unwrap(),
        )
        .unwrap();
        fs::write(dir.join("tc"), CANDIDATE).unwrap();
        let job = Evaluate {
            repository: "owner/theory-craft".to_owned(),
            pr_number: 7,
            run_id: 100,
            run_attempt: 1,
            plan: dir.join("plan.json"),
            plan_sha256,
            results: dir.join("results.json"),
            candidate: dir.join("tc"),
            report: dir.join("report.md"),
        };
        (tmp, job)
    }

    fn unmoved() -> FakeApi {
        FakeApi::pr(&"a".repeat(40), &"b".repeat(40))
    }

    /// The single status published, as `(sha, state)`.
    fn published(api: &FakeApi) -> Vec<(String, String)> {
        let posts = api.posts.borrow();
        let state = |fields: &[(String, String)]| fields[0].1.clone();
        posts
            .iter()
            .map(|(path, fields)| (path.rsplit('/').next().unwrap().to_owned(), state(fields)))
            .collect()
    }

    #[test]
    fn evaluate_empty_selection_passes_and_publishes_success_on_the_plan_head() {
        let empty = Plan {
            items: vec![],
            files: vec![],
            ..plan()
        };
        let (_tmp, job) = job("eval-pass", &empty, |_| ());
        let api = unmoved();
        assert_eq!(
            evaluate(&api, &job).unwrap(),
            Decision::Published(Verdict::Pass)
        );
        assert_eq!(published(&api), [("a".repeat(40), "success".to_owned())]);
        let report = fs::read_to_string(&job.report).unwrap();
        assert!(
            report.starts_with("## crosscheck/gate passed\n"),
            "{report}"
        );
        assert!(report.contains("No items are selected."));
    }

    #[test]
    fn evaluate_items_cannot_pass_without_a_comparator() {
        let (_tmp, job) = job("eval-fail", &plan(), |_| ());
        let api = unmoved();
        assert_eq!(
            evaluate(&api, &job).unwrap(),
            Decision::Published(Verdict::Fail(2))
        );
        assert_eq!(published(&api), [("a".repeat(40), "failure".to_owned())]);
        let report = fs::read_to_string(&job.report).unwrap();
        assert!(report.contains("| ERROR | `candidate: unsupported kind` |"));
    }

    #[test]
    fn evaluate_rejects_mismatched_results_and_publishes_failure() {
        type Edit = fn(&mut Results);
        let cases: [(Edit, &str); 4] = [
            (
                |r| r.plan_sha256 = "d".repeat(64),
                "results answer a different plan",
            ),
            (|r| drop(r.items.pop()), "missing item"),
            (|r| r.items.push(r.items[0].clone()), "duplicate item"),
            (
                |r| r.candidate_sha256 = "c".repeat(64),
                "results name another binary than candidate-bin",
            ),
        ];
        for (edit, reason) in cases {
            let (_tmp, job) = job("eval-reject", &plan(), edit);
            let api = unmoved();
            let decision = evaluate(&api, &job).unwrap();
            assert!(
                matches!(&decision, Decision::Published(Verdict::Rejected(r)) if r.contains(reason)),
                "{decision:?}"
            );
            assert_eq!(published(&api), [("a".repeat(40), "failure".to_owned())]);
            let report = fs::read_to_string(&job.report).unwrap();
            assert!(report.starts_with("## crosscheck/gate rejected the results\n"));
        }
    }

    #[test]
    fn evaluate_missing_results_are_rejected_not_ignored() {
        let (_tmp, job) = job("eval-missing", &plan(), |_| ());
        fs::remove_file(&job.results).unwrap();
        let api = unmoved();
        let decision = evaluate(&api, &job).unwrap();
        assert!(matches!(
            decision,
            Decision::Published(Verdict::Rejected(_))
        ));
        assert_eq!(published(&api), [("a".repeat(40), "failure".to_owned())]);
    }

    #[test]
    fn evaluate_moved_head_or_base_is_stale_and_publishes_nothing() {
        let moved = [
            FakeApi::pr(&"e".repeat(40), &"b".repeat(40)),
            FakeApi::pr(&"a".repeat(40), &"e".repeat(40)),
        ];
        for api in moved {
            // Even results that would be rejected publish nothing once the PR has moved.
            let (_tmp, job) = job("eval-stale", &plan(), |r| r.plan_sha256 = "d".repeat(64));
            assert_eq!(evaluate(&api, &job).unwrap(), Decision::Stale);
            assert!(api.posts.borrow().is_empty());
            assert!(!job.report.exists());
        }
    }

    #[test]
    fn evaluate_plan_of_another_run_or_a_later_attempt_is_rejected() {
        for edit in [
            |j: &mut Evaluate| j.run_id = 101,
            |j: &mut Evaluate| j.run_attempt = 0,
        ] {
            let (_tmp, mut job) = job("eval-other-run", &plan(), |_| ());
            edit(&mut job);
            let api = unmoved();
            let decision = evaluate(&api, &job).unwrap();
            assert!(matches!(
                decision,
                Decision::Published(Verdict::Rejected(_))
            ));
        }
    }

    #[test]
    fn evaluate_invalid_plan_is_an_error_and_publishes_nothing() {
        let (_tmp, job) = job("eval-bad-plan", &plan(), |_| ());
        fs::write(&job.plan, b"{}").unwrap();
        let api = unmoved();
        assert!(evaluate(&api, &job).is_err());
        assert!(api.posts.borrow().is_empty());
    }

    #[test]
    fn evaluate_plan_not_recorded_by_the_plan_job_or_for_another_pr_publishes_nothing() {
        type Edit = fn(&mut Evaluate);
        let cases: [(Edit, &str); 2] = [
            (|j| j.plan_sha256 = "d".repeat(64), "the plan job recorded"),
            (|j| j.pr_number = 8, "the plan is for PR 7"),
        ];
        for (edit, expected) in cases {
            let (_tmp, mut job) = job("eval-binding", &plan(), |_| ());
            edit(&mut job);
            let api = unmoved();
            let err = evaluate(&api, &job).unwrap_err();
            assert!(err.to_string().contains(expected), "{err}");
            assert!(api.posts.borrow().is_empty());
            assert!(!job.report.exists());
        }
    }

    #[test]
    fn evaluate_plan_of_another_run_on_a_moved_pr_publishes_nothing() {
        let (_tmp, mut job) = job("eval-foreign", &plan(), |_| ());
        job.run_id = 101;
        let api = FakeApi::pr(&"e".repeat(40), &"b".repeat(40));
        let err = evaluate(&api, &job).unwrap_err();
        assert!(err.to_string().contains("the PR has moved"), "{err}");
        assert!(api.posts.borrow().is_empty());
        assert!(!job.report.exists());
    }
}
