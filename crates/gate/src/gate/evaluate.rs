//! `cargo xtask gate evaluate`: verifies the results against the exact plan and the PR as it is
//! now, holds every answer to BASE's expected output with the BASE comparator, reads the
//! approvals on the plan's head (§14.3), applies the coverage drop rule against BASE
//! (ADR-0005 §3), writes `report.md`, publishes
//! `crosscheck/gate` for the plan's head SHA and posts the report as the sticky PR comment
//! (docs/design/crosscheck.md §14.2, job `evaluate`).
//!
//! A moved head or base makes the run stale: nothing is written or published, and the job exits
//! successfully so that the fresh run decides.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use tc_judge::driver::identity::Observed;
use tc_judge::driver::kinds::Kinds;
use tc_judge::driver::plan::{PLAN_CAP, Plan};
use tc_judge::driver::results::{Outcome, RESULTS_CAP, Results, verify};
use tc_judge::driver::{excerpt, sha256_hex};

use super::approval;
use super::collect::CANDIDATE_CAP;
use super::corpus::{self, Corpus};
use super::github::{Api, GhCli, observe, post_status, upsert_comment};
use super::report::{Judge, Scored, Status, Verdict, render};
use super::{LEGACY_TOOLCHAIN, has_legacy_toolchain, read_file_capped};
use crate::coverage_check::{self, Delta};
use crate::flags::Flags;
use crate::git;

const FLAGS: &[&str] = &[
    "repository",
    "pr",
    "run-id",
    "run-attempt",
    "run-url",
    "plan",
    "plan-sha256",
    "results",
    "candidate",
    "coverage-base",
    "coverage-candidate",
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
    /// The workflow run's web page, linked from the status.
    pub run_url: String,
    /// The downloaded `plan.json`.
    pub plan: PathBuf,
    /// The sha256 of `plan.json` that the `plan` job recorded in its outputs.
    pub plan_sha256: String,
    /// The downloaded `results.json`.
    pub results: PathBuf,
    /// The downloaded `candidate-bin` binary.
    pub candidate: PathBuf,
    /// The BASE checkout: the self-test corpus is read from it, and both coverage reports were
    /// measured in it, so their file names are under it.
    pub workspace: PathBuf,
    /// sha256 of the BASE build whose comparator judges, shown in the report.
    pub comparator_sha256: String,
    /// The `cargo llvm-cov` summary of BASE, measured by BASE code in this run.
    pub coverage_base: PathBuf,
    /// The `cargo llvm-cov` summary of the PR, measured by PR code in this run.
    pub coverage_candidate: PathBuf,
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

/// Parses the flags and evaluates through `gh`, with `root` as the coverage reports' workspace.
/// Fails the job unless the gate passed or the run is stale.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, FLAGS)?;
    let job = Evaluate {
        repository: flags.get("repository")?.to_owned(),
        pr_number: flags.parse_value("pr")?,
        run_id: flags.parse_value("run-id")?,
        run_attempt: flags.parse_value("run-attempt")?,
        run_url: flags.get("run-url")?.to_owned(),
        plan: flags.path("plan")?,
        plan_sha256: flags.get("plan-sha256")?.to_owned(),
        results: flags.path("results")?,
        candidate: flags.path("candidate")?,
        workspace: root.to_path_buf(),
        comparator_sha256: running_sha256()?,
        coverage_base: flags.path("coverage-base")?,
        coverage_candidate: flags.path("coverage-candidate")?,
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
    ensure!(
        job.run_url.starts_with("https://"),
        "--run-url must be an https URL"
    );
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
    let approvals = approval::read(api, &job.repository, identity.pr_number, &identity.head_sha)
        .inspect_err(|err| println!("evaluate: the approvals are unreadable: {err:#}"))
        .ok();
    let from_base = built_from_base(job, &identity.base_sha);
    let checked = check(&plan_bytes, job, &now).and_then(|results| {
        from_base.clone()?;
        selects_something(&plan)?;
        let statuses = judge(job, &plan, &results)?;
        Ok((results, statuses, coverage(job)?))
    });
    let approvals = approvals.as_ref();
    let judged_by = Judge {
        sha256: &job.comparator_sha256,
        base: from_base.is_ok().then_some(identity.base_sha.as_str()),
    };
    let (verdict, report) = match checked {
        Ok((results, statuses, deltas)) => {
            let verdict = score(&statuses, &deltas);
            let scored = Scored {
                plan: &plan,
                candidate_sha256: &results.candidate_sha256,
                statuses: &statuses,
                deltas: &deltas,
            };
            let report = render(identity, &verdict, approvals, &judged_by, Some(&scored));
            (verdict, report)
        }
        Err(reason) => {
            let verdict = Verdict::Rejected(reason);
            let report = render(identity, &verdict, approvals, &judged_by, None);
            (verdict, report)
        }
    };
    fs::write(&job.report, &report).context("writing report.md")?;
    post_status(
        api,
        &job.repository,
        &identity.head_sha,
        verdict.state(),
        &verdict.description(),
        &job.run_url,
    )?;
    upsert_comment(api, &job.repository, identity.pr_number, &report)?;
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

/// The floored crates' coverage deltas between the BASE and PR reports. A missing or invalid
/// report is a rejection reason, as an excerpt.
fn coverage(job: &Evaluate) -> Result<Vec<Delta>, String> {
    let read = |what: &str, path: &Path| {
        read_file_capped(path, coverage_check::REPORT_CAP)
            .and_then(|bytes| coverage_check::parse(&job.workspace, &bytes))
            .map_err(|e| excerpt(&format!("{what} coverage report: {e:#}")))
    };
    let base = read("BASE", &job.coverage_base)?;
    let candidate = read("PR", &job.coverage_candidate)?;
    Ok(coverage_check::deltas(&base, &candidate))
}

/// Checks that the judge is BASE: the checkout this job runs in, `workspace`, is at the plan's
/// BASE commit, has no change against it after the build, and holds no legacy toolchain file.
/// Any other commit, a change, such a file, or no checkout is a rejection reason, as an excerpt.
fn built_from_base(job: &Evaluate, base: &str) -> Result<(), String> {
    let checked = git::commit(&job.workspace, "HEAD")
        .and_then(|head| Ok((head, git::is_clean(&job.workspace)?)));
    match checked {
        Ok((head, _)) if head != base => Err(excerpt(&format!(
            "the judge's checkout is at {head}, not BASE"
        ))),
        Ok((_, true)) if has_legacy_toolchain(&job.workspace) => Err(format!(
            "the judge's checkout holds a {LEGACY_TOOLCHAIN} file, which could pick the toolchain"
        )),
        Ok((_, true)) => Ok(()),
        Ok((_, false)) => Err("the judge's checkout has changes against BASE".to_owned()),
        Err(err) => Err(excerpt(&format!("the judge's checkout: {err:#}"))),
    }
}

/// While BASE supports the self-test kind its corpus is selected, so a plan that selects nothing
/// is a rejection reason.
fn selects_something(plan: &Plan) -> Result<(), String> {
    let supported = Kinds::builtin()
        .map_err(|err| excerpt(&format!("BASE kinds: {err}")))?
        .supports(corpus::KIND);
    if supported && plan.items.is_empty() {
        Err("the plan selects no item, but BASE supports the self-test kind".to_owned())
    } else {
        Ok(())
    }
}

/// Each planned item's status, in plan order: the candidate's `ERROR`, or the BASE comparator's
/// judgement of its answer against BASE's expected output. An answer of a kind BASE holds no
/// expected outputs for cannot pass. An unreadable corpus is a rejection reason, as an excerpt.
fn judge(job: &Evaluate, plan: &Plan, results: &Results) -> Result<Vec<Status>, String> {
    let corpus = Corpus::load(&job.workspace)
        .map_err(|e| excerpt(&format!("BASE self-test corpus: {e:#}")))?;
    let status = |id: &str, kind: &str| {
        let outcome = results.items.iter().find(|result| result.id == id);
        match outcome.map(|result| &result.outcome) {
            Some(Outcome::Error { reason }) => Status::Error(reason.clone()),
            Some(Outcome::Ok { output }) if kind == corpus::KIND => {
                Status::from(corpus.judge(id, output))
            }
            Some(Outcome::Ok { .. }) => Status::Fail("BASE holds no expected output".to_owned()),
            None => Status::Fail("no result".to_owned()),
        }
    };
    Ok(plan
        .items
        .iter()
        .map(|item| status(&item.id, &item.kind))
        .collect())
}

/// Every item must pass; then the gate passes unless a floored crate's coverage dropped.
fn score(statuses: &[Status], deltas: &[Delta]) -> Verdict {
    let failed = statuses
        .iter()
        .filter(|status| **status != Status::Pass)
        .count();
    let dropped = deltas.iter().filter(|delta| delta.dropped()).count();
    match (failed, dropped) {
        (0, 0) => Verdict::Pass,
        (0, dropped) => Verdict::CoverageDropped(dropped),
        (failed, _) => Verdict::Fail(failed),
    }
}

/// sha256 of the running executable: the BASE build whose comparator judges.
pub(crate) fn running_sha256() -> Result<String> {
    let exe = std::env::current_exe().context("locating the running executable")?;
    let mut file = File::open(&exe).with_context(|| format!("opening {}", exe.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        let read = file
            .read(&mut buffer)
            .with_context(|| format!("hashing {}", exe.display()))?;
        match buffer.get(..read) {
            Some([]) | None => break,
            Some(chunk) => hasher.update(chunk),
        }
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use tc_judge::driver::results::{ItemResult, Outcome, ResultsSchema};

    use super::*;
    use crate::gate::approval::approve;
    use crate::gate::approval::tests::{serve_comment, serve_posted_statuses, serve_role};
    use crate::gate::collect::tests::plan;
    use crate::gate::corpus::tests::corpus_files;
    use crate::gate::corpus::tests::workspace;
    use crate::gate::github::tests::FakeApi;
    use crate::git::tests::{Scratch, commit_files, git, scratch};

    const CANDIDATE: &[u8] = b"\x7fELF candidate";

    /// A `cargo llvm-cov` summary with `covered` of 1,000 lines in `crates/core` of the checkout
    /// `workspace`.
    fn coverage_report(workspace: &Path, covered: u64) -> String {
        let filename = workspace.join("crates/core/src/lib.rs");
        serde_json::json!({ "data": [{ "files": [{
            "filename": filename,
            "summary": { "lines": { "count": 1000, "covered": covered } },
        }] }] })
        .to_string()
    }

    /// Writes `plan` and results answering it, edited by `edit`, plus a candidate, into a scratch
    /// directory; returns it and the job for PR 7, run 100, attempt 1.
    ///
    /// The judge's checkout is a repository holding the self-test corpus, and the plan's base is
    /// its commit.
    fn job(name: &str, plan: &Plan, edit: impl FnOnce(&mut Results)) -> (Scratch, Evaluate) {
        job_at(name, plan, &corpus_files(), edit)
    }

    /// [`job`], with a checkout holding `files` instead of the corpus.
    fn job_at(
        name: &str,
        plan: &Plan,
        files: &[(String, String)],
        edit: impl FnOnce(&mut Results),
    ) -> (Scratch, Evaluate) {
        let tmp = scratch(name);
        let dir = tmp.path();
        let ws = dir.join("ws");
        fs::create_dir(&ws).unwrap();
        git(&ws, &["init", "-q", "-b", "main"]);
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        let mut plan = plan.clone();
        plan.identity.base_sha = commit_files(&ws, &files);
        let plan = &plan;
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
        fs::write(dir.join("base.json"), coverage_report(&ws, 950)).unwrap();
        fs::write(dir.join("pr.json"), coverage_report(&ws, 950)).unwrap();
        let job = Evaluate {
            repository: "owner/theory-craft".to_owned(),
            pr_number: 7,
            run_id: 100,
            run_attempt: 1,
            run_url: "https://github.com/owner/theory-craft/actions/runs/100".to_owned(),
            plan: dir.join("plan.json"),
            plan_sha256,
            results: dir.join("results.json"),
            candidate: dir.join("tc"),
            workspace: ws,
            comparator_sha256: "e".repeat(64),
            coverage_base: dir.join("base.json"),
            coverage_candidate: dir.join("pr.json"),
            report: dir.join("report.md"),
        };
        (tmp, job)
    }

    /// The PR as `job`'s plan left it.
    fn unmoved(job: &Evaluate) -> FakeApi {
        let identity = planned(job);
        FakeApi::pr(&identity.head_sha, &identity.base_sha)
    }

    fn planned(job: &Evaluate) -> tc_judge::driver::identity::RunIdentity {
        Plan::parse(&fs::read(&job.plan).unwrap()).unwrap().identity
    }

    /// The statuses published, as `(sha, state)`.
    fn published(api: &FakeApi) -> Vec<(String, String)> {
        let posts = api.posts.borrow();
        let state = |fields: &[(String, String)]| fields[0].1.clone();
        posts
            .iter()
            .filter(|(path, _)| path.contains("/statuses/"))
            .map(|(path, fields)| (path.rsplit('/').next().unwrap().to_owned(), state(fields)))
            .collect()
    }

    #[test]
    fn evaluate_empty_selection_is_rejected_while_base_supports_the_self_test_kind() {
        let empty = Plan {
            items: vec![],
            files: vec![],
            ..plan()
        };
        let (_tmp, job) = job("eval-empty", &empty, |_| ());
        let api = unmoved(&job);
        let decision = evaluate(&api, &job).unwrap();
        assert!(
            matches!(&decision, Decision::Published(Verdict::Rejected(r)) if r.contains("selects no item")),
            "{decision:?}"
        );
        assert_eq!(published(&api), [("a".repeat(40), "failure".to_owned())]);
    }

    #[test]
    fn evaluate_judge_checkout_not_at_base_is_rejected_and_reported_unverified() {
        let (_tmp, job) = passing_job("eval-not-base");
        commit_files(&job.workspace, &[("notes.txt", "moved")]);
        let api = unmoved(&job);
        let decision = evaluate(&api, &job).unwrap();
        assert!(
            matches!(&decision, Decision::Published(Verdict::Rejected(r)) if r.contains("not BASE")),
            "{decision:?}"
        );
        assert_eq!(published(&api), [("a".repeat(40), "failure".to_owned())]);
        let report = fs::read_to_string(&job.report).unwrap();
        assert!(
            report.contains("judge's checkout not verified as BASE\n"),
            "{report}"
        );
    }

    #[test]
    fn evaluate_judge_checkout_with_changes_against_base_is_rejected() {
        let changes: [fn(&Path) -> std::io::Result<()>; 2] = [
            |ws| fs::write(ws.join(corpus::DIR).join("tolerance.toml"), "x"),
            |ws| fs::write(ws.join("build.rs"), "fn main() {}"),
        ];
        for change in changes {
            let (_tmp, job) = passing_job("eval-dirty");
            change(&job.workspace).unwrap();
            let api = unmoved(&job);
            let decision = evaluate(&api, &job).unwrap();
            assert!(
                matches!(&decision, Decision::Published(Verdict::Rejected(r)) if r.contains("has changes against BASE")),
                "{decision:?}"
            );
            let report = fs::read_to_string(&job.report).unwrap();
            assert!(report.contains("judge's checkout not verified as BASE\n"));
        }
    }

    #[test]
    fn evaluate_judge_checkout_with_a_legacy_toolchain_file_is_rejected() {
        let mut files = corpus_files();
        files.push((LEGACY_TOOLCHAIN.to_owned(), "1.100.1\n".to_owned()));
        let plan = corpus_plan("eval-toolchain-plan");
        let (_tmp, job) = job_at("eval-toolchain", &plan, &files, |r| answer(r, "", 0));
        let api = unmoved(&job);
        let decision = evaluate(&api, &job).unwrap();
        assert!(
            matches!(&decision, Decision::Published(Verdict::Rejected(r)) if r.contains("rust-toolchain file")),
            "{decision:?}"
        );
    }

    #[test]
    fn evaluate_judge_checkout_that_is_no_repository_is_rejected() {
        let (_tmp, mut job) = passing_job("eval-no-checkout");
        job.workspace = PathBuf::from("/nonexistent");
        let api = unmoved(&job);
        let decision = evaluate(&api, &job).unwrap();
        assert!(
            matches!(&decision, Decision::Published(Verdict::Rejected(r)) if r.contains("the judge's checkout")),
            "{decision:?}"
        );
    }

    #[test]
    fn evaluate_candidate_errors_fail_every_item() {
        let (_tmp, job) = job("eval-fail", &plan(), |_| ());
        let api = unmoved(&job);
        assert_eq!(
            evaluate(&api, &job).unwrap(),
            Decision::Published(Verdict::Fail(2))
        );
        assert_eq!(published(&api), [("a".repeat(40), "failure".to_owned())]);
        let report = fs::read_to_string(&job.report).unwrap();
        assert!(report.contains("| ERROR | `candidate: unsupported kind` |"));
    }

    /// `plan()` selecting the whole self-test corpus, staged under a scratch directory `name`.
    fn corpus_plan(name: &str) -> Plan {
        let tmp = scratch(name);
        let corpus = Corpus::load(workspace()).unwrap();
        let (items, files) = corpus.stage(tmp.path()).unwrap();
        Plan {
            items,
            files,
            ..plan()
        }
    }

    /// Answers every item with its expected output, `sum` of item `skewed` moved `ulps` doubles
    /// away from zero.
    fn answer(results: &mut Results, skewed: &str, ulps: u64) {
        for item in &mut results.items {
            let name = item.id.strip_prefix("selftest.").unwrap();
            let path = workspace().join(format!("{}/expected/{name}.json", corpus::DIR));
            let mut output: serde_json::Value =
                serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            if item.id == skewed {
                let sum = output["sum"].as_f64().unwrap();
                output["sum"] = f64::from_bits(sum.to_bits() + ulps).into();
            }
            item.outcome = Outcome::Ok { output };
        }
    }

    #[test]
    fn evaluate_expected_answers_pass_with_the_comparator_hash_in_the_report() {
        let (_tmp, job) = job(
            "eval-corpus-pass",
            &corpus_plan("eval-corpus-pass-plan"),
            |r| {
                answer(r, "selftest.thirds", 4);
            },
        );
        let api = unmoved(&job);
        assert_eq!(
            evaluate(&api, &job).unwrap(),
            Decision::Published(Verdict::Pass)
        );
        assert_eq!(published(&api), [("a".repeat(40), "success".to_owned())]);
        let report = fs::read_to_string(&job.report).unwrap();
        let comparator = format!(
            "- Comparator (BASE build) sha256: `{}`, judge built from BASE `{}`\n",
            "e".repeat(64),
            planned(&job).base_sha
        );
        assert!(report.contains(&comparator), "{report}");
        assert!(report.contains("| `selftest.thirds` | regression | `selftest` | PASS |  |\n"));
    }

    #[test]
    fn evaluate_answer_five_ulps_off_fails_its_item() {
        let (_tmp, job) = job(
            "eval-corpus-fail",
            &corpus_plan("eval-corpus-fail-plan"),
            |r| {
                answer(r, "selftest.thirds", 5);
            },
        );
        let api = unmoved(&job);
        assert_eq!(
            evaluate(&api, &job).unwrap(),
            Decision::Published(Verdict::Fail(1))
        );
        assert_eq!(published(&api), [("a".repeat(40), "failure".to_owned())]);
        let report = fs::read_to_string(&job.report).unwrap();
        assert!(
            report
                .contains("| `selftest.thirds` | regression | `selftest` | FAIL | `/sum FAIL` |\n"),
            "{report}"
        );
        assert!(report.contains("| `selftest.single` | regression | `selftest` | PASS |  |\n"));
    }

    #[test]
    fn evaluate_unreadable_base_corpus_rejects_the_results() {
        let mut files = corpus_files();
        for (path, text) in &mut files {
            if path.ends_with("/inventory.toml") {
                *text = "not an inventory".to_owned();
            }
        }
        let plan = corpus_plan("eval-no-corpus-plan");
        let (_tmp, job) = job_at("eval-no-corpus", &plan, &files, |r| {
            answer(r, "selftest.thirds", 0);
        });
        let api = unmoved(&job);
        let decision = evaluate(&api, &job).unwrap();
        assert!(
            matches!(&decision, Decision::Published(Verdict::Rejected(r)) if r.contains("BASE self-test corpus")),
            "{decision:?}"
        );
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
            let api = unmoved(&job);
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
        let api = unmoved(&job);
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
            let api = unmoved(&job);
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
        let api = unmoved(&job);
        fs::write(&job.plan, b"{}").unwrap();
        assert!(evaluate(&api, &job).is_err());
        assert!(api.posts.borrow().is_empty());
    }

    #[test]
    fn evaluate_plan_not_recorded_by_the_plan_job_or_for_another_pr_publishes_nothing() {
        type Edit = fn(&mut Evaluate);
        let cases: [(Edit, &str); 3] = [
            (|j| j.plan_sha256 = "d".repeat(64), "the plan job recorded"),
            (|j| j.pr_number = 8, "the plan is for PR 7"),
            (
                |j| j.run_url = "javascript:alert(1)".to_owned(),
                "--run-url must be an https URL",
            ),
        ];
        for (edit, expected) in cases {
            let (_tmp, mut job) = job("eval-binding", &plan(), |_| ());
            edit(&mut job);
            let api = unmoved(&job);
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

    /// A job over the whole self-test corpus whose every answer is the expected one.
    fn passing_job(name: &str) -> (Scratch, Evaluate) {
        job(name, &corpus_plan(&format!("{name}-plan")), |r| {
            answer(r, "", 0);
        })
    }

    #[test]
    fn evaluate_coverage_drop_over_half_a_point_fails_the_gate() {
        let (_tmp, job) = passing_job("eval-coverage-drop");
        fs::write(
            &job.coverage_candidate,
            coverage_report(&job.workspace, 944),
        )
        .unwrap();
        let api = unmoved(&job);
        assert_eq!(
            evaluate(&api, &job).unwrap(),
            Decision::Published(Verdict::CoverageDropped(1))
        );
        assert_eq!(published(&api), [("a".repeat(40), "failure".to_owned())]);
        let report = fs::read_to_string(&job.report).unwrap();
        assert!(
            report.contains("| core | 95.00% → 94.40% | DROPPED over 0.5 pp |\n"),
            "{report}"
        );
    }

    #[test]
    fn evaluate_coverage_drop_of_half_a_point_passes() {
        let (_tmp, job) = passing_job("eval-coverage-edge");
        fs::write(
            &job.coverage_candidate,
            coverage_report(&job.workspace, 945),
        )
        .unwrap();
        let api = unmoved(&job);
        assert_eq!(
            evaluate(&api, &job).unwrap(),
            Decision::Published(Verdict::Pass)
        );
        let report = fs::read_to_string(&job.report).unwrap();
        assert!(
            report.contains("| core | 95.00% → 94.50% | ok |\n"),
            "{report}"
        );
    }

    #[test]
    fn evaluate_missing_coverage_report_is_rejected() {
        for side in ["base.json", "pr.json"] {
            let (tmp, job) = passing_job("eval-coverage-missing");
            fs::remove_file(tmp.path().join(side)).unwrap();
            let api = unmoved(&job);
            let decision = evaluate(&api, &job).unwrap();
            assert!(
                matches!(&decision, Decision::Published(Verdict::Rejected(r)) if r.contains("coverage report")),
                "{side}: {decision:?}"
            );
            assert_eq!(published(&api), [("a".repeat(40), "failure".to_owned())]);
        }
    }

    #[test]
    fn evaluate_reports_the_approvals_on_the_plan_head() {
        let (_tmp, job) = passing_job("eval-approvals");
        let mut api = unmoved(&job);
        serve_role(&mut api, "owner", "admin");
        let command = format!("/crosscheck approve inventory {}", "a".repeat(40));
        serve_comment(&mut api, 1, 7, "owner", &command);
        approve(&api, "owner/theory-craft", 7, 1).unwrap();
        serve_posted_statuses(&mut api);
        evaluate(&api, &job).unwrap();
        let report = fs::read_to_string(&job.report).unwrap();
        assert!(
            report.contains("- Approvals on the head: inventory\n"),
            "{report}"
        );
    }

    #[test]
    fn evaluate_unreadable_approvals_still_publish_the_verdict() {
        let (_tmp, job) = passing_job("eval-approvals-down");
        let mut api = unmoved(&job);
        api.broken.insert(format!(
            "repos/owner/theory-craft/commits/{}/statuses?per_page=100&page=1",
            "a".repeat(40)
        ));
        assert_eq!(
            evaluate(&api, &job).unwrap(),
            Decision::Published(Verdict::Pass)
        );
        assert_eq!(published(&api), [("a".repeat(40), "success".to_owned())]);
        let report = fs::read_to_string(&job.report).unwrap();
        assert!(report.contains("- Approvals on the head: unreadable; see the job log\n"));
    }

    #[test]
    fn evaluate_posts_the_report_as_the_sticky_comment() {
        let (_tmp, job) = passing_job("eval-comment");
        let api = unmoved(&job);
        evaluate(&api, &job).unwrap();
        let report = fs::read_to_string(&job.report).unwrap();
        let posts = api.posts.borrow();
        let comments: Vec<_> = posts
            .iter()
            .filter(|(path, _)| path == "repos/owner/theory-craft/issues/7/comments")
            .collect();
        assert_eq!(comments.len(), 1);
        let body = &comments[0].1[0].1;
        assert_eq!(body, &format!("<!-- crosscheck/gate -->\n{report}"));
    }
}
