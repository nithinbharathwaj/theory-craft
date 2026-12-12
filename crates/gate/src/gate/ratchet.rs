//! The L4 records of a gate run and the ratchet over them (docs/design/crosscheck.md §9.6,
//! §14.2, job `evaluate`).
//!
//! BASE's side is read from the commit of the judge's own checkout, the PR's from the plan's
//! `proposed.json`. The selection is recomputed from the two inventories, and the plan must hold
//! exactly its items. Each run is scored by the BASE comparator: the `regression` run with BASE's
//! goldens, slices and scoring policy, the `proposed` run with the PR's.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use tc_judge::baseline::{self, Changes, FileProblem, PrKind, Ratchet, Runs};
use tc_judge::driver::kinds::Kinds;
use tc_judge::driver::plan::{Plan, PlanItem, RunName};
use tc_judge::driver::results::{ItemResult, Outcome, Results};
use tc_judge::driver::{excerpt, sha256_hex};
use tc_judge::inventory::{ItemRef, RunInputs, Selection, select};
use tc_judge::l4::{self, Applicability, Policy};
use tc_judge::records::{ItemId, RecordKey, Records, Status};

use super::plan::l4_items;
use super::read_file_capped;
use super::side::{PROPOSED_CAP, Side};

/// The L4 judgement of a gate run.
#[derive(Debug)]
pub struct Ratcheted {
    /// The ratchet over the L4 records.
    pub ratchet: Ratchet,
    /// The selected fixtures no slice gives an oracle record, in item order.
    pub unscored: Vec<ItemRef>,
}

/// Scores the L4 items of `plan`, whose file is `plan_file`, from `results`, and applies the
/// ratchet against BASE at `base` in the checkout `workspace`. The rejection reason is an
/// excerpt.
pub fn evaluate(
    workspace: &Path,
    plan_file: &Path,
    plan: &Plan,
    results: &Results,
) -> Result<Ratcheted, String> {
    scored(workspace, plan_file, plan, results).map_err(|err| excerpt(&format!("{err:#}")))
}

fn scored(workspace: &Path, plan_file: &Path, plan: &Plan, results: &Results) -> Result<Ratcheted> {
    let (base, _) = Side::read(workspace, &plan.identity.base_sha).context("BASE")?;
    let proposed = plan
        .proposed
        .as_deref()
        .context("the plan has no proposed.json")?;
    let proposed_file = plan_file.with_file_name("proposed.json");
    let bytes = read_file_capped(&proposed_file, PROPOSED_CAP)?;
    ensure!(
        sha256_hex(&bytes) == proposed,
        "proposed.json does not match the plan"
    );
    let pr = Side::from_proposed(&bytes).context("the PR side")?;
    let selection = select(&Kinds::builtin()?, &base.run_inputs(), &pr.run_inputs());
    let planned = l4_items(&selection);
    let in_plan: Vec<_> = plan.items.iter().filter(|i| i.kind == l4::KIND).collect();
    ensure!(
        in_plan.len() == planned.len() && in_plan.iter().zip(&planned).all(|(a, (b, _))| *a == b),
        "the plan's L4 items are not the inventories' selection"
    );
    let score = |run, side: &Side| -> Result<Records> {
        let items: Vec<_> = planned.iter().filter(|(item, _)| item.run == run).collect();
        run_records(side, &results.items, &items)
    };
    let runs = match &selection {
        Selection::Once(_) => Runs::Once(score(RunName::Regression, &base)?),
        Selection::Twice { .. } => Runs::Twice {
            regression: score(RunName::Regression, &base)?,
            proposed: score(RunName::Proposed, &pr)?,
        },
    };
    let kind = if base.pin() == pr.pin() {
        PrKind::Ordinary
    } else {
        PrKind::PinBump
    };
    let base_records = baseline::load(&base.baseline()).context("BASE's baseline")?;
    let diff = RunInputs::diff(&base.run_inputs(), &pr.run_inputs());
    let scored: BTreeSet<&ItemId> = match &runs {
        Runs::Once(records) => records.iter().map(|(key, _)| &key.item).collect(),
        Runs::Twice {
            regression,
            proposed,
        } => (regression.iter().chain(proposed.iter()))
            .map(|(key, _)| &key.item)
            .collect(),
    };
    let mut unscored: Vec<ItemRef> = (planned.iter())
        .map(|(_, fixture)| fixture)
        .filter(|fixture| !scored.contains(&fixture.id))
        .cloned()
        .collect();
    unscored.sort();
    unscored.dedup();
    let ratchet = Ratchet::evaluate(&base_records, &selection, &runs, diff, &pr.baseline(), kind)?;
    Ok(Ratcheted { ratchet, unscored })
}

/// The records of one run's `items` from `answers`, scored with `side`'s goldens, slices and
/// scoring policy.
pub(crate) fn run_records(
    side: &Side,
    answers: &[ItemResult],
    items: &[&(PlanItem, ItemRef)],
) -> Result<Records> {
    let mut records = Records::default();
    if items.is_empty() {
        return Ok(records);
    }
    let slices = side.slices()?;
    let tolerance = side.tolerance()?.context("no tolerance.toml")?;
    let closed = side.closed()?;
    let policy = Policy {
        tolerance: &tolerance,
        closed: &closed,
    };
    for (item, fixture) in items {
        let answer = answers.iter().find(|r| r.id == item.id);
        let output = match answer.map(|r| &r.outcome) {
            Some(Outcome::Ok { output }) => Some(output),
            Some(Outcome::Error { .. }) | None => None,
        };
        let applicability = Applicability::of(&fixture.id, &slices)?;
        let golden = side.golden(&fixture.id)?;
        let scored = l4::score(&fixture.id, &applicability, &golden, output, policy)
            .with_context(|| format!("scoring {}", excerpt(fixture.id.as_str())))?;
        for (key, status) in scored.iter() {
            records.insert(key.clone(), status)?;
        }
    }
    Ok(records)
}

/// The most entries a report list shows.
const LIST_CAP: usize = 50;

/// Appends the ratchet's findings to `out` as Markdown. Item ids and paths are code spans.
pub fn render(out: &mut String, judged: &Ratcheted) {
    let ratchet = &judged.ratchet;
    let regressions = &ratchet.regressions;
    let _ = writeln!(out, "\n### L4 records");
    if !regressions.is_empty() {
        let _ = writeln!(out, "\nRegressions, set hash `{}`:\n", regressions.hash());
        let lines = regressions.iter().map(|(key, r)| {
            let status = |s: Option<Status>| s.map_or("ABSENT", Status::as_str);
            format!("{}: {} → {}", record(key), status(r.base), status(r.now))
        });
        list(out, lines);
    }
    let improved = ratchet.improvements.len();
    let new = ratchet.new_passes.len();
    let _ = writeln!(
        out,
        "\n- Improvements: {improved}; new passing records: {new}"
    );
    let (heading, set) = match &ratchet.changes {
        Changes::Inventory(set) => ("Inventory changes", set),
        Changes::NewPin(set) => ("New-pin expectation changes", set),
    };
    let inventory = &set.inventory;
    if !inventory.is_empty() || !set.scope.is_empty() || !set.records.is_empty() {
        let _ = writeln!(out, "\n{heading}:\n");
        let data = (inventory.data.iter())
            .map(|(base, pr)| format!("game data: BASE `{base}`, PR `{pr}`"));
        let items = inventory.items.iter().map(|(item, change)| {
            format!("item {} {}: {change:?}", item.level, code(item.id.as_str()))
        });
        let slices = inventory
            .slices
            .iter()
            .map(|(name, change)| format!("slice {}: {change:?}", code(name.as_str())));
        let policy = (inventory.policy.iter())
            .map(|(file, change)| format!("policy {}: {change:?}", code(file.path())));
        let records = set.records.iter().map(|(key, statuses)| {
            let status = |s: Option<Status>| s.map_or("ABSENT", Status::as_str);
            let (was, now) = (status(statuses.regression), status(statuses.proposed));
            format!("record {}: regression {was}, proposed {now}", record(key))
        });
        let scope =
            (set.scope.iter()).map(|(key, change)| format!("scope {}: {change:?}", record(key)));
        list(
            out,
            data.chain(items)
                .chain(slices)
                .chain(policy)
                .chain(records)
                .chain(scope),
        );
    }
    if !judged.unscored.is_empty() {
        let _ = writeln!(out, "\nSelected fixtures with no oracle record:\n");
        list(
            out,
            (judged.unscored.iter())
                .map(|item| format!("{} {}", item.level, code(item.id.as_str()))),
        );
    }
    if !ratchet.stale_baseline.is_empty() {
        let _ = writeln!(out, "\nThe committed baseline is stale:\n");
        list(
            out,
            ratchet.stale_baseline.iter().map(|(path, problem)| {
                let problem = match problem {
                    FileProblem::Missing => "missing",
                    FileProblem::Unexpected => "unexpected",
                    FileProblem::Differs => "differs",
                };
                format!("{}: {problem}", code(path))
            }),
        );
    }
}

/// A bulleted list of at most [`LIST_CAP`] lines, then the count of the rest.
fn list(out: &mut String, lines: impl Iterator<Item = String>) {
    let mut count = 0_usize;
    for line in lines {
        if count < LIST_CAP {
            let _ = writeln!(out, "- {line}");
        }
        count += 1;
    }
    if count > LIST_CAP {
        let _ = writeln!(out, "- … and {} more", count - LIST_CAP);
    }
}

/// A record key as `mode level item actor assertion`, the item and assertion as code spans.
fn record(key: &RecordKey) -> String {
    format!(
        "{} {} {} {} {}",
        key.mode,
        key.level,
        code(key.item.as_str()),
        key.actor,
        code(key.assertion.as_str())
    )
}

/// An inline code span holding `text` as an excerpt.
fn code(text: &str) -> String {
    format!("`{}`", excerpt(text))
}

#[cfg(test)]
pub(crate) mod tests;
