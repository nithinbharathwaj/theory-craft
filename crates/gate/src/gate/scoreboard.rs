//! The nightly scoreboard (docs/design/crosscheck.md §9.8, §14.6, ADR-0003 §10).
//!
//! `score` runs in a job with no write access: it scores the candidate built from the checked-out
//! commit over that commit's L4 fixtures, in the sandbox, and writes `score.json`. `append` runs
//! in the BASE-code job that may write: it checks that `score.json` is one `score.v1` line of the
//! commit it is told, then appends it to `history.jsonl` on the `scoreboard` branch.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use tc_judge::driver::kinds::Kinds;
use tc_judge::driver::plan::{PlanItem, RunName};
use tc_judge::driver::results::ItemResult;
use tc_judge::driver::sandbox::{SANDBOX_IMAGE, Sandbox};
use tc_judge::inventory::{Sha256, select};
use tc_judge::score::Score;

use super::collect::{answers, make_world_readable, pull, stage_candidate};
use super::evaluate::running_sha256;
use super::github::{Api, GhCli, Lookup};
use super::plan::{l4_items, stage_run};
use super::ratchet::run_records;
use super::side::Side;
use super::{base64, read_file_capped};
use crate::flags::Flags;
use crate::git;

/// The branch that holds the history.
pub const BRANCH: &str = "scoreboard";

/// The file on [`BRANCH`] that `append` extends.
pub const HISTORY: &str = "history.jsonl";

/// The largest `score.json` accepted.
const SCORE_CAP: u64 = 64 << 10;

/// Parses the flags of `score`, scores the commit checked out at `root` and writes `score.json`.
pub fn run_score(root: &Path, args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, &["candidate", "work", "out"])?;
    ensure!(git::is_clean(root)?, "the checkout is not clean");
    let commit = git::commit(root, "HEAD")?;
    let work = flags.path("work")?;
    let candidate = flags.path("candidate")?;
    let line = score(root, &commit, &work, |inputs, items| {
        let (staged, _) = stage_candidate(&candidate, &work)?;
        let sandbox = Sandbox::new(SANDBOX_IMAGE, &staged, inputs, "tc-score")?;
        pull(SANDBOX_IMAGE)?;
        Ok(answers(items, |spawn| sandbox.launch(spawn)))
    })?;
    fs::write(flags.path("out")?, line).context("writing score.json")
}

/// The `score.json` line of `commit` in the checkout `root`: the answers of `answer` to the
/// commit's L4 fixtures, staged under the fresh directory `work`, scored with the commit's
/// goldens and policy by this comparator build.
fn score(
    root: &Path,
    commit: &str,
    work: &Path,
    answer: impl FnOnce(&Path, &[PlanItem]) -> Result<Vec<ItemResult>>,
) -> Result<String> {
    let (side, data) = Side::read(root, commit).context("reading the commit")?;
    let selection = select(&Kinds::builtin()?, &side.run_inputs(), &side.run_inputs());
    let planned = l4_items(&selection);
    fs::create_dir(work).with_context(|| format!("creating {}", work.display()))?;
    let inputs = work.join("in");
    fs::create_dir(&inputs).context("creating the inputs directory")?;
    stage_run(&inputs, RunName::Regression, &side, &data, &planned)?;
    make_world_readable(&inputs)?;
    let items: Vec<PlanItem> = planned.iter().map(|(item, _)| item.clone()).collect();
    let answers = answer(&inputs, &items)?;
    let planned: Vec<_> = planned.iter().collect();
    let records = run_records(&side, &answers, &planned)?;
    let comparator: Sha256 = running_sha256()?.parse()?;
    Ok(Score::new(commit, comparator, &records)?.to_json())
}

/// Parses the flags of `append` and appends the checked `score.json` through the GitHub API.
pub fn run_append(args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, &["score", "repository", "commit"])?;
    let line = read_file_capped(&flags.path("score")?, SCORE_CAP)?;
    let git_ref = std::env::var("GITHUB_REF").unwrap_or_default();
    let target = Target {
        repository: flags.get("repository")?,
        commit: flags.get("commit")?,
        git_ref: &git_ref,
    };
    append(&GhCli, &target, &line)
}

/// Where a score goes: the repository, and the commit and ref of the workflow run.
#[derive(Debug, Clone, Copy)]
struct Target<'a> {
    repository: &'a str,
    commit: &'a str,
    git_ref: &'a str,
}

/// The only ref whose runs may append: `main`.
const MAIN: &str = "refs/heads/main";

#[derive(Deserialize)]
struct Contents {
    sha: String,
    encoding: String,
    content: String,
}

/// A git object the API created, by its sha.
#[derive(Deserialize)]
struct Created {
    sha: String,
}

/// Where the history stands on the target's repository.
enum Found {
    /// The file exists, with this blob sha.
    File(String),
    /// The branch exists without the file.
    Branch,
    /// The branch does not exist.
    Nothing,
}

/// Appends the score in `line` to [`HISTORY`] on [`BRANCH`] of the target's repository, as
/// [`Score::to_json`] writes it, once it is checked to be one `score.v1` line of the target's
/// commit that the history does not hold yet, from a run on [`MAIN`]. A missing branch is created
/// as an orphan commit holding only the history.
fn append(api: &impl Api, target: &Target<'_>, line: &[u8]) -> Result<()> {
    let Target {
        repository,
        commit,
        git_ref,
    } = *target;
    ensure!(
        git_ref == MAIN,
        "the scoreboard takes scores of {MAIN} only"
    );
    let text = std::str::from_utf8(line).context("score.json is not UTF-8")?;
    let body = text
        .strip_suffix('\n')
        .context("score.json does not end its line")?;
    ensure!(!body.contains('\n'), "score.json holds more than one line");
    let score = Score::parse(body).context("score.json")?;
    ensure!(score.commit() == commit, "score.json scores another commit");
    let path = format!("repos/{repository}/contents/{HISTORY}");
    let (mut history, found) = match api.lookup(&format!("{path}?ref={BRANCH}"))? {
        Lookup::Found(bytes) => {
            let file: Contents = serde_json::from_slice(&bytes).context("the history file")?;
            ensure!(
                file.encoding == "base64",
                "the history file is too large to read"
            );
            (base64::decode(&file.content)?, Found::File(file.sha))
        }
        Lookup::Missing => {
            match api.lookup(&format!("repos/{repository}/git/ref/heads/{BRANCH}"))? {
                Lookup::Found(_) => (Vec::new(), Found::Branch),
                Lookup::Missing => (Vec::new(), Found::Nothing),
                Lookup::Forbidden => bail!("the {BRANCH} branch is forbidden"),
            }
        }
        Lookup::Forbidden => bail!("the history file is forbidden"),
    };
    ensure!(
        history.is_empty() || history.ends_with(b"\n"),
        "the history does not end its last line"
    );
    for old in history.split(|b| *b == b'\n').filter(|old| !old.is_empty()) {
        let old: serde_json::Value =
            serde_json::from_slice(old).context("a history line that is not JSON")?;
        ensure!(
            old["commit"] != commit,
            "the history already scores {commit}"
        );
    }
    history.extend_from_slice(score.to_json().as_bytes());
    let message = format!("scoreboard: {commit}");
    let mut put = serde_json::json!({
        "message": message,
        "content": base64::encode(&history),
        "branch": BRANCH,
    });
    match found {
        Found::File(sha) => put["sha"] = sha.into(),
        Found::Branch => {}
        Found::Nothing => return create_branch(api, repository, &message, &history),
    }
    api.put(&path, &put)
}

/// Creates [`BRANCH`] in `repository` at a new parentless commit whose tree holds only
/// [`HISTORY`] with the content `history`.
fn create_branch(api: &impl Api, repository: &str, message: &str, history: &[u8]) -> Result<()> {
    let history = std::str::from_utf8(history).context("the history is not UTF-8")?;
    let git = format!("repos/{repository}/git");
    let tree = serde_json::json!({
        "tree": [{ "path": HISTORY, "mode": "100644", "type": "blob", "content": history }],
    });
    let tree = created(api, &format!("{git}/trees"), &tree).context("creating the tree")?;
    let commit = serde_json::json!({ "message": message, "tree": tree, "parents": [] });
    let commit = created(api, &format!("{git}/commits"), &commit).context("creating the commit")?;
    let branch = serde_json::json!({ "ref": format!("refs/heads/{BRANCH}"), "sha": commit });
    api.create(&format!("{git}/refs"), &branch)
        .map(drop)
        .with_context(|| format!("creating the {BRANCH} branch"))
}

/// The sha of the git object that `POST <path>` with `body` creates.
fn created(api: &impl Api, path: &str, body: &serde_json::Value) -> Result<String> {
    let response = api.create(path, body)?;
    let created: Created = serde_json::from_slice(&response)
        .with_context(|| format!("the response of POST {path}"))?;
    Ok(created.sha)
}

#[cfg(test)]
mod tests;
