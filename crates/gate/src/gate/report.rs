//! `report.md`, the gate's verdict as Markdown for the job summary and the PR comment.
//!
//! Every string that came from the PR or the candidate is shown only inside an inline code span,
//! after fixed text, never at the start of a line. Code spans are not auto-linked, so a URL or an
//! approval-shaped command in a reason stays inert. Such strings are excerpts, which cannot hold a
//! backtick, `<`, `>`, `&` or `|`, so they cannot leave the span, open HTML or break the table.

use std::fmt::Write;

use tc_judge::baseline::{Approvals, Blocker};
use tc_judge::driver::identity::RunIdentity;
use tc_judge::driver::plan::{Plan, RunName};
use tc_judge::driver::{excerpt, is_excerpt};
use tc_judge::l4;

use super::corpus::Judged;
use super::ratchet::Ratcheted;
use crate::coverage_check::Delta;

/// The BASE build that judged: its sha256, and the BASE commit its checkout was verified at, if
/// it was.
#[derive(Debug, Clone, Copy)]
pub struct Judge<'a> {
    /// sha256 of the running BASE build, which holds the comparator.
    pub sha256: &'a str,
    /// The BASE commit the judge's checkout is at, once verified.
    pub base: Option<&'a str>,
}

/// What one planned item came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The BASE comparator passed the answer.
    Pass,
    /// The BASE comparator failed the answer, or BASE could not judge it; why, as fixed text and
    /// BASE's typed paths.
    Fail(String),
    /// The candidate gave no answer; its reason, an excerpt.
    Error(String),
}

impl From<Judged> for Status {
    fn from(judged: Judged) -> Self {
        match judged {
            Judged::Pass => Self::Pass,
            Judged::Fail(reason) => Self::Fail(reason),
        }
    }
}

/// A verified run, scored: the plan, the candidate that answered it, each item's status in plan
/// order, and the coverage deltas.
#[derive(Debug, Clone, Copy)]
pub struct Scored<'a> {
    /// The verified plan.
    pub plan: &'a Plan,
    /// sha256 of the candidate binary that answered.
    pub candidate_sha256: &'a str,
    /// One status per planned item but the L4 items, in plan order.
    pub statuses: &'a [Status],
    /// The ratchet over the L4 records.
    pub ratchet: &'a Ratcheted,
    /// The floored crates' coverage deltas.
    pub deltas: &'a [Delta],
}

/// What the gate decided about a verified or rejected run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Every selected item passed.
    Pass,
    /// This many selected items did not pass.
    Fail(usize),
    /// Every judged item passed, but the ratchet blocks the gate for these reasons.
    Blocked(Vec<Blocker>),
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
            Self::Fail(_) | Self::Blocked(_) | Self::CoverageDropped(_) | Self::Rejected(_) => {
                "failure"
            }
        }
    }

    /// The commit status description: fixed text and a count, nothing untrusted.
    #[must_use]
    pub fn description(&self) -> String {
        match self {
            Self::Pass => "every selected item passed".to_owned(),
            Self::Fail(count) => format!("{count} selected item(s) did not pass"),
            Self::Blocked(blockers) => {
                let reasons: Vec<&str> = blockers
                    .iter()
                    .map(|blocker| match blocker {
                        Blocker::StaleBaseline => "stale baseline",
                        Blocker::UnapprovedInventory => "unapproved inventory changes",
                        Blocker::UnapprovedRegressions => "unapproved regressions",
                    })
                    .collect();
                format!("blocked: {}", reasons.join(", "))
            }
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
/// be read, judged by `judge`. `run` is the scored run, if the results were verified.
#[must_use]
pub fn render(
    identity: &RunIdentity,
    verdict: &Verdict,
    approvals: Option<&Approvals>,
    judge: &Judge<'_>,
    run: Option<&Scored<'_>>,
) -> String {
    let mut out = String::new();
    let headline = match verdict {
        Verdict::Pass => "passed",
        Verdict::Fail(_) | Verdict::Blocked(_) | Verdict::CoverageDropped(_) => "failed",
        Verdict::Rejected(_) => "rejected the results",
    };
    let _ = writeln!(out, "## crosscheck/gate {headline}\n");
    let _ = writeln!(out, "- BASE (judge): {}", code(&identity.base_sha));
    let _ = write!(
        out,
        "- Comparator (BASE build) sha256: {}",
        code(judge.sha256)
    );
    let _ = match judge.base {
        Some(base) => writeln!(out, ", judge built from BASE {}", code(base)),
        None => writeln!(out, ", judge's checkout not verified as BASE"),
    };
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
    if let Some(run) = run {
        let _ = writeln!(out, "- Candidate sha256: {}", code(run.candidate_sha256));
        items(&mut out, run.plan, run.statuses);
        super::ratchet::render(&mut out, run.ratchet);
        coverage(&mut out, run.deltas);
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

fn items(out: &mut String, plan: &Plan, statuses: &[Status]) {
    if plan.items.is_empty() {
        let _ = writeln!(out, "\nNo items are selected.");
        return;
    }
    let _ = writeln!(out, "\n| Item | Run | Kind | Status | Reason |");
    let _ = writeln!(out, "|---|---|---|---|---|");
    let judged = plan.items.iter().filter(|item| item.kind != l4::KIND);
    for (item, status) in judged.zip(statuses) {
        let (status, reason) = match status {
            Status::Pass => ("PASS", String::new()),
            Status::Fail(reason) => ("FAIL", code(reason)),
            Status::Error(reason) => ("ERROR", code(reason)),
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

    const COMPARATOR: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// The judge `COMPARATOR`, verified at BASE `b…`.
    fn judge() -> Judge<'static> {
        Judge {
            sha256: COMPARATOR,
            base: Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
        }
    }

    /// Renders `plan()` scored with `statuses` by candidate `c…`, without coverage deltas.
    fn scored(verdict: &Verdict, statuses: &[Status]) -> String {
        let plan = plan();
        let candidate = "c".repeat(64);
        let ratchet = crate::gate::ratchet::tests::empty();
        let run = Scored {
            plan: &plan,
            candidate_sha256: &candidate,
            statuses,
            ratchet: &ratchet,
            deltas: &[],
        };
        let approvals = Approvals::default();
        render(
            &plan.identity,
            verdict,
            Some(&approvals),
            &judge(),
            Some(&run),
        )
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
        let statuses = [
            Status::Error(hostile.to_owned()),
            Status::Fail(hostile.to_owned()),
        ];
        let report = scored(&Verdict::Fail(2), &statuses);
        let plan = plan();
        assert_eq!(report.matches(&format!("`{hostile}`")).count(), 2);
        let outside = outside_code(&report);
        for planted in ["https://", "www.", "/crosscheck", "evil"] {
            assert!(!outside.contains(planted), "{planted} outside a code span");
        }
        assert!(report.lines().all(|line| !line.starts_with('`')));
        let rejected = Verdict::Rejected(hostile.to_owned());
        let approvals = Some(&Approvals::default());
        let report = render(&plan.identity, &rejected, approvals, &judge(), None);
        assert!(report.contains(&format!("- Reason: `{hostile}`\n")));
        assert!(!outside_code(&report).contains("evil"));
    }

    #[test]
    fn render_text_that_is_not_an_excerpt_is_reduced_before_it_is_shown() {
        let plan = plan();
        let verdict = Verdict::Rejected("a`b <img src=x> | c\n## d".to_owned());
        let approvals = Some(&Approvals::default());
        let report = render(&plan.identity, &verdict, approvals, &judge(), None);
        assert!(
            report.contains("- Reason: `a?b ?img src=x? ? c??? d`\n"),
            "{report}"
        );
    }

    #[test]
    fn render_lists_every_planned_item_with_its_status_and_names_the_comparator() {
        let statuses = [
            Status::Error("candidate: unsupported kind".to_owned()),
            Status::Fail("/sum FAIL".to_owned()),
        ];
        let report = scored(&Verdict::Fail(2), &statuses);
        assert!(report.starts_with("## crosscheck/gate failed\n"));
        assert!(report.contains(&format!("- BASE (judge): `{}`\n", "b".repeat(40))));
        assert!(report.contains(&format!(
            "- Comparator (BASE build) sha256: `{COMPARATOR}`, judge built from BASE `{}`\n",
            "b".repeat(40)
        )));
        let unverified = Judge {
            base: None,
            ..judge()
        };
        let unverified = render(&plan().identity, &Verdict::Pass, None, &unverified, None);
        assert!(unverified.contains(&format!(
            "- Comparator (BASE build) sha256: `{COMPARATOR}`, judge's checkout not verified as BASE\n"
        )));
        assert!(report.contains("- Approvals on the head: none\n"));
        assert!(report.contains(
            "| `a` | regression | `selftest` | ERROR | `candidate: unsupported kind` |\n"
        ));
        assert!(report.contains("| `b` | regression | `selftest` | FAIL | `/sum FAIL` |\n"));
        let passed = scored(&Verdict::Pass, &[Status::Pass, Status::Pass]);
        assert!(
            passed.contains("| `a` | regression | `selftest` | PASS |  |\n"),
            "{passed}"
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
            let report = render(
                &plan.identity,
                &Verdict::Pass,
                Some(&approvals),
                &judge(),
                None,
            );
            let line = format!("- Approvals on the head: {shown}\n");
            assert!(report.contains(&line), "{report}");
        }
        let report = render(&plan.identity, &Verdict::Pass, None, &judge(), None);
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
