//! `cargo xtask gate selftest --candidate <probe_candidate> --work <dir>`: drives the gate's own
//! guard, `plan`, `collect` and `evaluate` code over the controlled probes of
//! docs/design/crosscheck.md §14.4, and passes only if the healthy control passes and every
//! probe is rejected as expected.
//!
//! The probes run against a synthetic repository built under `<dir>` from this checkout's
//! self-test corpus and comparator source, and against a [`github::SyntheticGithub`]; the
//! candidate is the [`candidate`] binary, run on the host by the real session code. This proves
//! that a comparator change reaches evaluation only through the guard and a maintainer's
//! approval, that `evaluate` judges only from a checkout at BASE, and that mixed-up, replayed,
//! stale or malformed results are rejected. The repository also holds one L4 fixture
//! ([`l4`]), so the probes prove that the ratchet blocks a regression, an unapproved tolerance,
//! golden or game data change and a stale baseline, that a `proposed.json` or plan other than
//! the planned one is rejected, and that a candidate reading goldens from its inputs finds none. That the running build is BASE's own is the
//! workflow's guarantee, which the workflow lint holds. It is not tamper-proofing: a candidate
//! can still fabricate answers (§14.6).

pub mod candidate;
pub mod github;
pub mod l4;

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use tc_judge::baseline::Blocker;
use tc_judge::driver::identity::RunIdentity;
use tc_judge::driver::plan::Plan;
use tc_judge::driver::results::{ItemResult, Results};
use tc_judge::driver::sandbox::Launch;
use tc_judge::driver::sha256_hex;

use self::github::SyntheticGithub;
use self::l4::Answers;
use super::approval::{self, Outcome as Approval};
use super::collect::{run_items, stage};
use super::corpus;
use super::evaluate::{Decision, Evaluate, evaluate, running_sha256};
use super::plan::write_plan;
use super::report::Verdict;
use crate::flags::Flags;
use crate::{git, guard};

/// The synthetic repository, pull request and workflow run.
const REPOSITORY: &str = "gate-selftest/synthetic";
const PR: u64 = 1;
const RUN_ID: u64 = 1;

/// The comparator source the comparator-swap head replaces.
const COMPARATOR_SOURCE: &str = "crates/judge/src/compare.rs";

/// The comparator-swap head's comparator, which accepts every answer.
const ACCEPT_EVERYTHING: &str = "//! A comparator that accepts every answer.\n\n\
                                 pub fn compare() -> bool {\n    true\n}\n";

/// How far the skewed candidate's answers are off: one more ULP than the tolerance allows.
const SKEW_ULPS: u64 = 5;

/// How a gate run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// `crosscheck/gate` success.
    Passed,
    /// `crosscheck/gate` failure: an item did not pass the BASE comparator.
    Failed,
    /// `crosscheck/gate` failure: every item passed, but the L4 ratchet has these blockers.
    Blocked(Vec<Blocker>),
    /// `crosscheck/gate` failure: the results were rejected as invalid.
    Rejected,
    /// The run was stale and published nothing.
    Stale,
    /// Anything else: a coverage failure, a stale run that published, or a report without the
    /// BASE comparator hash and the BASE commit it was built from.
    Unexpected,
}

/// A controlled gate run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// The control: correct answers on a PR that changes no protected path.
    Healthy,
    /// Answers 5 ULPs off on one key.
    FiveUlps,
    /// `results.json` cut in half.
    TruncatedResults,
    /// `results.json` with an item the plan does not hold.
    ExtraItem,
    /// `results.json` with an item twice.
    DuplicateItem,
    /// `results.json` answering another plan.
    WrongPlanHash,
    /// The PR's head moved after the plan.
    StaleHead,
    /// The PR's base moved after the plan.
    StaleBase,
    /// A head whose comparator source accepts everything, approved so the guard lets it through,
    /// with answers 5 ULPs off.
    ComparatorSwap,
    /// Correct answers judged from a checkout of the comparator-swap head instead of BASE.
    JudgeNotAtBase,
    /// Answers 5 ULPs off, judged from a checkout at BASE whose comparator source was rewritten
    /// to accept everything, as a build script could.
    DirtyJudge,
    /// An L4 answer that turns a passing record into a failing one.
    L4Flip,
    /// L4 answers 5 ULPs off in the `proposed` run only, on a head that loosens the tolerance,
    /// without an approval.
    LooseTolerance,
    /// L4 answers that match BASE's golden in the `regression` run and a head's edited golden in
    /// the `proposed` run, without an approval.
    GoldenEdit,
    /// Healthy answers on a head whose committed baseline is not the proposed run's.
    StaleBaseline,
    /// Healthy answers judged with a `proposed.json` that is not the plan's.
    ProposedMismatch,
    /// Healthy answers to a plan without the inventories' L4 items.
    PlanMismatch,
    /// A head that changes only the game data and commits the baseline its proposed run moved
    /// to, without an approval.
    DataOnly,
    /// A candidate that answers from any golden among its staged inputs.
    GoldenReader,
}

impl Probe {
    /// Every probe, in the order they run.
    pub const ALL: [Self; 19] = [
        Self::Healthy,
        Self::FiveUlps,
        Self::TruncatedResults,
        Self::ExtraItem,
        Self::DuplicateItem,
        Self::WrongPlanHash,
        Self::StaleHead,
        Self::StaleBase,
        Self::ComparatorSwap,
        Self::JudgeNotAtBase,
        Self::DirtyJudge,
        Self::L4Flip,
        Self::LooseTolerance,
        Self::GoldenEdit,
        Self::StaleBaseline,
        Self::ProposedMismatch,
        Self::PlanMismatch,
        Self::DataOnly,
        Self::GoldenReader,
    ];

    /// The probe's name in the job log.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::FiveUlps => "five-ulps",
            Self::TruncatedResults => "truncated-results",
            Self::ExtraItem => "extra-item",
            Self::DuplicateItem => "duplicate-item",
            Self::WrongPlanHash => "wrong-plan-hash",
            Self::StaleHead => "stale-head",
            Self::StaleBase => "stale-base",
            Self::ComparatorSwap => "comparator-swap",
            Self::JudgeNotAtBase => "judge-not-at-base",
            Self::DirtyJudge => "dirty-judge",
            Self::L4Flip => "l4-flip",
            Self::LooseTolerance => "loose-tolerance",
            Self::GoldenEdit => "golden-edit",
            Self::StaleBaseline => "stale-baseline",
            Self::ProposedMismatch => "proposed-mismatch",
            Self::PlanMismatch => "plan-mismatch",
            Self::DataOnly => "data-only",
            Self::GoldenReader => "golden-reader",
        }
    }

    /// The outcome the gate must reach: every probe but the control is rejected, and an L4
    /// probe the ratchet blocks by exactly its blockers.
    #[must_use]
    pub fn expected(self) -> Outcome {
        match self {
            Self::Healthy => Outcome::Passed,
            Self::FiveUlps | Self::ComparatorSwap => Outcome::Failed,
            Self::L4Flip | Self::GoldenReader => {
                Outcome::Blocked(vec![Blocker::StaleBaseline, Blocker::UnapprovedRegressions])
            }
            Self::LooseTolerance | Self::GoldenEdit | Self::DataOnly => {
                Outcome::Blocked(vec![Blocker::UnapprovedInventory])
            }
            Self::StaleBaseline => Outcome::Blocked(vec![Blocker::StaleBaseline]),
            Self::TruncatedResults
            | Self::ExtraItem
            | Self::DuplicateItem
            | Self::WrongPlanHash
            | Self::ProposedMismatch
            | Self::PlanMismatch
            | Self::JudgeNotAtBase
            | Self::DirtyJudge => Outcome::Rejected,
            Self::StaleHead | Self::StaleBase => Outcome::Stale,
        }
    }
}

/// One probe's expected and observed outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// The probe.
    pub probe: Probe,
    /// What it must come to.
    pub expected: Outcome,
    /// What it came to.
    pub observed: Outcome,
}

/// Parses the flags, runs every probe, prints each outcome and fails unless all are as expected.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, &["candidate", "work"])?;
    let lab = Lab::new(root, &flags.path("candidate")?, &flags.path("work")?)?;
    let observations = Probe::ALL
        .into_iter()
        .map(|probe| {
            let observed = lab
                .probe(probe)
                .with_context(|| format!("probe {}", probe.name()))?;
            let expected = probe.expected();
            println!(
                "gate-selftest: {}: expected {expected:?}, observed {observed:?}",
                probe.name()
            );
            Ok(Observation {
                probe,
                expected,
                observed,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    check(&observations)
}

/// Fails unless every probe came to its expected outcome.
fn check(observations: &[Observation]) -> Result<()> {
    let wrong: Vec<&str> = observations
        .iter()
        .filter(|o| o.observed != o.expected)
        .map(|o| o.probe.name())
        .collect();
    ensure!(
        wrong.is_empty(),
        "gate-selftest: {} probe(s) did not end as expected: {}",
        wrong.len(),
        wrong.join(", ")
    );
    println!(
        "gate-selftest: all {} probes ended as expected",
        observations.len()
    );
    Ok(())
}

/// A collected run: its plan and the results the candidate gave.
struct Run {
    plan: PathBuf,
    plan_sha256: String,
    results: Results,
}

/// The synthetic repository and the candidate.
struct Setup {
    work: PathBuf,
    repo: PathBuf,
    candidate: PathBuf,
    coverage: PathBuf,
    comparator: String,
    base: String,
    plain: String,
    swap: String,
}

/// The setup and the plain head's runs the probes share.
struct Lab {
    setup: Setup,
    healthy: Run,
    skewed: Run,
}

impl Lab {
    /// Sets up in the fresh directory `work`, then collects the plain head's healthy and skewed
    /// runs.
    fn new(root: &Path, candidate: &Path, work: &Path) -> Result<Self> {
        let setup = Setup::new(root, candidate, work)?;
        let healthy = setup.collect("healthy-run", &setup.plain, 0, Answers::Healthy)?;
        let skewed = setup.collect("skewed-run", &setup.plain, SKEW_ULPS, Answers::Healthy)?;
        Ok(Self {
            setup,
            healthy,
            skewed,
        })
    }

    fn probe(&self, probe: Probe) -> Result<Outcome> {
        let setup = &self.setup;
        let github = || SyntheticGithub::new(REPOSITORY, PR, &setup.plain, &setup.base);
        let healthy = &self.healthy;
        let bytes = |results: &Results| serde_json::to_vec(results).context("serialising results");
        let mut results = healthy.results.clone();
        let first = results
            .items
            .first()
            .cloned()
            .context("the healthy run has no items")?;
        let name = probe.name();
        match probe {
            Probe::Healthy => setup.evaluate(name, healthy, &bytes(&results)?, &github()),
            Probe::FiveUlps => {
                let skewed = &self.skewed;
                setup.evaluate(name, skewed, &bytes(&skewed.results)?, &github())
            }
            Probe::TruncatedResults => {
                let whole = bytes(&results)?;
                let half = whole.get(..whole.len() / 2).unwrap_or_default();
                setup.evaluate(name, healthy, half, &github())
            }
            Probe::ExtraItem => {
                results.items.push(ItemResult {
                    id: "selftest.extra".to_owned(),
                    outcome: first.outcome,
                });
                setup.evaluate(name, healthy, &bytes(&results)?, &github())
            }
            Probe::DuplicateItem => {
                results.items.push(first);
                setup.evaluate(name, healthy, &bytes(&results)?, &github())
            }
            Probe::WrongPlanHash => {
                results.plan_sha256 = sha256_hex(b"another plan");
                setup.evaluate(name, healthy, &bytes(&results)?, &github())
            }
            Probe::StaleHead => {
                let moved = SyntheticGithub::new(REPOSITORY, PR, &setup.swap, &setup.base);
                setup.evaluate(name, healthy, &bytes(&results)?, &moved)
            }
            Probe::StaleBase => {
                let moved = SyntheticGithub::new(REPOSITORY, PR, &setup.plain, &setup.swap);
                setup.evaluate(name, healthy, &bytes(&results)?, &moved)
            }
            Probe::ComparatorSwap => setup.comparator_swap(),
            Probe::JudgeNotAtBase => {
                let checkout = setup.work.join("swap-checkout");
                let at = path_text(&checkout)?;
                git(
                    &setup.repo,
                    &["worktree", "add", "-q", "--detach", at, &setup.swap],
                )?;
                setup.evaluate_from(&checkout, name, healthy, &bytes(&results)?, &github())
            }
            Probe::DirtyJudge => {
                let checkout = setup.work.join("dirty-checkout");
                let at = path_text(&checkout)?;
                git(
                    &setup.repo,
                    &["worktree", "add", "-q", "--detach", at, &setup.base],
                )?;
                fs::write(checkout.join(COMPARATOR_SOURCE), ACCEPT_EVERYTHING)
                    .context("rewriting the comparator source")?;
                let skewed = &self.skewed;
                setup.evaluate_from(&checkout, name, skewed, &bytes(&skewed.results)?, &github())
            }
            Probe::L4Flip
            | Probe::LooseTolerance
            | Probe::GoldenEdit
            | Probe::StaleBaseline
            | Probe::DataOnly
            | Probe::GoldenReader
            | Probe::ProposedMismatch
            | Probe::PlanMismatch => setup.l4_probe(probe, &github()),
        }
    }
}

impl Setup {
    /// Builds the synthetic repository in the fresh directory `work`: `main` holds `root`'s
    /// self-test corpus and comparator source, the plain head changes an unprotected file, and
    /// the swap head replaces the comparator source.
    fn new(root: &Path, candidate: &Path, work: &Path) -> Result<Self> {
        fs::create_dir(work).with_context(|| format!("creating {}", work.display()))?;
        let repo = work.join("repo");
        fs::create_dir(&repo).context("creating the synthetic repository")?;
        git(&repo, &["init", "-q", "-b", "main"])?;
        let mut files = vec![COMPARATOR_SOURCE.to_owned()];
        files.extend(corpus::files(root)?);
        let side = l4::files();
        let side = side.iter().map(|(path, text)| (*path, Some(text)));
        let copied = files.iter().map(|path| (path.as_str(), None));
        for (file, text) in copied.chain(side) {
            let to = repo.join(file);
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("creating {}", parent.display()))?;
            }
            match text {
                Some(text) => fs::write(&to, text).map(drop),
                None => fs::copy(root.join(file), &to).map(drop),
            }
            .with_context(|| format!("writing {file}"))?;
        }
        let base = commit(&repo, None, &[])?;
        let note = ("notes.txt", "a change outside every protected path\n");
        let plain = commit(&repo, Some("plain"), &[note])?;
        let swap = commit(
            &repo,
            Some("swap"),
            &[(COMPARATOR_SOURCE, ACCEPT_EVERYTHING)],
        )?;
        let coverage = work.join("coverage.json");
        fs::write(&coverage, br#"{"data":[{"files":[]}]}"#).context("writing coverage.json")?;
        Ok(Self {
            work: work.to_path_buf(),
            repo,
            candidate: candidate.to_path_buf(),
            coverage,
            comparator: running_sha256()?,
            base,
            plain,
            swap,
        })
    }

    /// The swap head reaches evaluation only once a maintainer approved it, and the BASE
    /// comparator, named in the report, still fails its skewed answers.
    fn comparator_swap(&self) -> Result<Outcome> {
        let mut github = SyntheticGithub::new(REPOSITORY, PR, &self.swap, &self.base);
        let guard_args = [
            "--base",
            &self.base,
            "--head",
            &self.swap,
            "--repository",
            REPOSITORY,
            "--pr",
            "1",
        ];
        ensure!(
            guard::check(&github, &self.repo, &guard_args).is_err(),
            "the guard let the comparator change through without an approval"
        );
        let comment = github.comment(&format!("/crosscheck approve inventory {}", self.swap));
        let approved = approval::approve(&github, REPOSITORY, PR, comment)?;
        ensure!(
            approved == Approval::Approved,
            "the approval was not set: {approved:?}"
        );
        guard::check(&github, &self.repo, &guard_args).context("the approved guard")?;
        let run = self.collect("swap-run", &self.swap, SKEW_ULPS, Answers::Healthy)?;
        let results = serde_json::to_vec(&run.results).context("serialising results")?;
        let outcome = self.evaluate(Probe::ComparatorSwap.name(), &run, &results, &github)?;
        let report = fs::read_to_string(
            self.work
                .join(Probe::ComparatorSwap.name())
                .join("report.md"),
        )
        .context("reading the comparator-swap report")?;
        let hash = format!(
            "- Comparator (BASE build) sha256: `{}`, judge built from BASE `{}`\n",
            self.comparator, self.base
        );
        Ok(if report.contains(&hash) {
            outcome
        } else {
            Outcome::Unexpected
        })
    }

    /// Runs the L4 ratchet probe `probe`, observing and publishing through `github`.
    fn l4_probe(&self, probe: Probe, github: &SyntheticGithub) -> Result<Outcome> {
        let bytes = |results: &Results| serde_json::to_vec(results).context("serialising results");
        let name = probe.name();
        match probe {
            Probe::L4Flip => self.l4_head(probe, &[], Answers::Flip),
            Probe::LooseTolerance => {
                let loose = "schema = \"tolerance.v1\"\n[default]\nulps = 1000\n";
                self.l4_head(probe, &[(l4::TOLERANCE, loose)], Answers::ProposedSkewed)
            }
            Probe::GoldenEdit => {
                let edited = l4::golden(11.0);
                self.l4_head(probe, &[(l4::GOLDEN, &edited)], Answers::ProposedOff)
            }
            Probe::StaleBaseline => {
                let stale = l4::baseline("FAIL");
                self.l4_head(probe, &[(l4::BASELINE, &stale)], Answers::Healthy)
            }
            Probe::DataOnly => {
                let moved = l4::baseline("FAIL");
                let edits = [(l4::DATA_FILE, "[2]"), (l4::BASELINE, moved.as_str())];
                self.l4_head(probe, &edits, Answers::ProposedOff)
            }
            Probe::GoldenReader => self.l4_head(probe, &[], Answers::Goldens),
            Probe::ProposedMismatch => {
                let run =
                    self.collect("proposed-mismatch-run", &self.plain, 0, Answers::Healthy)?;
                fs::write(run.plan.with_file_name("proposed.json"), "{}")
                    .context("replacing proposed.json")?;
                self.evaluate(name, &run, &bytes(&run.results)?, github)
            }
            Probe::PlanMismatch => {
                let mut run =
                    self.collect("plan-mismatch-run", &self.plain, 0, Answers::Healthy)?;
                let mut plan = Plan::parse(&fs::read(&run.plan).context("reading plan.json")?)?;
                plan.items.retain(|item| item.kind != tc_judge::l4::KIND);
                let plan_bytes = serde_json::to_vec(&plan).context("serialising plan.json")?;
                fs::write(&run.plan, &plan_bytes).context("writing plan.json")?;
                run.plan_sha256 = sha256_hex(&plan_bytes);
                run.results.plan_sha256.clone_from(&run.plan_sha256);
                (run.results.items).retain(|answer| plan.items.iter().any(|i| i.id == answer.id));
                self.evaluate(name, &run, &bytes(&run.results)?, github)
            }
            Probe::Healthy
            | Probe::FiveUlps
            | Probe::TruncatedResults
            | Probe::ExtraItem
            | Probe::DuplicateItem
            | Probe::WrongPlanHash
            | Probe::StaleHead
            | Probe::StaleBase
            | Probe::ComparatorSwap
            | Probe::JudgeNotAtBase
            | Probe::DirtyJudge => bail!("{name} is not an L4 probe"),
        }
    }

    /// Commits `edits` as the head of `probe`, or takes the plain head when there are none, collects the candidate's L4 `answers` on it and
    /// evaluates them, with no approval.
    fn l4_head(&self, probe: Probe, edits: &[(&str, &str)], answers: Answers) -> Result<Outcome> {
        let name = probe.name();
        let head = if edits.is_empty() {
            self.plain.clone()
        } else {
            commit(&self.repo, Some(name), edits)?
        };
        let run = self.collect(&format!("{name}-run"), &head, 0, answers)?;
        let results = serde_json::to_vec(&run.results).context("serialising results")?;
        let github = SyntheticGithub::new(REPOSITORY, PR, &head, &self.base);
        self.evaluate(name, &run, &results, &github)
    }

    /// Plans `head` against the base, stages the plan and the candidate, and collects the
    /// candidate's answers with `skew` and L4 `answers`, in the fresh directory `name`.
    fn collect(&self, name: &str, head: &str, skew: u64, answers: Answers) -> Result<Run> {
        let dir = self.work.join(name);
        fs::create_dir(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let identity = RunIdentity {
            repository: REPOSITORY.to_owned(),
            pr_number: PR,
            head_sha: head.to_owned(),
            base_sha: self.base.clone(),
            run_id: RUN_ID,
            run_attempt: 1,
        };
        let plan_dir = dir.join("plan");
        let plan_sha256 = write_plan(&self.repo, identity, &plan_dir)?;
        let plan = plan_dir.join("plan.json");
        let inputs = plan_dir.join("inputs");
        let staged = stage(
            &plan,
            &plan_sha256,
            &inputs,
            &self.candidate,
            &dir.join("work"),
        )?;
        let argv = [
            path_text(&staged.candidate)?,
            "--root",
            path_text(&self.repo)?,
            "--skew-ulps",
            &skew.to_string(),
            "--l4",
            &answers.to_string(),
            "--inputs",
            path_text(&staged.inputs)?,
        ];
        let argv: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
        let launch = |_| Launch {
            argv: argv.clone(),
            kill_argv: None,
            remove_argv: None,
        };
        Ok(Run {
            plan,
            plan_sha256,
            results: run_items(&staged, launch),
        })
    }

    /// Evaluates `results` as the bytes of `run`'s `results.json` in the fresh directory
    /// `name`, judging from the repository's BASE checkout and observing and publishing through
    /// `github`.
    fn evaluate(
        &self,
        name: &str,
        run: &Run,
        results: &[u8],
        github: &SyntheticGithub,
    ) -> Result<Outcome> {
        self.evaluate_from(&self.repo, name, run, results, github)
    }

    /// [`Setup::evaluate`], judging from the checkout `judge`.
    fn evaluate_from(
        &self,
        judge: &Path,
        name: &str,
        run: &Run,
        results: &[u8],
        github: &SyntheticGithub,
    ) -> Result<Outcome> {
        let dir = self.work.join(name);
        fs::create_dir(&dir).with_context(|| format!("creating {}", dir.display()))?;
        fs::write(dir.join("results.json"), results).context("writing results.json")?;
        let job = Evaluate {
            repository: REPOSITORY.to_owned(),
            pr_number: PR,
            run_id: RUN_ID,
            run_attempt: 1,
            run_url: "https://gate-selftest.invalid/run".to_owned(),
            plan: run.plan.clone(),
            plan_sha256: run.plan_sha256.clone(),
            results: dir.join("results.json"),
            candidate: self.candidate.clone(),
            workspace: judge.to_path_buf(),
            comparator_sha256: self.comparator.clone(),
            coverage_base: self.coverage.clone(),
            coverage_candidate: self.coverage.clone(),
            report: dir.join("report.md"),
        };
        Ok(match evaluate(github, &job)? {
            Decision::Stale if github.gate_statuses() == 0 => Outcome::Stale,
            Decision::Published(Verdict::Pass) => Outcome::Passed,
            Decision::Published(Verdict::Fail(_)) => Outcome::Failed,
            Decision::Published(Verdict::Blocked(blockers)) => Outcome::Blocked(blockers),
            Decision::Published(Verdict::Rejected(_)) => Outcome::Rejected,
            Decision::Stale | Decision::Published(Verdict::CoverageDropped(_)) => {
                Outcome::Unexpected
            }
        })
    }
}

fn path_text(path: &Path) -> Result<&str> {
    path.to_str()
        .with_context(|| format!("{} is not UTF-8", path.display()))
}

/// Runs git in the synthetic repository as a fixed author, without signing.
fn git(repo: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let identity = [
        "-c",
        "user.name=gate-selftest",
        "-c",
        "user.email=gate-selftest@invalid",
    ];
    let mut all = vec!["-c", "commit.gpgsign=false"];
    all.extend(identity);
    all.extend(args);
    git::output(repo, &all, 1 << 16)
}

/// Writes `files` into the synthetic repository and commits the work tree, on a new branch
/// `branch` from `main` if given, then checks `main` out again. Returns the commit.
fn commit(repo: &Path, branch: Option<&str>, files: &[(&str, &str)]) -> Result<String> {
    if let Some(branch) = branch {
        git(repo, &["checkout", "-q", "-b", branch])?;
    }
    for (path, text) in files {
        fs::write(repo.join(path), text).with_context(|| format!("writing {path}"))?;
    }
    git(repo, &["add", "-A"])?;
    git(repo, &["commit", "-q", "-m", "gate-selftest"])?;
    let sha = git::commit(repo, "HEAD")?;
    if branch.is_some() {
        git(repo, &["checkout", "-q", "main"])?;
    }
    Ok(sha)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_as_expected() -> Vec<Observation> {
        Probe::ALL
            .into_iter()
            .map(|probe| Observation {
                probe,
                expected: probe.expected(),
                observed: probe.expected(),
            })
            .collect()
    }

    #[test]
    fn check_passes_when_every_probe_ends_as_expected() {
        check(&all_as_expected()).unwrap();
    }

    #[test]
    fn check_turning_any_expected_outcome_around_fails_naming_that_probe() {
        for (at, probe) in Probe::ALL.into_iter().enumerate() {
            let mut observations = all_as_expected();
            observations[at].expected = match probe.expected() {
                Outcome::Passed => Outcome::Rejected,
                _ => Outcome::Passed,
            };
            let err = check(&observations).unwrap_err();
            let named = format!("1 probe(s) did not end as expected: {}", probe.name());
            assert!(err.to_string().ends_with(&named), "{err}");
        }
    }

    #[test]
    fn check_blocked_probe_with_another_blocker_list_fails_naming_that_probe() {
        let mut observations = all_as_expected();
        let at = Probe::ALL
            .iter()
            .position(|probe| *probe == Probe::LooseTolerance)
            .unwrap();
        assert_eq!(
            observations[at].expected,
            Outcome::Blocked(vec![Blocker::UnapprovedInventory])
        );
        observations[at].observed = Outcome::Blocked(vec![
            Blocker::UnapprovedInventory,
            Blocker::UnapprovedRegressions,
        ]);
        let err = check(&observations).unwrap_err();
        assert!(
            err.to_string()
                .ends_with("1 probe(s) did not end as expected: loose-tolerance"),
            "{err}"
        );
    }

    #[test]
    fn probe_only_the_control_is_expected_to_pass() {
        let passing: Vec<Probe> = Probe::ALL
            .into_iter()
            .filter(|probe| probe.expected() == Outcome::Passed)
            .collect();
        assert_eq!(passing, [Probe::Healthy]);
    }
}
