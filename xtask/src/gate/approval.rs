//! Approvals bound to commits (docs/design/crosscheck.md §14.3).
//!
//! `cargo xtask gate approve` turns a maintainer's `/crosscheck approve …` comment into a commit
//! status on the PR's exact head SHA; [`read`] gives the guard and `evaluate` the approvals that
//! hold for a head. A status only points at the comment that made it: reading re-checks that the
//! comment was never edited, approves exactly this head and scope, matches the status, and that
//! its author is still a maintainer, so a status set by any other means approves nothing.

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tc_crosscheck::baseline::Approvals;
use tc_crosscheck::inventory::Sha256;

use super::github::{Api, GhCli, Lookup, User, WORKFLOW_ACCOUNT, get_json, pull_shas};
use crate::flags::Flags;

/// The status context of an inventory approval.
pub const INVENTORY_CONTEXT: &str = "crosscheck/approval-inventory";
/// The status context of a regression approval.
pub const REGRESSION_CONTEXT: &str = "crosscheck/approval-regression";

/// The repository roles that may approve.
const MAINTAINER_ROLES: &[&str] = &["admin", "maintain"];

/// The words every approval command starts with.
const COMMAND: [&str; 2] = ["/crosscheck", "approve"];

/// Statuses listed per page, and the most pages searched for the approval statuses.
const STATUSES_PER_PAGE: usize = 100;
const MAX_STATUS_PAGES: usize = 10;

/// What an approval covers. The two never cover each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Inventory,
    /// Regressions with exactly this regression-set hash.
    Regression(Sha256),
}

impl Scope {
    fn context(self) -> &'static str {
        match self {
            Self::Inventory => INVENTORY_CONTEXT,
            Self::Regression(_) => REGRESSION_CONTEXT,
        }
    }
}

/// A parsed `/crosscheck approve inventory <head-sha>` or
/// `/crosscheck approve regression <head-sha> <set-hash>`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Command {
    head: String,
    scope: Scope,
}

impl Command {
    /// `None` when `body` is not an approval command at all; an error when it starts like one
    /// but is not exactly one line of either form. Errors never quote the comment.
    fn parse(body: &str) -> Option<Result<Self>> {
        let text = body.trim();
        let mut words = text.split_ascii_whitespace();
        if words.by_ref().take(2).ne(COMMAND) {
            return None;
        }
        let words: Vec<&str> = words.collect();
        let command = match words[..] {
            _ if text.contains('\n') => None,
            ["inventory", head] if is_commit_sha(head) => Some((head, Some(Scope::Inventory))),
            ["regression", head, hash] if is_commit_sha(head) => {
                Some((head, hash.parse().ok().map(Scope::Regression)))
            }
            _ => None,
        };
        Some(match command {
            Some((head, Some(scope))) => Ok(Self {
                head: head.to_owned(),
                scope,
            }),
            _ => Err(anyhow::anyhow!(
                "an approval is one line: `/crosscheck approve inventory <head-sha>` or \
                 `/crosscheck approve regression <head-sha> <set-hash>`, with a 40-hex SHA and \
                 a 64-hex hash"
            )),
        })
    }
}

/// What `approve` did with a comment.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The comment is not an approval command.
    NotACommand,
    /// The commenter is not a maintainer; nothing was set.
    NotMaintainer,
    /// The approval status was set on the PR's head.
    Approved,
}

#[derive(Deserialize)]
struct Comment {
    body: Option<String>,
    user: Option<User>,
    issue_url: String,
    html_url: String,
    node_id: String,
}

impl Comment {
    fn author(&self) -> &str {
        self.user.as_ref().map_or("", |user| user.login.as_str())
    }

    fn is_on(&self, repository: &str, pr_number: u64) -> bool {
        self.issue_url
            .ends_with(&format!("/repos/{repository}/issues/{pr_number}"))
    }
}

fn comment_path(repository: &str, id: u64) -> String {
    format!("repos/{repository}/issues/comments/{id}")
}

/// The response to `GET path` as `T`, or why there is none.
fn lookup_json<T: DeserializeOwned>(api: &impl Api, path: &str) -> Result<Lookup<T>> {
    Ok(match api.lookup(path)? {
        Lookup::Found(body) => Lookup::Found(
            serde_json::from_slice(&body)
                .with_context(|| format!("parsing the response of GET {path}"))?,
        ),
        Lookup::Forbidden => Lookup::Forbidden,
        Lookup::Missing => Lookup::Missing,
    })
}

/// Asks for the comment's last edit by its node id. A reaction does not count as an edit.
const LAST_EDIT_QUERY: &str =
    "query($id: ID!) { node(id: $id) { __typename ... on IssueComment { lastEditedAt } } }";

#[derive(Deserialize)]
struct EditResponse {
    data: Option<EditData>,
}

#[derive(Deserialize)]
struct EditData {
    node: Option<EditNode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditNode {
    #[serde(rename = "__typename")]
    typename: String,
    last_edited_at: Option<String>,
}

/// Whether anyone edited `comment` after posting it, which voids it as an approval; `None` if
/// GraphQL does not resolve it to an issue comment.
fn edited(api: &impl Api, comment: &Comment) -> Result<Option<bool>> {
    let body = api.graphql(LAST_EDIT_QUERY, &[("id", &comment.node_id)])?;
    let response: EditResponse =
        serde_json::from_slice(&body).context("parsing the comment's last edit")?;
    Ok(response
        .data
        .and_then(|data| data.node)
        .filter(|node| node.typename == "IssueComment")
        .map(|node| node.last_edited_at.is_some()))
}

#[derive(Deserialize)]
struct Permission {
    role_name: String,
}

/// Whether `login` holds the `maintain` or `admin` role now, or why its role cannot be read.
fn maintainer(api: &impl Api, repository: &str, login: &str) -> Result<Lookup<bool>> {
    if !is_login(login) {
        return Ok(Lookup::Found(false));
    }
    let path = format!("repos/{repository}/collaborators/{login}/permission");
    let permission: Lookup<Permission> = lookup_json(api, &path)?;
    Ok(match permission {
        Lookup::Found(p) => Lookup::Found(MAINTAINER_ROLES.contains(&p.role_name.as_str())),
        Lookup::Forbidden => Lookup::Forbidden,
        Lookup::Missing => Lookup::Missing,
    })
}

/// `cargo xtask gate approve --repository <owner/name> --pr <n> --comment-id <id>`.
pub fn run(args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, &["repository", "pr", "comment-id"])?;
    let outcome = approve(
        &GhCli,
        flags.get("repository")?,
        flags.parse_value("pr")?,
        flags.parse_value("comment-id")?,
    )?;
    let said = match outcome {
        Outcome::NotACommand => "the comment is not an approval command",
        Outcome::NotMaintainer => "the commenter is not a maintainer; ignored",
        Outcome::Approved => "approval set on the PR's head",
    };
    println!("approve: {said}");
    Ok(())
}

/// Reads comment `comment_id` on PR `pr_number` and, if it is an approval command by a
/// maintainer naming the PR's current head, sets the approval status on that head. The status
/// links to the comment and records the base SHA now and, for regressions, the set hash.
///
/// A malformed or edited command from a maintainer, or one naming another SHA, is an error.
pub fn approve(
    api: &impl Api,
    repository: &str,
    pr_number: u64,
    comment_id: u64,
) -> Result<Outcome> {
    let comment: Comment = get_json(api, &comment_path(repository, comment_id))?;
    ensure!(
        comment.is_on(repository, pr_number),
        "comment {comment_id} is not on PR {pr_number}"
    );
    let Some(command) = Command::parse(comment.body.as_deref().unwrap_or_default()) else {
        return Ok(Outcome::NotACommand);
    };
    match maintainer(api, repository, comment.author())? {
        Lookup::Found(true) => {}
        Lookup::Found(false) | Lookup::Missing => return Ok(Outcome::NotMaintainer),
        Lookup::Forbidden => {
            bail!("reading the commenter's role was refused (HTTP 403, possibly a rate limit)")
        }
    }
    match edited(api, &comment)? {
        Some(false) => {}
        Some(true) => bail!("comment {comment_id} was edited; post the approval as a new comment"),
        None => bail!("comment {comment_id} does not resolve to an issue comment"),
    }
    let command = command?;
    let (head, base) = pull_shas(api, repository, pr_number)?;
    ensure!(
        command.head == head,
        "the approval names {}, but the PR's head is {head}; approve the current head",
        command.head
    );
    let description = description(&base, command.scope);
    api.post(
        &format!("repos/{repository}/statuses/{head}"),
        &[
            ("state", "success"),
            ("context", command.scope.context()),
            ("description", &description),
            ("target_url", &comment.html_url),
        ],
    )?;
    Ok(Outcome::Approved)
}

/// The status description of an approval of `scope` given while the base was at `base`.
fn description(base: &str, scope: Scope) -> String {
    match scope {
        Scope::Inventory => format!("base {base}"),
        Scope::Regression(hash) => format!("base {base}, set {hash}"),
    }
}

/// Whether `text` is exactly the [`description`] of `scope` at some base SHA.
fn describes(text: &str, scope: Scope) -> bool {
    text.strip_prefix("base ")
        .and_then(|rest| rest.get(..40))
        .is_some_and(|base| is_commit_sha(base) && description(base, scope) == text)
}

#[derive(Deserialize)]
struct Status {
    context: String,
    state: String,
    description: Option<String>,
    target_url: Option<String>,
    creator: Option<User>,
}

/// The approvals that hold for exactly `head` on PR `pr_number`: for each approval context, the
/// newest status counts if the workflow account set it as `success`, linking to an unedited
/// comment on this PR by a current maintainer whose command names `head` and that context, and
/// with the description that command gets. A comment or role that cannot be read (403 or 404)
/// approves nothing; other API failures are errors. The base an
/// approval recorded does not matter; a regression approval holds only for its set hash, which
/// [`tc_crosscheck::baseline::Ratchet::blockers`] compares.
pub fn read(api: &impl Api, repository: &str, pr_number: u64, head: &str) -> Result<Approvals> {
    ensure!(is_commit_sha(head), "the head is not a 40-hex SHA");
    let mut approvals = Approvals::default();
    for status in newest(api, repository, head)? {
        match verify(api, repository, pr_number, head, &status)? {
            Ok(Scope::Inventory) => approvals.inventory = true,
            Ok(Scope::Regression(hash)) => approvals.regression = Some(hash),
            Err(why) => println!("approval: ignoring {}: {why}", status.context),
        }
    }
    Ok(approvals)
}

/// The newest status of each approval context on `head`. GitHub lists statuses newest first.
fn newest(api: &impl Api, repository: &str, head: &str) -> Result<Vec<Status>> {
    let mut found: Vec<Status> = Vec::new();
    for page in 1..=MAX_STATUS_PAGES {
        let path = format!(
            "repos/{repository}/commits/{head}/statuses?per_page={STATUSES_PER_PAGE}&page={page}"
        );
        let statuses: Vec<Status> = get_json(api, &path)?;
        let full = statuses.len() == STATUSES_PER_PAGE;
        for status in statuses {
            let approval =
                [INVENTORY_CONTEXT, REGRESSION_CONTEXT].contains(&status.context.as_str());
            if approval && found.iter().all(|seen| seen.context != status.context) {
                found.push(status);
            }
        }
        if !full || found.len() == 2 {
            return Ok(found);
        }
    }
    bail!("more than {MAX_STATUS_PAGES} pages of statuses on {head}")
}

/// The scope `status` approves for `head`, or why it approves nothing.
fn verify(
    api: &impl Api,
    repository: &str,
    pr_number: u64,
    head: &str,
    status: &Status,
) -> Result<Result<Scope, &'static str>> {
    let creator = status.creator.as_ref().map(|user| user.login.as_str());
    if status.state != "success" || creator != Some(WORKFLOW_ACCOUNT) {
        return Ok(Err("not a success set by the approval workflow"));
    }
    let Some(id) = status.target_url.as_deref().and_then(comment_id) else {
        return Ok(Err("it links to no comment"));
    };
    let Some(comment) = lookup_json::<Comment>(api, &comment_path(repository, id))?.found() else {
        return Ok(Err("its comment cannot be read"));
    };
    if status.target_url.as_deref() != Some(comment.html_url.as_str()) {
        return Ok(Err("it links to the comment by another URL"));
    }
    if !comment.is_on(repository, pr_number) {
        return Ok(Err("its comment is on another issue"));
    }
    match edited(api, &comment)? {
        Some(false) => {}
        Some(true) => return Ok(Err("its comment was edited")),
        None => return Ok(Err("its comment cannot be read")),
    }
    let Some(Ok(command)) = Command::parse(comment.body.as_deref().unwrap_or_default()) else {
        return Ok(Err("its comment is not an approval command"));
    };
    if command.head != head {
        return Ok(Err("its comment approves another SHA"));
    }
    if command.scope.context() != status.context {
        return Ok(Err("its comment approves another scope"));
    }
    if !status
        .description
        .as_deref()
        .is_some_and(|text| describes(text, command.scope))
    {
        return Ok(Err("its description does not match its comment"));
    }
    if maintainer(api, repository, comment.author())? != Lookup::Found(true) {
        return Ok(Err("its commenter is not a maintainer"));
    }
    Ok(Ok(command.scope))
}

/// The comment id at the end of a comment's `html_url`, `…#issuecomment-<id>`.
fn comment_id(url: &str) -> Option<u64> {
    let (_, id) = url.rsplit_once("#issuecomment-")?;
    id.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| id.parse().ok())
        .flatten()
}

fn is_commit_sha(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A GitHub user login, safe in an API path: 1 to 39 ASCII letters, digits and inner hyphens.
fn is_login(login: &str) -> bool {
    (1..=39).contains(&login.len())
        && !login.starts_with('-')
        && !login.ends_with('-')
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

#[cfg(test)]
pub(crate) mod tests;
