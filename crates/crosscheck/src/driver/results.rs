//! `results.json` and the checks `evaluate` runs before scoring it. These serde types are its
//! schema (`results.v1`).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::identity::{Observed, RunIdentity};
use super::plan::Plan;
use super::{check_hex, excerpt, is_excerpt, parse_capped, sha256_hex};
use crate::{Error, Mismatch};

/// The largest `results.json` accepted: the session's run byte cap (512 MiB, which also bounds
/// the re-serialised outputs) plus room for one envelope per item of a maximal plan.
pub const RESULTS_CAP: u64 = 640 << 20;

/// What `collect` observed: one outcome per planned item.
// TODO(M0-03c): evaluate must compare `candidate_sha256` with the digest of the `candidate-bin`
// artifact, and every download goes by artifact id taken from job outputs, never by name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Results {
    /// The schema version.
    pub schema: ResultsSchema,
    /// sha256 of the exact `plan.json` bytes these results answer.
    pub plan_sha256: String,
    /// Copied from the plan.
    pub identity: RunIdentity,
    /// sha256 of the candidate binary that ran.
    pub candidate_sha256: String,
    /// One result per planned item, in plan order.
    pub items: Vec<ItemResult>,
}

/// The `results.json` schema versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResultsSchema {
    /// `results.v1`.
    #[serde(rename = "results.v1")]
    V1,
}

/// The outcome for one item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemResult {
    /// The planned item id.
    pub id: String,
    /// What happened.
    pub outcome: Outcome,
}

/// An item's outcome. `Error` becomes an `ERROR` record, a non-pass (design note §9.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase", deny_unknown_fields)]
pub enum Outcome {
    /// The candidate answered; the output is scored by the BASE comparator.
    Ok {
        /// The candidate's output.
        output: serde_json::Value,
    },
    /// The candidate crashed, timed out, broke the protocol or reported an error.
    Error {
        /// Why, as an [`excerpt`].
        // TODO(M0-03c): the report writer HTML-escapes this as well before it reaches a comment.
        reason: String,
    },
}

/// Checks that `results_bytes` answer exactly the plan in `plan_bytes`, in the run observed now.
///
/// A moved head or base returns [`Error::Stale`]: publish nothing and let the fresh run decide.
pub fn verify(
    plan_bytes: &[u8],
    results_bytes: &[u8],
    now: &Observed,
) -> Result<(Plan, Results), Error> {
    let plan = Plan::parse(plan_bytes)?;
    let results: Results = parse_capped("results.json", results_bytes, RESULTS_CAP)?;
    check_hex("candidate_sha256", &results.candidate_sha256, 64)?;
    if results.plan_sha256 != sha256_hex(plan_bytes) {
        return Err(Error::Mismatch(Mismatch::PlanHash));
    }
    if results.identity != plan.identity {
        return Err(Error::Mismatch(Mismatch::Identity));
    }
    let planned: BTreeSet<&str> = plan.items.iter().map(|item| item.id.as_str()).collect();
    let mut seen = BTreeSet::new();
    for item in &results.items {
        if !planned.contains(item.id.as_str()) {
            return Err(Error::Mismatch(Mismatch::ExtraItem(excerpt(&item.id))));
        }
        if !seen.insert(item.id.as_str()) {
            return Err(Error::Mismatch(Mismatch::DuplicateItem(excerpt(&item.id))));
        }
        if let Outcome::Error { reason } = &item.outcome
            && !is_excerpt(reason)
        {
            return Err(Error::invalid("reason", reason));
        }
    }
    if let Some(missing) = planned.difference(&seen).next() {
        return Err(Error::Mismatch(Mismatch::MissingItem(excerpt(missing))));
    }
    plan.identity.check_observed(now)?;
    Ok((plan, results))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::identity::tests::observed;
    use crate::driver::plan::tests::plan;

    fn results(plan_bytes: &[u8]) -> Results {
        let item = |id: &str| ItemResult {
            id: id.to_owned(),
            outcome: Outcome::Ok {
                output: serde_json::json!({ "x": 1 }),
            },
        };
        Results {
            schema: ResultsSchema::V1,
            plan_sha256: sha256_hex(plan_bytes),
            identity: plan().identity,
            candidate_sha256: "c".repeat(64),
            items: vec![item("a"), item("b")],
        }
    }

    /// Verifies the fixture results after `edit`, as observed by `now`.
    fn check_at(edit: impl FnOnce(&mut Results), now: &Observed) -> Result<Results, Error> {
        let plan_bytes = serde_json::to_vec(&plan()).unwrap();
        let mut results = results(&plan_bytes);
        edit(&mut results);
        verify(&plan_bytes, &serde_json::to_vec(&results).unwrap(), now).map(|(_, r)| r)
    }

    fn check(edit: impl FnOnce(&mut Results)) -> Result<Results, Error> {
        check_at(edit, &observed(|_| ()))
    }

    #[test]
    fn matching_results_are_accepted() {
        let plan_bytes = serde_json::to_vec(&plan()).unwrap();
        let text = serde_json::to_string(&results(&plan_bytes)).unwrap();
        assert!(text.contains(r#""schema":"results.v1""#));
        assert_eq!(check(|_| ()).unwrap(), results(&plan_bytes));
        let error = Outcome::Error {
            reason: "no response within 30s".to_owned(),
        };
        check(|r| r.items[0].outcome = error).unwrap();
    }

    #[test]
    fn results_for_another_plan_or_identity_are_rejected() {
        let err = check(|r| r.plan_sha256 = "d".repeat(64)).unwrap_err();
        assert!(matches!(err, Error::Mismatch(Mismatch::PlanHash)));
        let err = check(|r| r.identity.run_attempt = 2).unwrap_err();
        assert!(matches!(err, Error::Mismatch(Mismatch::Identity)));
        let err = check(|r| r.candidate_sha256 = "x".to_owned()).unwrap_err();
        assert!(matches!(
            err,
            Error::Invalid {
                field: "candidate_sha256",
                ..
            }
        ));
        let err = verify(
            &serde_json::to_vec(&plan()).unwrap(),
            b"{}",
            &observed(|_| ()),
        );
        assert!(matches!(
            err,
            Err(Error::Schema {
                what: "results.json",
                ..
            })
        ));
    }

    #[test]
    fn missing_extra_and_duplicate_items_are_rejected() {
        let err = check(|r| drop(r.items.pop())).unwrap_err();
        assert!(matches!(err, Error::Mismatch(Mismatch::MissingItem(id)) if id == "b"));
        let extra = |r: &mut Results| {
            r.items.push(ItemResult {
                id: "<z>".into(),
                ..r.items[0].clone()
            })
        };
        let err = check(extra).unwrap_err();
        assert!(matches!(err, Error::Mismatch(Mismatch::ExtraItem(id)) if id == "?z?"));
        let err = check(|r| r.items[1].id = "a".to_owned()).unwrap_err();
        assert!(matches!(err, Error::Mismatch(Mismatch::DuplicateItem(id)) if id == "a"));
    }

    #[test]
    fn reasons_outside_the_excerpt_allowlist_are_rejected() {
        let reason = "@x <!-- [a](b) | \u{202e}".to_owned();
        let err = check(|r| r.items[0].outcome = Outcome::Error { reason }).unwrap_err();
        assert!(matches!(
            err,
            Error::Invalid {
                field: "reason",
                ..
            }
        ));
    }

    #[test]
    fn moved_head_or_base_is_stale_and_other_runs_rejected() {
        for now in [
            observed(|o| o.head_sha = "e".repeat(40)),
            observed(|o| o.base_sha = "e".repeat(40)),
        ] {
            assert!(check_at(|_| (), &now).unwrap_err().is_stale());
        }
        let err = check_at(|_| (), &observed(|o| o.run_id = 1)).unwrap_err();
        assert!(matches!(err, Error::Mismatch(Mismatch::OtherRun)));
    }
}
