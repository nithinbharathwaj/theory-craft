//! The GitHub REST calls `evaluate` makes: re-querying the PR's head and base, and publishing
//! the `crosscheck/gate` commit status. The real client shells out to `gh api` with argv.

use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tc_crosscheck::driver::excerpt;
use tc_crosscheck::driver::identity::Observed;

/// The largest API response accepted.
pub const RESPONSE_CAP: usize = 4 << 20;

/// The commit status context the gate publishes.
pub const STATUS_CONTEXT: &str = "crosscheck/gate";

/// The REST API, as `evaluate` uses it.
pub trait Api {
    /// `GET <path>`, returning the response body.
    fn get(&self, path: &str) -> Result<Vec<u8>>;
    /// `POST <path>` with string `fields`.
    fn post(&self, path: &str, fields: &[(&str, &str)]) -> Result<()>;
}

/// The API through the `gh` command line, authenticated by its `GH_TOKEN`.
#[derive(Debug)]
pub struct GhCli;

impl Api for GhCli {
    fn get(&self, path: &str) -> Result<Vec<u8>> {
        gh(&["api", "--method", "GET", path])
    }

    fn post(&self, path: &str, fields: &[(&str, &str)]) -> Result<()> {
        let fields: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let mut args = vec!["api", "--method", "POST", path];
        for field in &fields {
            args.extend(["--raw-field", field]);
        }
        gh(&args).map(drop)
    }
}

fn gh(args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("gh")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("starting gh")?;
    ensure!(
        out.status.success(),
        "gh {} failed: {}",
        args.get(3).unwrap_or(&""),
        excerpt(&String::from_utf8_lossy(&out.stderr))
    );
    ensure!(
        out.stdout.len() <= RESPONSE_CAP,
        "gh response is over {RESPONSE_CAP} bytes"
    );
    Ok(out.stdout)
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

/// What `evaluate` observes now: the PR's head from the pull request, and the tip of its base
/// branch from the branch ref (never the pull request's `base.sha`, which lags behind).
pub fn observe(
    api: &impl Api,
    repository: &str,
    pr_number: u64,
    run_id: u64,
    run_attempt: u32,
) -> Result<Observed> {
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
    Ok(Observed {
        repository: repository.to_owned(),
        run_id,
        run_attempt,
        head_sha: pull.head.sha,
        base_sha: base.object.sha,
    })
}

/// Publishes the gate's commit status `state` (`success` or `failure`) on `sha`.
pub fn post_status(
    api: &impl Api,
    repository: &str,
    sha: &str,
    state: &str,
    description: &str,
) -> Result<()> {
    api.post(
        &format!("repos/{repository}/statuses/{sha}"),
        &[
            ("state", state),
            ("context", STATUS_CONTEXT),
            ("description", description),
        ],
    )
}

fn get_json<T: DeserializeOwned>(api: &impl Api, path: &str) -> Result<T> {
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

    /// Canned GET responses by path, and a record of every POST.
    #[derive(Default)]
    pub(crate) struct FakeApi {
        pub(crate) responses: BTreeMap<String, Vec<u8>>,
        pub(crate) posts: RefCell<Vec<Post>>,
    }

    impl Api for FakeApi {
        fn get(&self, path: &str) -> Result<Vec<u8>> {
            self.responses
                .get(path)
                .cloned()
                .with_context(|| format!("404 {path}"))
        }

        fn post(&self, path: &str, fields: &[(&str, &str)]) -> Result<()> {
            let fields = fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect();
            self.posts.borrow_mut().push((path.to_owned(), fields));
            Ok(())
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
            fake
        }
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
        post_status(&api, "o/r", &"a".repeat(40), "failure", "why").unwrap();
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
                ("description", "why")
            ]
        );
    }
}
