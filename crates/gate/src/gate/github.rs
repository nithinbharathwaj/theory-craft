//! The GitHub REST calls `evaluate` makes: re-querying the PR's head and base, publishing the
//! `crosscheck/gate` commit status and the sticky report comment. The real client shells out to
//! `gh api` with argv.

use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tc_judge::driver::excerpt;
use tc_judge::driver::identity::Observed;

use crate::process::{output_capped, stdout_capped, stdout_capped_with_input};

/// The largest API response accepted.
pub const RESPONSE_CAP: u64 = 4 << 20;

/// The commit status context the gate publishes.
pub const STATUS_CONTEXT: &str = "crosscheck/gate";

/// The first line of the gate's sticky comment, which is how the next run finds it.
pub const COMMENT_MARKER: &str = "<!-- crosscheck/gate -->";

/// The account the workflow token comments and sets statuses as; only its comments are ever
/// edited.
pub(super) const WORKFLOW_ACCOUNT: &str = "github-actions[bot]";

/// The longest report posted whole; GitHub caps a comment at 65,536 characters.
const COMMENT_REPORT_CAP: usize = 60_000;

/// Comments listed per page, and the most pages searched for the sticky comment.
const COMMENTS_PER_PAGE: usize = 100;
const MAX_COMMENT_PAGES: usize = 30;

/// The answer to a GET that the API may refuse or not find.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup<T> {
    /// A 2xx response.
    Found(T),
    /// A 403 response: no access, or a rate limit.
    Forbidden,
    /// A 404 response.
    Missing,
}

impl<T> Lookup<T> {
    /// The found value, if any.
    pub fn found(self) -> Option<T> {
        match self {
            Self::Found(value) => Some(value),
            Self::Forbidden | Self::Missing => None,
        }
    }
}

/// The GitHub API, as the gate jobs use it.
pub trait Api {
    /// `GET <path>`, returning the response body.
    fn get(&self, path: &str) -> Result<Vec<u8>>;
    /// `GET <path>`, telling a 403 or 404 response apart from a body; other failures are errors.
    fn lookup(&self, path: &str) -> Result<Lookup<Vec<u8>>>;
    /// A GraphQL `query` with string `variables`, returning the response body.
    fn graphql(&self, query: &str, variables: &[(&str, &str)]) -> Result<Vec<u8>>;
    /// `POST <path>` with string `fields`.
    fn post(&self, path: &str, fields: &[(&str, &str)]) -> Result<()>;
    /// `PATCH <path>` with string `fields`.
    fn patch(&self, path: &str, fields: &[(&str, &str)]) -> Result<()>;
    /// `PUT <path>` with the JSON `body`.
    fn put(&self, path: &str, body: &serde_json::Value) -> Result<()>;
    /// `POST <path>` with the JSON `body`, returning the response body.
    fn create(&self, path: &str, body: &serde_json::Value) -> Result<Vec<u8>>;
}

/// The API through the `gh` command line, authenticated by its `GH_TOKEN`.
#[derive(Debug)]
pub struct GhCli;

impl Api for GhCli {
    fn get(&self, path: &str) -> Result<Vec<u8>> {
        gh(&["api", "--method", "GET", path])
    }

    fn lookup(&self, path: &str) -> Result<Lookup<Vec<u8>>> {
        let mut command = Command::new("gh");
        let args = ["api", "--method", "GET", "--include", path];
        command.args(args).stderr(Stdio::inherit());
        let what = format!("gh api {path}");
        let (status, out) = output_capped(&mut command, &what, RESPONSE_CAP)?;
        match split_response(&out)? {
            (403, _) => Ok(Lookup::Forbidden),
            (404, _) => Ok(Lookup::Missing),
            (200..=299, body) if status.success() => Ok(Lookup::Found(body.to_vec())),
            (code, _) => bail!("{what}: HTTP {code}"),
        }
    }

    fn graphql(&self, query: &str, variables: &[(&str, &str)]) -> Result<Vec<u8>> {
        let mut fields = vec![format!("query={query}")];
        fields.extend(variables.iter().map(|(k, v)| format!("{k}={v}")));
        let mut args = vec!["api", "graphql"];
        for field in &fields {
            args.extend(["--raw-field", field]);
        }
        gh(&args)
    }

    fn post(&self, path: &str, fields: &[(&str, &str)]) -> Result<()> {
        send("POST", path, fields)
    }

    fn patch(&self, path: &str, fields: &[(&str, &str)]) -> Result<()> {
        send("PATCH", path, fields)
    }

    fn put(&self, path: &str, body: &serde_json::Value) -> Result<()> {
        send_json("PUT", path, body).map(drop)
    }

    fn create(&self, path: &str, body: &serde_json::Value) -> Result<Vec<u8>> {
        send_json("POST", path, body)
    }
}

/// `gh api --method <method> <path>` with the JSON `body` on stdin, returning the response body.
fn send_json(method: &str, path: &str, body: &serde_json::Value) -> Result<Vec<u8>> {
    let body = serde_json::to_vec(body).context("serialising the request body")?;
    let mut command = Command::new("gh");
    let args = ["api", "--method", method, path, "--input", "-"];
    command.args(args).stderr(Stdio::inherit());
    let what = format!("gh api {path}");
    stdout_capped_with_input(&mut command, &body, &what, RESPONSE_CAP)
}

/// `gh api --method <method> <path>` with each field as a `--raw-field`.
fn send(method: &str, path: &str, fields: &[(&str, &str)]) -> Result<()> {
    let fields: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let mut args = vec!["api", "--method", method, path];
    for field in &fields {
        args.extend(["--raw-field", field]);
    }
    gh(&args).map(drop)
}

/// The HTTP status code and body of a `gh api --include` output. Output without a status line,
/// such as after a transport failure, is an error.
fn split_response(out: &[u8]) -> Result<(u16, &[u8])> {
    let end = [&b"\r\n\r\n"[..], b"\n\n"]
        .iter()
        .filter_map(|blank| {
            out.windows(blank.len())
                .position(|w| w == *blank)
                .map(|at| (at, at + blank.len()))
        })
        .min();
    let (head, body) = match end {
        Some((at, from)) => (&out[..at], &out[from..]),
        None => (out, &out[out.len()..]),
    };
    let head = String::from_utf8_lossy(head);
    let mut words = head.split_ascii_whitespace();
    let code = match (words.next(), words.next()) {
        (Some(version), Some(code)) if version.starts_with("HTTP/") => code.parse().ok(),
        _ => None,
    };
    let code = code.context("no HTTP status in the gh api output")?;
    Ok((code, body))
}

/// Runs `gh <args>` and returns its stdout, read under [`RESPONSE_CAP`]. Its stderr, GitHub's
/// error message for paths the gate built itself, goes to the job log.
fn gh(args: &[&str]) -> Result<Vec<u8>> {
    let mut command = Command::new("gh");
    command.args(args).stderr(Stdio::inherit());
    let what = format!("gh api {}", args.get(3).unwrap_or(&""));
    stdout_capped(&mut command, &what, RESPONSE_CAP)
}

#[derive(Deserialize)]
struct Pull {
    head: PullHead,
    base: PullBase,
}

#[derive(Deserialize)]
struct PullHead {
    sha: String,
}

#[derive(Deserialize)]
struct PullBase {
    #[serde(rename = "ref")]
    branch: String,
}

#[derive(Deserialize)]
struct Ref {
    object: RefObject,
}

#[derive(Deserialize)]
struct RefObject {
    sha: String,
    #[serde(rename = "type")]
    kind: String,
}

/// What `evaluate` observes now: the PR's head and base, as [`pull_shas`].
pub fn observe(
    api: &impl Api,
    repository: &str,
    pr_number: u64,
    run_id: u64,
    run_attempt: u32,
) -> Result<Observed> {
    let (head_sha, base_sha) = pull_shas(api, repository, pr_number)?;
    Ok(Observed {
        repository: repository.to_owned(),
        run_id,
        run_attempt,
        head_sha,
        base_sha,
    })
}

/// The PR's head SHA from the pull request, and the tip of its base branch from the branch ref
/// (never the pull request's `base.sha`, which lags behind).
pub(super) fn pull_shas(
    api: &impl Api,
    repository: &str,
    pr_number: u64,
) -> Result<(String, String)> {
    let pull: Pull = get_json(api, &format!("repos/{repository}/pulls/{pr_number}"))?;
    let branch = pull.base.branch;
    ensure!(
        is_branch_name(&branch),
        "unexpected base branch name {:?}",
        excerpt(&branch)
    );
    let base: Ref = get_json(api, &format!("repos/{repository}/git/ref/heads/{branch}"))?;
    ensure!(
        base.object.kind == "commit",
        "base branch points at a {:?}",
        excerpt(&base.object.kind)
    );
    Ok((pull.head.sha, base.object.sha))
}

/// Publishes the gate's commit status `state` (`success` or `failure`) on `sha`, linking to
/// `target_url`, the workflow run.
pub fn post_status(
    api: &impl Api,
    repository: &str,
    sha: &str,
    state: &str,
    description: &str,
    target_url: &str,
) -> Result<()> {
    api.post(
        &format!("repos/{repository}/statuses/{sha}"),
        &[
            ("state", state),
            ("context", STATUS_CONTEXT),
            ("description", description),
            ("target_url", target_url),
        ],
    )
}

#[derive(Deserialize)]
struct Comment {
    id: u64,
    user: Option<User>,
    body: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct User {
    pub(super) login: String,
}

/// Posts `report` as the PR's sticky gate comment: edits the workflow account's comment that
/// starts with [`COMMENT_MARKER`], or creates it. A report too long for a comment is replaced by
/// its headline and a pointer to the job summary.
pub fn upsert_comment(
    api: &impl Api,
    repository: &str,
    pr_number: u64,
    report: &str,
) -> Result<()> {
    let report = if report.len() <= COMMENT_REPORT_CAP {
        report.to_owned()
    } else {
        let headline = report.lines().next().unwrap_or_default();
        format!("{headline}\n\nThe report is too long for a comment; see the job summary.\n")
    };
    let body = format!("{COMMENT_MARKER}\n{report}");
    match find_comment(api, repository, pr_number)? {
        Some(id) => api.patch(
            &format!("repos/{repository}/issues/comments/{id}"),
            &[("body", &body)],
        ),
        None => api.post(
            &format!("repos/{repository}/issues/{pr_number}/comments"),
            &[("body", &body)],
        ),
    }
}

/// The id of the existing sticky comment, searching at most [`MAX_COMMENT_PAGES`] pages.
fn find_comment(api: &impl Api, repository: &str, pr_number: u64) -> Result<Option<u64>> {
    for page in 1..=MAX_COMMENT_PAGES {
        let path = format!(
            "repos/{repository}/issues/{pr_number}/comments?per_page={COMMENTS_PER_PAGE}&page={page}"
        );
        let comments: Vec<Comment> = get_json(api, &path)?;
        let sticky = comments.iter().find(|comment| {
            comment
                .user
                .as_ref()
                .is_some_and(|u| u.login == WORKFLOW_ACCOUNT)
                && comment
                    .body
                    .as_deref()
                    .is_some_and(|body| body.starts_with(COMMENT_MARKER))
        });
        if let Some(comment) = sticky {
            return Ok(Some(comment.id));
        }
        if comments.len() < COMMENTS_PER_PAGE {
            break;
        }
    }
    Ok(None)
}

pub(super) fn get_json<T: DeserializeOwned>(api: &impl Api, path: &str) -> Result<T> {
    let body = api.get(path)?;
    serde_json::from_slice(&body).with_context(|| format!("parsing the response of GET {path}"))
}

/// A branch name safe to put in an API path: `[A-Za-z0-9._/-]`, no `..`, no leading `-` or `/`.
fn is_branch_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with(['-', '/'])
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b'-'))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use anyhow::Context;

    use super::*;

    /// A recorded POST: its path and fields.
    pub(crate) type Post = (String, Vec<(String, String)>);

    /// Canned GET responses by path, and a record of every POST and PATCH.
    #[derive(Default)]
    pub(crate) struct FakeApi {
        pub(crate) responses: BTreeMap<String, Vec<u8>>,
        /// Paths whose requests fail as a transport error would.
        pub(crate) broken: std::collections::BTreeSet<String>,
        /// Paths that answer 403.
        pub(crate) forbidden: std::collections::BTreeSet<String>,
        /// GraphQL responses by the `id` variable; any other id resolves to no node.
        pub(crate) nodes: BTreeMap<String, Vec<u8>>,
        pub(crate) posts: RefCell<Vec<Post>>,
        pub(crate) patches: RefCell<Vec<Post>>,
        pub(crate) puts: RefCell<Vec<(String, serde_json::Value)>>,
        /// Every JSON POST; each answers with `responses` at its path, else `{}`.
        pub(crate) creates: RefCell<Vec<(String, serde_json::Value)>>,
    }

    fn record(log: &RefCell<Vec<Post>>, path: &str, fields: &[(&str, &str)]) {
        let fields = fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        log.borrow_mut().push((path.to_owned(), fields));
    }

    impl Api for FakeApi {
        fn get(&self, path: &str) -> Result<Vec<u8>> {
            self.lookup(path)?
                .found()
                .with_context(|| format!("40x {path}"))
        }

        fn lookup(&self, path: &str) -> Result<Lookup<Vec<u8>>> {
            ensure!(!self.broken.contains(path), "connection reset: {path}");
            if self.forbidden.contains(path) {
                return Ok(Lookup::Forbidden);
            }
            Ok(self
                .responses
                .get(path)
                .cloned()
                .map_or(Lookup::Missing, Lookup::Found))
        }

        fn graphql(&self, _query: &str, variables: &[(&str, &str)]) -> Result<Vec<u8>> {
            ensure!(
                !self.broken.contains("graphql"),
                "connection reset: graphql"
            );
            let id = variables.iter().find(|(k, _)| *k == "id").map(|(_, v)| *v);
            let none = br#"{"data":{"node":null}}"#.to_vec();
            Ok(id
                .and_then(|id| self.nodes.get(id).cloned())
                .unwrap_or(none))
        }

        fn post(&self, path: &str, fields: &[(&str, &str)]) -> Result<()> {
            record(&self.posts, path, fields);
            Ok(())
        }

        fn patch(&self, path: &str, fields: &[(&str, &str)]) -> Result<()> {
            record(&self.patches, path, fields);
            Ok(())
        }

        fn put(&self, path: &str, body: &serde_json::Value) -> Result<()> {
            self.puts.borrow_mut().push((path.to_owned(), body.clone()));
            Ok(())
        }

        fn create(&self, path: &str, body: &serde_json::Value) -> Result<Vec<u8>> {
            ensure!(!self.broken.contains(path), "connection reset: {path}");
            self.creates
                .borrow_mut()
                .push((path.to_owned(), body.clone()));
            Ok(self
                .responses
                .get(path)
                .cloned()
                .unwrap_or_else(|| b"{}".to_vec()))
        }
    }

    impl FakeApi {
        /// A fake where PR 7 of `owner/theory-craft` has `head` and base branch `main` at `base`.
        pub(crate) fn pr(head: &str, base: &str) -> Self {
            Self::with_pr(head, "main", base, "commit")
        }

        fn with_pr(head: &str, branch: &str, base: &str, kind: &str) -> Self {
            let pull = serde_json::json!({
                "head": { "sha": head },
                "base": { "ref": branch, "sha": "f".repeat(40) },
            });
            let tip = serde_json::json!({ "object": { "sha": base, "type": kind } });
            let mut fake = Self::default();
            fake.responses.insert(
                "repos/owner/theory-craft/pulls/7".to_owned(),
                pull.to_string().into_bytes(),
            );
            fake.responses.insert(
                format!("repos/owner/theory-craft/git/ref/heads/{branch}"),
                tip.to_string().into_bytes(),
            );
            fake.comments(1, &serde_json::json!([]));
            fake.statuses(head, &serde_json::json!([]));
            fake
        }

        /// Serves `statuses` as the first page of the statuses on `sha`.
        pub(crate) fn statuses(&mut self, sha: &str, statuses: &serde_json::Value) {
            self.responses.insert(
                format!("repos/owner/theory-craft/commits/{sha}/statuses?per_page=100&page=1"),
                statuses.to_string().into_bytes(),
            );
        }

        /// Serves `comments` as page `page` of PR 7's comments.
        pub(crate) fn comments(&mut self, page: usize, comments: &serde_json::Value) {
            self.responses.insert(
                format!("repos/owner/theory-craft/issues/7/comments?per_page=100&page={page}"),
                comments.to_string().into_bytes(),
            );
        }
    }

    fn comment(id: u64, login: &str, body: &str) -> serde_json::Value {
        serde_json::json!({ "id": id, "user": { "login": login }, "body": body })
    }

    fn single(log: &RefCell<Vec<Post>>) -> (String, String) {
        let log = log.borrow();
        assert_eq!(log.len(), 1, "{log:?}");
        let (path, fields) = &log[0];
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].0, "body");
        (path.clone(), fields[0].1.clone())
    }

    #[test]
    fn split_response_reads_the_status_and_body_and_rejects_output_without_one() {
        let crlf = b"HTTP/2.0 404 Not Found\r\nX-A: 1\r\n\r\n{\"m\":1}";
        assert_eq!(split_response(crlf).unwrap(), (404, &b"{\"m\":1}"[..]));
        let lf = b"HTTP/2.0 200 OK\nX-A: 1\n\n[]";
        assert_eq!(split_response(lf).unwrap(), (200, &b"[]"[..]));
        assert_eq!(split_response(b"HTTP/1.1 403").unwrap(), (403, &b""[..]));
        for out in [
            &b""[..],
            b"error connecting to api.github.com\n\n",
            b"HTTP/2.0 x\n\n",
        ] {
            assert!(split_response(out).is_err());
        }
    }

    #[test]
    fn upsert_comment_creates_one_when_only_others_carry_the_marker() {
        let mut api = FakeApi::default();
        let marked = format!("{COMMENT_MARKER}\nforged");
        api.comments(
            1,
            &serde_json::json!([
                comment(1, "mallory", &marked),
                comment(2, WORKFLOW_ACCOUNT, "another bot comment"),
                { "id": 3, "user": null, "body": null },
            ]),
        );
        upsert_comment(&api, "owner/theory-craft", 7, "## report\n").unwrap();
        let (path, body) = single(&api.posts);
        assert_eq!(path, "repos/owner/theory-craft/issues/7/comments");
        assert_eq!(body, format!("{COMMENT_MARKER}\n## report\n"));
        assert!(api.patches.borrow().is_empty());
    }

    #[test]
    fn upsert_comment_edits_the_sticky_comment_on_a_later_page() {
        let mut api = FakeApi::default();
        let others: Vec<_> = (0..100).map(|id| comment(id, "someone", "hi")).collect();
        api.comments(1, &serde_json::Value::Array(others));
        let sticky = format!("{COMMENT_MARKER}\nold");
        api.comments(
            2,
            &serde_json::json!([comment(4242, WORKFLOW_ACCOUNT, &sticky)]),
        );
        upsert_comment(&api, "owner/theory-craft", 7, "new").unwrap();
        let (path, body) = single(&api.patches);
        assert_eq!(path, "repos/owner/theory-craft/issues/comments/4242");
        assert_eq!(body, format!("{COMMENT_MARKER}\nnew"));
        assert!(api.posts.borrow().is_empty());
    }

    #[test]
    fn upsert_comment_too_long_report_keeps_only_its_headline() {
        let api = FakeApi::pr(&"a".repeat(40), &"b".repeat(40));
        let report = format!(
            "## crosscheck/gate failed\n{}",
            "x".repeat(COMMENT_REPORT_CAP)
        );
        upsert_comment(&api, "owner/theory-craft", 7, &report).unwrap();
        let (_, body) = single(&api.posts);
        assert_eq!(
            body,
            format!(
                "{COMMENT_MARKER}\n## crosscheck/gate failed\n\n\
                 The report is too long for a comment; see the job summary.\n"
            )
        );
    }

    #[test]
    fn upsert_comment_unreadable_listing_posts_nothing() {
        let api = FakeApi::default();
        assert!(upsert_comment(&api, "owner/theory-craft", 7, "r").is_err());
        assert!(api.posts.borrow().is_empty() && api.patches.borrow().is_empty());
    }

    #[test]
    fn observe_takes_the_base_from_the_branch_ref_not_the_pull() {
        let api = FakeApi::with_pr(&"a".repeat(40), "release/1.0", &"b".repeat(40), "commit");
        let now = observe(&api, "owner/theory-craft", 7, 100, 2).unwrap();
        let expected = Observed {
            repository: "owner/theory-craft".to_owned(),
            run_id: 100,
            run_attempt: 2,
            head_sha: "a".repeat(40),
            base_sha: "b".repeat(40),
        };
        assert_eq!(now, expected);
    }

    #[test]
    fn observe_rejects_unsafe_branch_names_non_commits_and_bad_bodies() {
        let (head, base) = ("a".repeat(40), "b".repeat(40));
        for branch in ["../../x", "-x", "/x", "a b", "a?b=c", ""] {
            let api = FakeApi::with_pr(&head, branch, &base, "commit");
            let err = observe(&api, "owner/theory-craft", 7, 1, 1).unwrap_err();
            assert!(
                err.to_string().contains("base branch name"),
                "{branch}: {err}"
            );
        }
        let api = FakeApi::with_pr(&head, "main", &base, "tag");
        assert!(observe(&api, "owner/theory-craft", 7, 1, 1).is_err());
        let mut api = FakeApi::pr(&head, &base);
        api.responses.insert(
            "repos/owner/theory-craft/pulls/7".to_owned(),
            b"{}".to_vec(),
        );
        assert!(observe(&api, "owner/theory-craft", 7, 1, 1).is_err());
        assert!(observe(&FakeApi::default(), "owner/theory-craft", 7, 1, 1).is_err());
    }

    #[test]
    fn post_status_sets_the_gate_context_on_the_sha() {
        let api = FakeApi::default();
        let run = "https://github.com/o/r/actions/runs/1";
        post_status(&api, "o/r", &"a".repeat(40), "failure", "why", run).unwrap();
        let posts = api.posts.into_inner();
        let (path, fields) = &posts[0];
        assert_eq!(path, &format!("repos/o/r/statuses/{}", "a".repeat(40)));
        let fields: Vec<(&str, &str)> = fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            fields,
            [
                ("state", "failure"),
                ("context", "crosscheck/gate"),
                ("description", "why"),
                ("target_url", run),
            ]
        );
    }
}
