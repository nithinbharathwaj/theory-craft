//! `tc-gate live-report`: the BASE-code job of the `crosscheck-live` workflow
//! (docs/design/crosscheck.md §11, §14.6). It reads `live.json`, which the credential-free `live`
//! job wrote, as untrusted data: the report must name this run's commit, the pin and exactly the
//! active L4 fixtures that commit holds. Unless every fixture matched, it files the drift issue,
//! or comments on the open one, and fails.

use std::io;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use tc_judge::live::{LiveReport, Pin, Verdict};

use super::github::{Api, GhCli, WORKFLOW_ACCOUNT};
use super::read_file_capped;
use super::side::{FIXTURES, PIN, active_fixtures};
use crate::flags::Flags;
use crate::git;

/// The title of the drift issue; an open issue with it, opened by the workflow, is commented on.
pub const ISSUE_TITLE: &str = "crosscheck-live: live PoB differs from the goldens";

/// The largest `live.json` read.
const REPORT_CAP: u64 = 1 << 20;

/// The only ref whose runs may file the issue: `main`.
const MAIN: &str = "refs/heads/main";

/// What a run's report says.
#[derive(Debug, PartialEq, Eq)]
enum Finding {
    /// Every fixture matched.
    Clean,
    /// The report is valid and some fixture did not match.
    Drift(LiveReport),
    /// The `live` job left no report.
    Missing,
    /// The report is not one of this run.
    Rejected,
}

/// Parses the flags of `live-report`, judges the report and files what it finds.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, &["report", "repository", "commit", "run-url"])?;
    let git_ref = std::env::var("GITHUB_REF").unwrap_or_default();
    let target = Target {
        repository: flags.get("repository")?,
        commit: flags.get("commit")?,
        git_ref: &git_ref,
        run_url: flags.get("run-url")?,
    };
    live_report(&GhCli, root, &target, &flags.path("report")?)
}

/// The run a report comes from: the repository, the commit and ref of the workflow run, and the
/// run's URL.
#[derive(Debug, Clone, Copy)]
struct Target<'a> {
    repository: &'a str,
    commit: &'a str,
    git_ref: &'a str,
    run_url: &'a str,
}

/// Judges the report at `path` from a run on [`MAIN`] whose clean checkout of the target commit is
/// at `root`, files what it finds, and fails unless every fixture matched.
fn live_report(api: &impl Api, root: &Path, target: &Target<'_>, path: &Path) -> Result<()> {
    ensure!(
        target.git_ref == MAIN,
        "live reports of {MAIN} only are filed"
    );
    ensure!(
        git::commit(root, "HEAD")? == target.commit && git::is_clean(root)?,
        "the checkout is not a clean checkout of the run's commit"
    );
    let finding = judge(root, target.commit, path)?;
    file(api, target, &finding)?;
    ensure!(
        finding == Finding::Clean,
        "live mode did not match the goldens"
    );
    Ok(())
}

#[derive(Deserialize)]
struct Lock {
    commit: String,
    image: String,
}

/// Judges the report at `path` against the commit `commit` of the repository at `root`.
fn judge(root: &Path, commit: &str, path: &Path) -> Result<Finding> {
    let bytes = match read_file_capped(path, REPORT_CAP) {
        Ok(bytes) => bytes,
        Err(err) if is_missing(&err) => return Ok(Finding::Missing),
        Err(err) => return Err(err),
    };
    let files = git::read_tree(root, commit, &[FIXTURES, PIN], |_| true, 1 << 20, 2 << 20)?;
    let lock = files.get(PIN).context("the commit has no pin")?;
    let lock: Lock = toml::from_slice(lock).context("parsing the pin")?;
    let digest = lock.image.rsplit_once('@').map_or("", |(_, digest)| digest);
    let pin = Pin {
        commit: lock.commit,
        image: digest.to_owned(),
    };
    let mut fixtures = active_fixtures(&files)?;
    fixtures.sort_unstable();
    fixtures.dedup();
    let report = match std::str::from_utf8(&bytes)
        .context("live.json is not UTF-8")
        .and_then(|text| LiveReport::parse(text).context("live.json"))
    {
        Ok(report) => report,
        Err(err) => {
            eprintln!("rejected: {err:#}");
            return Ok(Finding::Rejected);
        }
    };
    let ids: Vec<&str> = report.fixtures.iter().map(|f| f.id.as_str()).collect();
    if report.commit != commit || report.pob != pin || ids != fixtures {
        eprintln!("rejected: the report names another commit, pin or fixture set");
        return Ok(Finding::Rejected);
    }
    Ok(if report.differing().next().is_none() {
        Finding::Clean
    } else {
        Finding::Drift(report)
    })
}

fn is_missing(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause
            .downcast_ref::<io::Error>()
            .is_some_and(|err| err.kind() == io::ErrorKind::NotFound)
    })
}

/// The issue text for `finding`, from validated values only.
fn body(commit: &str, run_url: &str, finding: &Finding) -> Option<String> {
    let head = format!("Live mode at `{commit}` ({run_url})");
    let text = match finding {
        Finding::Clean => return None,
        Finding::Missing => format!("{head} left no report."),
        Finding::Rejected => format!("{head} left a report this run does not accept."),
        Finding::Drift(report) => {
            let mut text = format!("{head} does not match the goldens:\n");
            for fixture in report.differing() {
                let verdict = match &fixture.verdict {
                    Verdict::Drift(files) => {
                        let names: Vec<&str> = files.iter().map(|file| file.name()).collect();
                        format!("differs in {}", names.join(", "))
                    }
                    Verdict::Refused => "refused by the oracle".to_owned(),
                    Verdict::Failed => "failed on every container".to_owned(),
                    Verdict::Match => continue,
                };
                text += &format!("\n- `{}`: {verdict}", fixture.id);
            }
            text
        }
    };
    Some(text)
}

#[derive(Deserialize)]
struct Issue {
    number: u64,
    title: String,
    user: User,
    #[serde(default)]
    pull_request: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct User {
    login: String,
}

/// Comments `finding` on the open drift issue, or opens it; a clean run files nothing.
fn file(api: &impl Api, target: &Target<'_>, finding: &Finding) -> Result<()> {
    let Target {
        repository,
        commit,
        run_url,
        ..
    } = *target;
    let Some(body) = body(commit, run_url, finding) else {
        return Ok(());
    };
    let open = api.get(&format!(
        "repos/{repository}/issues?state=open&creator=github-actions%5Bbot%5D&per_page=100"
    ))?;
    let open: Vec<Issue> = serde_json::from_slice(&open).context("the open issues")?;
    let existing = open.iter().find(|issue| {
        issue.title == ISSUE_TITLE
            && issue.user.login == WORKFLOW_ACCOUNT
            && issue.pull_request.is_none()
    });
    match existing {
        Some(issue) => api.post(
            &format!("repos/{repository}/issues/{}/comments", issue.number),
            &[("body", &body)],
        ),
        None => api.post(
            &format!("repos/{repository}/issues"),
            &[("title", ISSUE_TITLE), ("body", &body)],
        ),
    }
}

#[cfg(test)]
mod tests;
