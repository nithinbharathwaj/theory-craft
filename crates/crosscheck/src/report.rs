//! The gate report: `report.json` and `report.md` from one evaluation's ratchet and attributions
//! (docs/design/crosscheck.md §9.8, §14.2).
//!
//! Both documents are a pure function of their inputs: no timestamps, and every list in key
//! order. Untrusted text reaches the markdown only through [`code`].

mod markdown;

pub use self::markdown::{MARKDOWN_BUDGET, MARKDOWN_ROWS, code};

use std::collections::BTreeMap;

use serde::Serialize;

use crate::Error;
use crate::attribution::{Attribution, Divergence, InstanceKey, Name, Trace};
use crate::baseline::{Approvals, Blocker, Changes, FileProblem, Ratchet, RunStatuses};
use crate::driver::{check_hex, excerpt};
use crate::inventory::{Aspect, Change, ItemChange, ItemRef, Sha256};
use crate::records::{Mode, RecordKey, Status};

/// The attributions of the failing fixtures, by mode and item.
pub type Attributions = BTreeMap<(Mode, ItemRef), Attribution>;

/// What the report is about and who judged it: the BASE and head commits and the comparator
/// build hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    base_sha: String,
    head_sha: String,
    comparator: Sha256,
}

impl Header {
    /// A header for BASE commit `base_sha` and head commit `head_sha`, each 40 lowercase hex
    /// digits, judged by the comparator build whose hash is `comparator`.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] for a commit that is not 40 lowercase hex digits.
    pub fn new(base_sha: &str, head_sha: &str, comparator: Sha256) -> Result<Self, Error> {
        check_hex("base_sha", base_sha, 40)?;
        check_hex("head_sha", head_sha, 40)?;
        Ok(Self {
            base_sha: base_sha.to_owned(),
            head_sha: head_sha.to_owned(),
            comparator,
        })
    }
}

/// One gate evaluation's report, ready to write as JSON or markdown.
#[derive(Clone, Debug)]
pub struct Report<'a> {
    header: &'a Header,
    ratchet: &'a Ratchet,
    blockers: Vec<Blocker>,
    attributions: &'a Attributions,
}

impl<'a> Report<'a> {
    /// The report of `ratchet` under `approvals`, with the attributions of its failing fixtures.
    #[must_use]
    pub fn new(
        header: &'a Header,
        ratchet: &'a Ratchet,
        approvals: &Approvals,
        attributions: &'a Attributions,
    ) -> Self {
        Self {
            header,
            ratchet,
            blockers: ratchet.blockers(approvals),
            attributions,
        }
    }

    /// `report.json`: pretty-printed, members in a fixed order, ending in a line feed.
    ///
    /// Spec: crosscheck.md §9.8.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "the report holds only strings, sequences, options and structs of them"
    )]
    pub fn to_json(&self) -> String {
        let set = self.ratchet.changes.set();
        let json = Json {
            schema: "report.v1",
            base_sha: &self.header.base_sha,
            head_sha: &self.header.head_sha,
            comparator: self.header.comparator.to_string(),
            verdict: self.verdict(),
            blockers: self.blockers.iter().map(|b| blocker(*b)).collect(),
            regressions: Regressions {
                hash: self.ratchet.regressions.hash().to_string(),
                records: (self.ratchet.regressions.iter())
                    .map(|(key, r)| With {
                        a: record(key),
                        b: Regressed {
                            base: status(r.base),
                            now: status(r.now),
                        },
                    })
                    .collect(),
            },
            improvements: self.ratchet.improvements.iter().map(record).collect(),
            new_passes: self.ratchet.new_passes.iter().map(record).collect(),
            changes: ChangesJson {
                group: group(&self.ratchet.changes),
                items: (set.inventory.items.iter())
                    .map(|(item, c)| {
                        let (change, aspects) = item_change(c);
                        With {
                            a: item_json(item),
                            b: ItemChangeJson { change, aspects },
                        }
                    })
                    .collect(),
                slices: (set.inventory.slices.iter())
                    .map(|(name, c)| With {
                        a: Named {
                            name: name.as_str(),
                        },
                        b: Changed { change: change(*c) },
                    })
                    .collect(),
                policy: (set.inventory.policy.iter())
                    .map(|(file, c)| With {
                        a: Named { name: file.path() },
                        b: Changed { change: change(*c) },
                    })
                    .collect(),
                records: run_statuses(&set.records),
                advisory: run_statuses(&set.advisory),
                scope: (set.scope.iter())
                    .map(|(key, c)| With {
                        a: record(key),
                        b: Changed { change: change(*c) },
                    })
                    .collect(),
            },
            stale_baseline: (self.ratchet.stale_baseline.iter())
                .map(|(path, p)| StaleJson {
                    path: excerpt(path),
                    problem: problem(*p),
                })
                .collect(),
            attribution: (self.attributions.iter())
                .map(|((mode, item), a)| attribution_json(*mode, item, a))
                .collect(),
        };
        // INVARIANT: strings, sequences, options and structs of them always serialize.
        let mut text = serde_json::to_string_pretty(&json).expect("the report serializes");
        text.push('\n');
        text
    }

    fn verdict(&self) -> &'static str {
        if self.blockers.is_empty() {
            "pass"
        } else {
            "fail"
        }
    }
}

fn status(status: Option<Status>) -> &'static str {
    status.map_or("ABSENT", Status::as_str)
}

fn blocker(blocker: Blocker) -> &'static str {
    match blocker {
        Blocker::StaleBaseline => "stale-baseline",
        Blocker::UnapprovedInventory => "unapproved-inventory",
        Blocker::UnapprovedRegressions => "unapproved-regressions",
    }
}

fn change(change: Change) -> &'static str {
    match change {
        Change::Added => "added",
        Change::Retired => "retired",
        Change::Changed => "changed",
    }
}

fn item_change(change: &ItemChange) -> (&'static str, Vec<&'static str>) {
    match change {
        ItemChange::Added => ("added", Vec::new()),
        ItemChange::Retired => ("retired", Vec::new()),
        ItemChange::Changed(aspects) => ("changed", aspects.iter().map(|a| aspect(*a)).collect()),
    }
}

fn aspect(aspect: Aspect) -> &'static str {
    match aspect {
        Aspect::Kind => "kind",
        Aspect::Input => "input",
        Aspect::Golden => "golden",
    }
}

fn problem(problem: FileProblem) -> &'static str {
    match problem {
        FileProblem::Missing => "missing",
        FileProblem::Unexpected => "unexpected",
        FileProblem::Differs => "differs",
    }
}

fn trace(trace: Trace) -> &'static str {
    match trace {
        Trace::Valid => "valid",
        Trace::Invalid => "invalid",
    }
}

fn group(changes: &Changes) -> &'static str {
    match changes {
        Changes::Inventory(_) => "inventory",
        Changes::NewPin(_) => "new-pin",
    }
}

#[derive(Serialize)]
struct Json<'a> {
    schema: &'static str,
    base_sha: &'a str,
    head_sha: &'a str,
    comparator: String,
    verdict: &'static str,
    blockers: Vec<&'static str>,
    regressions: Regressions<'a>,
    improvements: Vec<RecordJson<'a>>,
    new_passes: Vec<RecordJson<'a>>,
    changes: ChangesJson<'a>,
    stale_baseline: Vec<StaleJson>,
    attribution: Vec<AttributionJson<'a>>,
}

/// Two objects' members in one object.
#[derive(Serialize)]
struct With<A, B> {
    #[serde(flatten)]
    a: A,
    #[serde(flatten)]
    b: B,
}

#[derive(Serialize)]
struct Regressions<'a> {
    hash: String,
    records: Vec<With<RecordJson<'a>, Regressed>>,
}

#[derive(Serialize)]
struct Regressed {
    base: &'static str,
    now: &'static str,
}

#[derive(Serialize)]
struct ChangesJson<'a> {
    group: &'static str,
    items: Vec<With<ItemJson<'a>, ItemChangeJson>>,
    slices: Vec<With<Named<'a>, Changed>>,
    policy: Vec<With<Named<'a>, Changed>>,
    records: Vec<With<RecordJson<'a>, RunJson>>,
    advisory: Vec<With<RecordJson<'a>, RunJson>>,
    scope: Vec<With<RecordJson<'a>, Changed>>,
}

#[derive(Serialize)]
struct ItemChangeJson {
    change: &'static str,
    aspects: Vec<&'static str>,
}

#[derive(Serialize)]
struct Named<'a> {
    name: &'a str,
}

#[derive(Serialize)]
struct Changed {
    change: &'static str,
}

#[derive(Serialize)]
struct RunJson {
    regression: &'static str,
    proposed: &'static str,
}

#[derive(Serialize)]
struct StaleJson {
    path: String,
    problem: &'static str,
}

/// A record key as its five named fields.
#[derive(Serialize)]
pub(crate) struct RecordJson<'a> {
    mode: &'a str,
    level: &'a str,
    item: &'a str,
    actor: &'a str,
    assertion: &'a str,
}

pub(crate) fn record(key: &RecordKey) -> RecordJson<'_> {
    RecordJson {
        mode: key.mode.as_str(),
        level: key.level.as_str(),
        item: key.item.as_str(),
        actor: key.actor.as_str(),
        assertion: key.assertion.as_str(),
    }
}

#[derive(Serialize)]
struct ItemJson<'a> {
    level: &'a str,
    item: &'a str,
}

fn item_json(item: &ItemRef) -> ItemJson<'_> {
    ItemJson {
        level: item.level.as_str(),
        item: item.id.as_str(),
    }
}

fn run_statuses(records: &BTreeMap<RecordKey, RunStatuses>) -> Vec<With<RecordJson<'_>, RunJson>> {
    (records.iter())
        .map(|(key, s)| {
            let statuses = RunJson {
                regression: status(s.regression),
                proposed: status(s.proposed),
            };
            With {
                a: record(key),
                b: statuses,
            }
        })
        .collect()
}

#[derive(Serialize)]
struct AttributionJson<'a> {
    mode: &'static str,
    #[serde(flatten)]
    item: ItemJson<'a>,
    trace: &'static str,
    first: Option<DivergenceJson<'a>>,
    candidates: Vec<DivergenceJson<'a>>,
    unmatched_ours: Vec<String>,
    unmatched_pob: Vec<String>,
    unmapped: Vec<CandidatesJson<'a>>,
    unscored: Vec<UnscoredJson<'a>>,
}

#[derive(Serialize)]
struct DivergenceJson<'a> {
    pob: String,
    ours: String,
    actor: &'static str,
    boundary: &'static str,
    stages: Vec<&'a str>,
    paths: Vec<PathStatus<'a>>,
}

#[derive(Serialize)]
struct PathStatus<'a> {
    path: &'a str,
    status: &'static str,
}

#[derive(Serialize)]
struct CandidatesJson<'a> {
    actor: &'static str,
    path: &'a str,
    stages: Vec<&'a str>,
    pob_writers: &'a [String],
}

#[derive(Serialize)]
struct UnscoredJson<'a> {
    ours: String,
    path: &'a str,
    problem: String,
}

fn attribution_json<'a>(mode: Mode, item: &'a ItemRef, a: &'a Attribution) -> AttributionJson<'a> {
    let keys = |keys: &[InstanceKey]| keys.iter().map(ToString::to_string).collect();
    AttributionJson {
        mode: mode.as_str(),
        item: item_json(item),
        trace: trace(a.trace),
        first: a.first.as_ref().map(divergence_json),
        candidates: a.candidates.iter().map(divergence_json).collect(),
        unmatched_ours: keys(&a.unmatched_ours),
        unmatched_pob: keys(&a.unmatched_pob),
        unmapped: (a.unmapped.iter())
            .map(|c| CandidatesJson {
                actor: c.actor.as_str(),
                path: c.path.as_str(),
                stages: c.stages.iter().map(Name::as_str).collect(),
                pob_writers: &c.pob_writers,
            })
            .collect(),
        unscored: (a.unscored.iter())
            .map(|u| UnscoredJson {
                ours: u.ours.to_string(),
                path: u.path.as_str(),
                problem: u.kind.to_string(),
            })
            .collect(),
    }
}

fn divergence_json(d: &Divergence) -> DivergenceJson<'_> {
    DivergenceJson {
        pob: d.pob.to_string(),
        ours: d.ours.to_string(),
        actor: d.actor.as_str(),
        boundary: d.boundary.as_str(),
        stages: d.stages.iter().map(Name::as_str).collect(),
        paths: (d.paths.iter())
            .map(|(path, v)| PathStatus {
                path: path.as_str(),
                status: Status::from(*v).as_str(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_take_only_full_lowercase_commits() {
        let sha = "a".repeat(40);
        let digest = Sha256::of(b"comparator");
        assert!(Header::new(&sha, &sha, digest).is_ok());
        for bad in ["A".repeat(40), "a".repeat(39), "g".repeat(40)] {
            assert!(Header::new(&bad, &sha, digest).is_err(), "{bad}");
            assert!(Header::new(&sha, &bad, digest).is_err(), "{bad}");
        }
    }
}
