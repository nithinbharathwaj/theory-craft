//! The run identity that binds a plan and its results to one PR state and one workflow run.

use serde::{Deserialize, Serialize};

use super::{check_hex, excerpt};
use crate::{Error, Mismatch};

/// Who and what a gate run judges.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunIdentity {
    /// `owner/name` of the repository.
    pub repository: String,
    /// The pull request number.
    pub pr_number: u64,
    /// The PR head commit being judged.
    pub head_sha: String,
    /// The BASE commit whose code plans, collects and evaluates (`github.sha`).
    pub base_sha: String,
    /// `github.run_id`.
    pub run_id: u64,
    /// `github.run_attempt` of the `plan` job.
    pub run_attempt: u32,
}

/// The state `evaluate` observes now: its own run, and the PR as re-queried from the API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observed {
    /// `owner/name` of the repository running the workflow.
    pub repository: String,
    /// `github.run_id` of the evaluating job.
    pub run_id: u64,
    /// `github.run_attempt` of the evaluating job.
    pub run_attempt: u32,
    /// The PR's current `head.sha`, from `GET /repos/{o}/{r}/pulls/{n}`.
    pub head_sha: String,
    /// The current tip of the PR's base branch, from
    /// `GET /repos/{o}/{r}/git/ref/heads/{base.ref}`. Not the pull request's `base.sha`, which
    /// lags behind the branch.
    pub base_sha: String,
}

impl RunIdentity {
    /// Checks the field forms: `owner/name`, a positive PR number, and 40-hex SHAs.
    pub fn validate(&self) -> Result<(), Error> {
        let part_ok = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        };
        let repo_ok = matches!(self.repository.split_once('/'),
            Some((owner, name)) if part_ok(owner) && part_ok(name));
        if !repo_ok {
            return Err(Error::invalid("repository", &self.repository));
        }
        if self.pr_number == 0 {
            return Err(Error::invalid("pr_number", "0"));
        }
        check_hex("head_sha", &self.head_sha, 40)?;
        check_hex("base_sha", &self.base_sha, 40)
    }

    /// Accepts only this repository and run, from this or an earlier attempt (re-running failed
    /// jobs keeps the plan of an earlier attempt), with the PR's head and base unmoved.
    pub fn check_observed(&self, now: &Observed) -> Result<(), Error> {
        if self.repository != now.repository || self.run_id != now.run_id {
            return Err(Error::Mismatch(Mismatch::OtherRun));
        }
        if self.run_attempt > now.run_attempt {
            return Err(Error::Mismatch(Mismatch::LaterAttempt {
                planned: self.run_attempt,
                current: now.run_attempt,
            }));
        }
        for (field, planned, current) in [
            ("head_sha", &self.head_sha, &now.head_sha),
            ("base_sha", &self.base_sha, &now.base_sha),
        ] {
            if planned != current {
                return Err(Error::Stale {
                    field,
                    planned: excerpt(planned),
                    current: excerpt(current),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn identity() -> RunIdentity {
        let (head_sha, base_sha) = ("a".repeat(40), "b".repeat(40));
        let repository = "owner/theory-craft".to_owned();
        RunIdentity {
            repository,
            pr_number: 7,
            head_sha,
            base_sha,
            run_id: 100,
            run_attempt: 1,
        }
    }

    /// What `evaluate` observes in the plan's own run, after `edit`.
    pub(crate) fn observed(edit: fn(&mut Observed)) -> Observed {
        let RunIdentity {
            repository,
            head_sha,
            base_sha,
            run_id,
            run_attempt,
            ..
        } = identity();
        let mut now = Observed {
            repository,
            run_id,
            run_attempt,
            head_sha,
            base_sha,
        };
        edit(&mut now);
        now
    }

    #[test]
    fn valid_identity_matches_its_own_run_and_later_attempts() {
        identity().validate().unwrap();
        identity().check_observed(&observed(|_| ())).unwrap();
        identity()
            .check_observed(&observed(|o| o.run_attempt = 2))
            .unwrap();
    }

    #[test]
    fn malformed_fields_are_rejected() {
        type Edit = fn(&mut RunIdentity);
        let cases: [(&str, Edit); 6] = [
            ("repository", |i| i.repository = "a/b/c".to_owned()),
            ("repository", |i| i.repository = "a/$(x)".to_owned()),
            ("repository", |i| i.repository = "/b".to_owned()),
            ("pr_number", |i| i.pr_number = 0),
            ("head_sha", |i| i.head_sha = "main".to_owned()),
            ("base_sha", |i| i.base_sha = "B".repeat(40)),
        ];
        for (expected, edit) in cases {
            let mut case = identity();
            edit(&mut case);
            let err = case.validate().unwrap_err();
            assert!(
                matches!(err, Error::Invalid { field, .. } if field == expected),
                "{case:?}"
            );
        }
    }

    #[test]
    fn another_run_or_a_later_plan_attempt_is_rejected() {
        for now in [
            observed(|o| o.run_id = 101),
            observed(|o| o.repository = "x/y".into()),
        ] {
            let err = identity().check_observed(&now).unwrap_err();
            assert!(matches!(err, Error::Mismatch(Mismatch::OtherRun)));
        }
        let err = identity()
            .check_observed(&observed(|o| o.run_attempt = 0))
            .unwrap_err();
        let expected = Mismatch::LaterAttempt {
            planned: 1,
            current: 0,
        };
        assert!(matches!(err, Error::Mismatch(m) if m == expected));
    }

    #[test]
    fn moved_head_or_base_is_stale() {
        let moved_head = observed(|o| o.head_sha = "c".repeat(40));
        let moved_base = observed(|o| o.base_sha = "c".repeat(40));
        for (now, expected) in [(moved_head, "head_sha"), (moved_base, "base_sha")] {
            let err = identity().check_observed(&now).unwrap_err();
            assert!(err.is_stale());
            assert!(matches!(err, Error::Stale { field, .. } if field == expected));
        }
        assert!(!Error::Mismatch(Mismatch::OtherRun).is_stale());
    }
}
