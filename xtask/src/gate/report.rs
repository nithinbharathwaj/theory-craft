//! `report.md`, the gate's verdict as Markdown for the job summary and the PR comment.
//!
//! Every string that came from the PR or the candidate is shown only inside an inline code span,
//! after fixed text, never at the start of a line. Code spans are not auto-linked, so a URL or an
//! approval-shaped command in a reason stays inert. Such strings are excerpts, which cannot hold a
//! backtick, `<`, `>`, `&` or `|`, so they cannot leave the span, open HTML or break the table.

use std::fmt::Write;

use tc_crosscheck::baseline::Approvals;
use tc_crosscheck::driver::identity::RunIdentity;
use tc_crosscheck::driver::plan::{Plan, RunName};
use tc_crosscheck::driver::results::{Outcome, Results};
use tc_crosscheck::driver::{excerpt, is_excerpt};

use crate::coverage_check::Delta;

/// What the gate decided about a verified or rejected run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Every selected item passed.
    Pass,
    /// This many selected items did not pass.
    Fail(usize),
    /// Every selected item passed, but this many floored crates lost more than 0.5 pp of line
    /// coverage against BASE.
    CoverageDropped(usize),
    /// The results could not be trusted; the reason is an excerpt.
    Rejected(String),
}

impl Verdict {
    /// The commit status state.
    #[must_use]
    pub fn state(&self) -> &'static str {
        match self {
            Self::Pass => "success",
            Self::Fail(_) | Self::CoverageDropped(_) | Self::Rejected(_) => "failure",
        }
    }

    /// The commit status description: fixed text and a count, nothing untrusted.
    #[must_use]
    pub fn description(&self) -> String {
        match self {
            Self::Pass => "every selected item passed".to_owned(),
            Self::Fail(count) => format!("{count} selected item(s) did not pass"),
            Self::CoverageDropped(count) => {
                format!("{count} floored crate(s) lost over 0.5 pp of line coverage")
            }
            Self::Rejected(_) => "results rejected; see the gate report".to_owned(),
        }
    }
}

/// An inline code span holding `text` reduced to an excerpt.
fn code(text: &str) -> String {
    let text = if is_excerpt(text) {
        text.to_owned()
    } else {
        excerpt(text)
    };
    format!("`{text}`")
}

/// Renders the report for `identity` with the `approvals` on its head, `None` if they could not
/// be read. `run` holds the verified
/// plan and results and the coverage deltas, if any.
#[must_use]
pub fn render(
    identity: &RunIdentity,
    verdict: &Verdict,
    approvals: Option<&Approvals>,
    run: Option<(&Plan, &Results, &[Delta])>,
) -> String {
    let mut out = String::new();
    let headline = match verdict {
        Verdict::Pass => "passed",
        Verdict::Fail(_) | Verdict::CoverageDropped(_) => "failed",
        Verdict::Rejected(_) => "rejected the results",
    };
    let _ = writeln!(out, "## crosscheck/gate {headline}\n");
    let _ = writeln!(out, "- BASE (judge): {}", code(&identity.base_sha));
    let _ = writeln!(out, "- PR head: {}", code(&identity.head_sha));
    let _ = writeln!(
        out,
        "- Run: {} attempt {}",
        identity.run_id, identity.run_attempt
    );
    let _ = writeln!(out, "- Status: {}", verdict.description());
    let _ = writeln!(out, "- Approvals on the head: {}", describe(approvals));
    if let Verdict::Rejected(reason) = verdict {
        let _ = writeln!(out, "- Reason: {}", code(reason));
    }
    if let Some((plan, results, deltas)) = run {
        let _ = writeln!(
            out,
            "- Candidate sha256: {}",
            code(&results.candidate_sha256)
        );
        items(&mut out, plan, results);
        coverage(&mut out, deltas);
    }
    out
}

/// The approvals that hold, as fixed text and a parsed digest, which cannot leave its code span.
fn describe(approvals: Option<&Approvals>) -> String {
    let Some(approvals) = approvals else {
        return "unreadable; see the job log".to_owned();
    };
    match (approvals.inventory, approvals.regression) {
        (false, None) => "none".to_owned(),
        (true, None) => "inventory".to_owned(),
        (false, Some(set)) => format!("regression set `{set}`"),
        (true, Some(set)) => format!("inventory; regression set `{set}`"),
    }
}

/// The line coverage of each floored crate with code at BASE. Crate names and counts come from
/// BASE's floor table and integer parsing, so nothing here is PR text.
fn coverage(out: &mut String, deltas: &[Delta]) {
    let _ = writeln!(
        out,
        "\n| Floored crate | Line coverage (BASE → PR) | Status |"
    );
    let _ = writeln!(out, "|---|---|---|");
    for delta in deltas {
        let status = if delta.dropped() {
            "DROPPED over 0.5 pp"
        } else {
            "ok"
        };
        let _ = writeln!(out, "| {} | {} | {status} |", delta.dir, delta.describe());
    }
}

fn items(out: &mut String, plan: &Plan, results: &Results) {
    if plan.items.is_empty() {
        let _ = writeln!(out, "\nNo items are selected.");
        return;
    }
    let _ = writeln!(out, "\n| Item | Run | Kind | Status | Reason |");
    let _ = writeln!(out, "|---|---|---|---|---|");
    for item in &plan.items {
        let outcome = results
            .items
            .iter()
            .find(|result| result.id == item.id)
            .map(|result| &result.outcome);
        let (status, reason) = match outcome {
            Some(Outcome::Error { reason }) => ("ERROR", code(reason)),
            Some(Outcome::Ok { .. }) => ("UNSCORED", "no comparator in BASE".to_owned()),
            None => ("MISSING", String::new()),
        };
        let run = match item.run {
            RunName::Regression => "regression",
            RunName::Proposed => "proposed",
        };
        let _ = writeln!(
            out,
            "| {} | {run} | {} | {status} | {reason} |",
            code(&item.id),
            code(&item.kind)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::collect::tests::plan;
    use tc_crosscheck::driver::results::{ItemResult, ResultsSchema};

    fn results(outcomes: [Outcome; 2]) -> Results {
        let [a, b] = outcomes;
        Results {
            schema: ResultsSchema::V1,
            plan_sha256: "d".repeat(64),
            identity: plan().identity,
            candidate_sha256: "c".repeat(64),
            items: vec![
                ItemResult {
                    id: "a".to_owned(),
                    outcome: a,
                },
                ItemResult {
                    id: "b".to_owned(),
                    outcome: b,
                },
            ],
        }
    }

    /// The parts of `report` outside inline code spans.
    fn outside_code(report: &str) -> String {
        report.split('`').step_by(2).collect()
    }

    #[test]
    fn render_hostile_reasons_appear_only_inside_code_spans() {
        let hostile = "see https://evil.example/login and /crosscheck approve regression 0123 \
                       www.evil.example";
        assert!(is_excerpt(hostile));
        let reason = Outcome::Error {
            reason: hostile.to_owned(),
        };
        let results = results([reason.clone(), reason]);
        let plan = plan();
        let report = render(
            &plan.identity,
            &Verdict::Fail(2),
            Some(&Approvals::default()),
            Some((&plan, &results, &[])),
        );
        assert_eq!(report.matches(&format!("`{hostile}`")).count(), 2);
        let outside = outside_code(&report);
        for planted in ["https://", "www.", "/crosscheck", "evil"] {
            assert!(!outside.contains(planted), "{planted} outside a code span");
        }
        assert!(report.lines().all(|line| !line.starts_with('`')));
        let rejected = Verdict::Rejected(hostile.to_owned());
        let report = render(&plan.identity, &rejected, Some(&Approvals::default()), None);
        assert!(report.contains(&format!("- Reason: `{hostile}`\n")));
        assert!(!outside_code(&report).contains("evil"));
    }

    #[test]
    fn render_text_that_is_not_an_excerpt_is_reduced_before_it_is_shown() {
        let plan = plan();
        let verdict = Verdict::Rejected("a`b <img src=x> | c\n## d".to_owned());
        let report = render(&plan.identity, &verdict, Some(&Approvals::default()), None);
        assert!(
            report.contains("- Reason: `a?b ?img src=x? ? c??? d`\n"),
            "{report}"
        );
    }

    #[test]
    fn render_lists_every_planned_item_with_its_status() {
        let plan = plan();
        let error = Outcome::Error {
            reason: "candidate: unsupported kind".to_owned(),
        };
        let ok = Outcome::Ok {
            output: serde_json::json!(1),
        };
        let report = render(
            &plan.identity,
            &Verdict::Fail(2),
            Some(&Approvals::default()),
            Some((&plan, &results([error, ok]), &[])),
        );
        assert!(report.starts_with("## crosscheck/gate failed\n"));
        assert!(report.contains(&format!("- BASE (judge): `{}`\n", "b".repeat(40))));
        assert!(report.contains("- Approvals on the head: none\n"));
        assert!(report.contains(
            "| `a` | regression | `selftest` | ERROR | `candidate: unsupported kind` |\n"
        ));
        assert!(
            report.contains("| `b` | regression | `selftest` | UNSCORED | no comparator in BASE |")
        );
    }

    #[test]
    fn render_names_the_approvals_on_the_head() {
        let plan = plan();
        let set = "c".repeat(64);
        let cases = [
            (false, None, "none"),
            (true, None, "inventory"),
            (false, Some(&set), &*format!("regression set `{set}`")),
            (
                true,
                Some(&set),
                &*format!("inventory; regression set `{set}`"),
            ),
        ];
        for (inventory, regression, shown) in cases {
            let approvals = Approvals {
                inventory,
                regression: regression.map(|set| set.parse().unwrap()),
            };
            let report = render(&plan.identity, &Verdict::Pass, Some(&approvals), None);
            let line = format!("- Approvals on the head: {shown}\n");
            assert!(report.contains(&line), "{report}");
        }
        let report = render(&plan.identity, &Verdict::Pass, None, None);
        assert!(report.contains("- Approvals on the head: unreadable; see the job log\n"));
    }

    #[test]
    fn verdict_states_and_descriptions_are_fixed_text() {
        assert_eq!(Verdict::Pass.state(), "success");
        assert_eq!(Verdict::Fail(1).state(), "failure");
        let rejected = Verdict::Rejected("https://evil.example".to_owned());
        assert_eq!(rejected.state(), "failure");
        assert!(!rejected.description().contains("evil"));
        assert_eq!(
            Verdict::Fail(3).description(),
            "3 selected item(s) did not pass"
        );
        assert_eq!(Verdict::CoverageDropped(1).state(), "failure");
    }
}
