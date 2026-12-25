//! A synthetic GitHub for the probes: one pull request with a head and a base, one maintainer
//! and their comments, and the commit statuses the gate posts, listed back as GitHub would list
//! them. Posted comments are accepted and dropped. Nothing leaves the process.

use std::cell::RefCell;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use super::super::github::{Api, Lookup, STATUS_CONTEXT, WORKFLOW_ACCOUNT};

/// The maintainer whose comments approve.
pub const MAINTAINER: &str = "maintainer";

/// A posted commit status: the SHA and its fields.
type Posted = (String, Vec<(String, String)>);

/// The synthetic repository's state.
#[derive(Debug)]
pub struct SyntheticGithub {
    repository: String,
    pr_number: u64,
    head: String,
    base: String,
    comments: Vec<String>,
    statuses: RefCell<Vec<Posted>>,
}

impl SyntheticGithub {
    /// PR `pr_number` of `repository`, whose head is `head` and whose base branch `main` is at
    /// `base`.
    #[must_use]
    pub fn new(repository: &str, pr_number: u64, head: &str, base: &str) -> Self {
        Self {
            repository: repository.to_owned(),
            pr_number,
            head: head.to_owned(),
            base: base.to_owned(),
            comments: Vec::new(),
            statuses: RefCell::new(Vec::new()),
        }
    }

    /// Adds an unedited comment by [`MAINTAINER`] on the PR and returns its id.
    pub fn comment(&mut self, body: &str) -> u64 {
        self.comments.push(body.to_owned());
        u64::try_from(self.comments.len()).unwrap_or(u64::MAX)
    }

    /// How many `crosscheck/gate` statuses were posted.
    #[must_use]
    pub fn gate_statuses(&self) -> usize {
        let gate = |fields: &[(String, String)]| {
            fields
                .iter()
                .any(|(k, v)| k == "context" && v == STATUS_CONTEXT)
        };
        self.statuses
            .borrow()
            .iter()
            .filter(|(_, fields)| gate(fields))
            .count()
    }

    fn respond(&self, path: &str) -> Option<Value> {
        let repo = format!("repos/{}/", self.repository);
        let rest = path.strip_prefix(&repo)?;
        let pr = self.pr_number;
        if rest == format!("pulls/{pr}") {
            let pull = json!({ "head": { "sha": self.head }, "base": { "ref": "main" } });
            return Some(pull);
        }
        if rest == "git/ref/heads/main" {
            return Some(json!({ "object": { "sha": self.base, "type": "commit" } }));
        }
        if rest.starts_with(&format!("issues/{pr}/comments?")) {
            return Some(json!([]));
        }
        if rest == format!("collaborators/{MAINTAINER}/permission") {
            return Some(json!({ "permission": "admin", "role_name": "admin" }));
        }
        if let Some(id) = rest.strip_prefix("issues/comments/") {
            return self.comment_json(id.parse().ok()?);
        }
        let (sha, page) = rest
            .strip_prefix("commits/")?
            .split_once("/statuses?per_page=100&page=")?;
        Some(if page == "1" {
            self.listed(sha)
        } else {
            json!([])
        })
    }

    fn comment_json(&self, id: u64) -> Option<Value> {
        let index = usize::try_from(id).ok()?.checked_sub(1)?;
        let body = self.comments.get(index)?;
        let (repository, pr) = (&self.repository, self.pr_number);
        Some(json!({
            "id": id,
            "node_id": format!("IC_{id}"),
            "body": body,
            "user": { "login": MAINTAINER },
            "issue_url": format!("https://api.github.com/repos/{repository}/issues/{pr}"),
            "html_url": format!("https://github.com/{repository}/pull/{pr}#issuecomment-{id}"),
        }))
    }

    /// The statuses posted on `sha`, newest first, as the workflow account set them.
    fn listed(&self, sha: &str) -> Value {
        let statuses = self.statuses.borrow();
        let listed = statuses
            .iter()
            .rev()
            .filter(|(on, _)| on == sha)
            .map(|(_, fields)| {
                let mut status: serde_json::Map<String, Value> = fields
                    .iter()
                    .map(|(k, v)| (k.clone(), Value::from(v.as_str())))
                    .collect();
                status.insert("creator".to_owned(), json!({ "login": WORKFLOW_ACCOUNT }));
                Value::Object(status)
            });
        Value::Array(listed.collect())
    }
}

impl Api for SyntheticGithub {
    fn get(&self, path: &str) -> Result<Vec<u8>> {
        self.lookup(path)?
            .found()
            .with_context(|| format!("synthetic GitHub: no {path}"))
    }

    fn lookup(&self, path: &str) -> Result<Lookup<Vec<u8>>> {
        Ok(self.respond(path).map_or(Lookup::Missing, |body| {
            Lookup::Found(body.to_string().into_bytes())
        }))
    }

    fn graphql(&self, _query: &str, variables: &[(&str, &str)]) -> Result<Vec<u8>> {
        let known = variables.iter().any(|(name, id)| {
            *name == "id"
                && id
                    .strip_prefix("IC_")
                    .and_then(|id| id.parse().ok())
                    .and_then(|id| self.comment_json(id))
                    .is_some()
        });
        let node = known.then(|| json!({ "__typename": "IssueComment", "lastEditedAt": null }));
        Ok(json!({ "data": { "node": node } }).to_string().into_bytes())
    }

    fn post(&self, path: &str, fields: &[(&str, &str)]) -> Result<()> {
        let fields = || {
            fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        };
        let statuses = format!("repos/{}/statuses/", self.repository);
        let comments = format!(
            "repos/{}/issues/{}/comments",
            self.repository, self.pr_number
        );
        if let Some(sha) = path.strip_prefix(&statuses) {
            self.statuses
                .borrow_mut()
                .push((sha.to_owned(), fields().collect()));
        } else if path != comments {
            bail!("synthetic GitHub: no POST {path}");
        }
        Ok(())
    }

    fn put(&self, path: &str, _body: &Value) -> Result<()> {
        bail!("synthetic GitHub: no PUT {path}")
    }

    fn create(&self, path: &str, _body: &Value) -> Result<Vec<u8>> {
        bail!("synthetic GitHub: no POST {path}")
    }

    fn patch(&self, path: &str, _fields: &[(&str, &str)]) -> Result<()> {
        bail!("synthetic GitHub: no PATCH {path}")
    }
}
