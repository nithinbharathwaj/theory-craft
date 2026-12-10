//! The committed baseline and the two-run ratchet: the regression rule, the baseline rule,
//! improvements, inventory changes and the approvals they need (docs/design/crosscheck.md §9.6,
//! §14.3).

use std::collections::{BTreeMap, BTreeSet};

use crate::Error;
use crate::inventory::{InventoryDiff, ItemRef, Sha256};
use crate::records::{Level, Mode, RecordKey, Records, Status, TSV_HEADER, push_line};

/// The baseline files of `records`: one canonical TSV document per mode and level that has
/// records, at `<mode>/<level>.tsv` under `tests/crosscheck/baseline/`. `production` records
/// never enter the baseline.
///
/// Spec: crosscheck.md §9.5, §9.6.
#[must_use]
pub fn files(records: &Records) -> BTreeMap<String, String> {
    let mut groups: BTreeMap<String, String> = BTreeMap::new();
    for (key, status) in records
        .iter()
        .filter(|(key, _)| key.mode != Mode::Production)
    {
        let document = groups
            .entry(path(key.mode, key.level))
            .or_insert_with(|| TSV_HEADER.to_owned());
        push_line(document, key, status.as_str());
    }
    groups
}

/// Reads a committed baseline: its files by path under `tests/crosscheck/baseline/`.
///
/// # Errors
///
/// [`Error::Invalid`] for a path other than `<mode>/<level>.tsv` with a mode other than
/// `production`, a file without records, or a
/// record whose mode or level differs from its file's; any error of [`Records::from_tsv`].
pub fn load(files: &BTreeMap<String, Vec<u8>>) -> Result<Records, Error> {
    let mut all = Records::default();
    for (path, bytes) in files {
        let (mode, level) = parse_path(path)?;
        let records = Records::from_tsv(bytes)?;
        if records.is_empty() {
            return Err(Error::invalid("empty baseline file", path));
        }
        for (key, status) in records.iter() {
            if key.mode != mode || key.level != level {
                return Err(Error::invalid("baseline record outside its file", path));
            }
            all.insert(key.clone(), status)?;
        }
    }
    Ok(all)
}

fn path(mode: Mode, level: Level) -> String {
    format!("{mode}/{level}.tsv")
}

fn parse_path(text: &str) -> Result<(Mode, Level), Error> {
    let invalid = || Error::invalid("baseline path", text);
    let (mode, file) = text.split_once('/').ok_or_else(invalid)?;
    let level = file.strip_suffix(".tsv").ok_or_else(invalid)?;
    let mode = match mode.parse() {
        Ok(Mode::Production) | Err(_) => return Err(invalid()),
        Ok(mode) => mode,
    };
    let level = level.parse().map_err(|_| invalid())?;
    Ok((mode, level))
}

/// Why a committed baseline file breaks the baseline rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileProblem {
    /// The `proposed` run has records for this file, and the pull request does not commit it.
    Missing,
    /// The pull request commits a file the `proposed` run has no records for.
    Unexpected,
    /// The committed bytes differ from the `proposed` run's.
    Differs,
}

/// The baseline rule: the committed files that are not exactly [`files`] of the `proposed` run,
/// by path as committed. A committed path is untrusted: show it only as an
/// [`excerpt`](crate::driver::excerpt). Empty when the baseline is up to date.
///
/// Spec: crosscheck.md §9.6.
#[must_use]
pub fn stale_files(
    committed: &BTreeMap<String, Vec<u8>>,
    proposed: &Records,
) -> BTreeMap<String, FileProblem> {
    let expected = files(proposed);
    let paths: BTreeSet<&String> = committed.keys().chain(expected.keys()).collect();
    paths
        .into_iter()
        .filter_map(|path| {
            let problem = match (committed.get(path), expected.get(path)) {
                (Some(bytes), Some(text)) if bytes.as_slice() == text.as_bytes() => return None,
                (Some(_), Some(_)) => FileProblem::Differs,
                (None, Some(_)) => FileProblem::Missing,
                (Some(_), None) => FileProblem::Unexpected,
                (None, None) => return None,
            };
            Some((path.clone(), problem))
        })
        .collect()
}

/// The records of both named runs. `Once` stands for both when the gate ran once.
///
/// The `regression` run's records must be scored with BASE's scoring policy and the `proposed`
/// run's with the pull request's (crosscheck §9.6), so a loosened policy never hides a
/// regression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Runs {
    /// The two runs were identical and ran once.
    Once(Records),
    /// The two runs.
    Twice {
        /// The `regression` run: BASE inputs.
        regression: Records,
        /// The `proposed` run: the pull request's inputs.
        proposed: Records,
    },
}

impl Runs {
    /// The `regression` run's records.
    #[must_use]
    pub fn regression(&self) -> &Records {
        match self {
            Self::Once(records)
            | Self::Twice {
                regression: records,
                ..
            } => records,
        }
    }

    /// The `proposed` run's records.
    #[must_use]
    pub fn proposed(&self) -> &Records {
        match self {
            Self::Once(records)
            | Self::Twice {
                proposed: records, ..
            } => records,
        }
    }
}

/// The regressions of a `regression` run: each BASE `PASS` record, other than a `production`
/// one, that is now another status, or absent (`None`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegressionSet {
    records: BTreeMap<RecordKey, Option<Status>>,
}

impl RegressionSet {
    /// The regression rule over the BASE baseline and the `regression` run.
    ///
    /// Spec: crosscheck.md §9.6.
    #[must_use]
    pub fn new(base: &Records, regression: &Records) -> Self {
        let records = base
            .iter()
            .filter(|(key, status)| *status == Status::Pass && key.mode != Mode::Production)
            .filter_map(|(key, _)| {
                let now = regression.get(key);
                (now != Some(Status::Pass)).then(|| (key.clone(), now))
            })
            .collect();
        Self { records }
    }

    /// The regressed records in key order, with their status now, or `None` if absent.
    pub fn iter(&self) -> impl Iterator<Item = (&RecordKey, Option<Status>)> {
        self.records.iter().map(|(key, now)| (key, *now))
    }

    /// Whether nothing regressed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The regression-set hash a regression approval binds to: the sha256 of [`TSV_HEADER`]
    /// followed by one TSV line per regressed record, in key order, its status the one now or
    /// `ABSENT`.
    ///
    /// Spec: crosscheck.md §9.6, §14.3.
    #[must_use]
    pub fn hash(&self) -> Sha256 {
        let mut document = String::from(TSV_HEADER);
        for (key, now) in self.iter() {
            push_line(&mut document, key, now.map_or("ABSENT", Status::as_str));
        }
        Sha256::of(document.as_bytes())
    }
}

/// A record whose statuses differ between the two runs, or whose item changed, with its status
/// in each run (`None` where absent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunStatuses {
    /// Its status in the `regression` run.
    pub regression: Option<Status>,
    /// Its status in the `proposed` run.
    pub proposed: Option<Status>,
}

/// The inventory changes of a pull request and the records they touch. Listed, never counted
/// as improvements.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeSet {
    /// The inventory changes.
    pub inventory: InventoryDiff,
    /// Every record of a changed item, and every record whose status differs between the runs
    /// or that only one run has, other than a `production` one.
    pub records: BTreeMap<RecordKey, RunStatuses>,
    /// The `production` records listed by the same rule: advisory only.
    pub advisory: BTreeMap<RecordKey, RunStatuses>,
}

/// Whether a pull request is a `pob-bump`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrKind {
    /// Any other pull request.
    Ordinary,
    /// A pin bump: new data and goldens, no engine code.
    PinBump,
}

/// How the report groups a [`ChangeSet`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Changes {
    /// Inventory changes of an ordinary pull request.
    Inventory(ChangeSet),
    /// The new-pin expectation changes of a pin bump, reported separately.
    NewPin(ChangeSet),
}

impl Changes {
    /// The change set, whatever its group.
    #[must_use]
    pub fn set(&self) -> &ChangeSet {
        match self {
            Self::Inventory(set) | Self::NewPin(set) => set,
        }
    }
}

/// The approval statuses on the exact head SHA (crosscheck §14.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Approvals {
    /// Whether the head carries an inventory approval.
    pub inventory: bool,
    /// The regression-set hash of the head's regression approval, if it has one.
    pub regression: Option<Sha256>,
}

/// Why the gate fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocker {
    /// The committed baseline is not the `proposed` run's records.
    StaleBaseline,
    /// Inventory changes without an inventory approval.
    UnapprovedInventory,
    /// Regressions without a regression approval for their regression-set hash.
    UnapprovedRegressions,
}

/// What the ratchet finds in one gate evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ratchet {
    /// The regression rule's result.
    pub regressions: RegressionSet,
    /// BASE records other than `PASS`, and other than `production` ones, that are `PASS` in the
    /// `regression` run.
    pub improvements: BTreeSet<RecordKey>,
    /// The inventory changes and the records they touch.
    pub changes: Changes,
    /// The baseline rule's result: the committed files that differ.
    pub stale_baseline: BTreeMap<String, FileProblem>,
}

impl Ratchet {
    /// Applies the regression and baseline rules to the runs, and lists the inventory changes
    /// `diff` with the records they touch. `runs` follows the scoring-policy contract of
    /// [`Runs`].
    ///
    /// Spec: crosscheck.md §9.6.
    #[must_use]
    pub fn evaluate(
        base: &Records,
        runs: &Runs,
        diff: InventoryDiff,
        committed: &BTreeMap<String, Vec<u8>>,
        kind: PrKind,
    ) -> Self {
        let regression = runs.regression();
        let improvements = regression
            .iter()
            .filter(|(key, status)| {
                key.mode != Mode::Production
                    && *status == Status::Pass
                    && base.get(key).is_some_and(|was| was != Status::Pass)
            })
            .map(|(key, _)| key.clone())
            .collect();
        let (advisory, records) = touched(runs, &diff)
            .into_iter()
            .partition(|(key, _)| key.mode == Mode::Production);
        let set = ChangeSet {
            inventory: diff,
            records,
            advisory,
        };
        Self {
            regressions: RegressionSet::new(base, regression),
            improvements,
            changes: match kind {
                PrKind::Ordinary => Changes::Inventory(set),
                PrKind::PinBump => Changes::NewPin(set),
            },
            stale_baseline: stale_files(committed, runs.proposed()),
        }
    }

    /// Why the gate fails under `approvals`; empty if it passes. The approvals are independent:
    /// an inventory approval never approves a regression.
    ///
    /// Spec: crosscheck.md §9.6, §14.3.
    #[must_use]
    pub fn blockers(&self, approvals: &Approvals) -> Vec<Blocker> {
        let regressions_approved = approvals.regression == Some(self.regressions.hash());
        [
            (Blocker::StaleBaseline, !self.stale_baseline.is_empty()),
            (
                Blocker::UnapprovedInventory,
                !self.changes.set().inventory.is_empty() && !approvals.inventory,
            ),
            (
                Blocker::UnapprovedRegressions,
                !self.regressions.is_empty() && !regressions_approved,
            ),
        ]
        .into_iter()
        .filter_map(|(blocker, blocks)| blocks.then_some(blocker))
        .collect()
    }
}

/// The records a [`ChangeSet`] lists.
fn touched(runs: &Runs, diff: &InventoryDiff) -> BTreeMap<RecordKey, RunStatuses> {
    let (regression, proposed) = (runs.regression(), runs.proposed());
    let keys: BTreeSet<&RecordKey> = regression
        .iter()
        .chain(proposed.iter())
        .map(|(key, _)| key)
        .collect();
    keys.into_iter()
        .filter_map(|key| {
            let statuses = RunStatuses {
                regression: regression.get(key),
                proposed: proposed.get(key),
            };
            let item = ItemRef {
                level: key.level,
                id: key.item.clone(),
            };
            let listed = statuses.regression != statuses.proposed || diff.items.contains_key(&item);
            listed.then(|| (key.clone(), statuses))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::tests::item_ref;
    use crate::inventory::{Aspect, Change, ItemChange, PolicyFile};
    use crate::records::tests::{key, records};

    fn life(item: &str) -> RecordKey {
        key("oracle", "L4", item, "player", "/Life")
    }

    fn committed(records: &Records) -> BTreeMap<String, Vec<u8>> {
        files(records)
            .into_iter()
            .map(|(path, text)| (path, text.into_bytes()))
            .collect()
    }

    fn diff(items: &[(&str, ItemChange)]) -> InventoryDiff {
        InventoryDiff {
            items: items
                .iter()
                .map(|(id, change)| (item_ref("L4", id), change.clone()))
                .collect(),
            ..InventoryDiff::default()
        }
    }

    fn input_changed() -> ItemChange {
        ItemChange::Changed(BTreeSet::from([Aspect::Input]))
    }

    /// Evaluates an ordinary pull request whose committed baseline is up to date.
    fn evaluate(base: &Records, runs: &Runs, diff: InventoryDiff) -> Ratchet {
        Ratchet::evaluate(
            base,
            runs,
            diff,
            &committed(runs.proposed()),
            PrKind::Ordinary,
        )
    }

    #[test]
    fn every_non_pass_status_and_absence_after_a_base_pass_is_a_regression() {
        let cases = [
            Some(Status::Fail),
            Some(Status::Missing),
            Some(Status::Present),
            Some(Status::Skip),
            Some(Status::Excluded),
            Some(Status::Divergence),
            Some(Status::Error),
            None,
        ];
        let base = records([(life("a"), Status::Pass)]);
        for now in cases {
            let run = records(now.map(|status| (life("a"), status)));
            let set = RegressionSet::new(&base, &run);
            assert_eq!(
                set.iter().collect::<Vec<_>>(),
                [(&life("a"), now)],
                "{now:?}"
            );
        }
    }

    #[test]
    fn only_a_base_pass_can_regress() {
        let cases = [
            (Some(Status::Pass), Some(Status::Pass)),
            (Some(Status::Fail), Some(Status::Error)),
            (Some(Status::Error), None),
            (None, Some(Status::Fail)),
        ];
        for (was, now) in cases {
            let base = records(was.map(|status| (life("a"), status)));
            let run = records(now.map(|status| (life("a"), status)));
            assert!(
                RegressionSet::new(&base, &run).is_empty(),
                "{was:?} -> {now:?}"
            );
        }
    }

    #[test]
    fn production_records_never_regress_nor_enter_the_baseline() {
        let production = key("production", "L4", "a", "player", "/Life");
        let base = records([
            (life("a"), Status::Pass),
            (production.clone(), Status::Pass),
        ]);
        let cases = [
            (Some(Status::Fail), Some(Status::Fail)),
            (Some(Status::Fail), None),
            (Some(Status::Pass), Some(Status::Error)),
        ];
        for (oracle_now, production_now) in cases {
            let run = records(
                [
                    (life("a"), oracle_now),
                    (production.clone(), production_now),
                ]
                .into_iter()
                .filter_map(|(key, now)| Some((key, now?))),
            );
            let set = RegressionSet::new(&base, &run);
            let only_oracle = RegressionSet::new(&records([(life("a"), Status::Pass)]), &run);
            assert_eq!(set, only_oracle, "{oracle_now:?} {production_now:?}");
            assert_eq!(set.hash(), only_oracle.hash());
            assert!(set.iter().all(|(key, _)| key.mode != Mode::Production));
        }
        assert_eq!(files(&base).keys().collect::<Vec<_>>(), ["oracle/L4.tsv"]);
        let mut with_production = committed(&base);
        let production_file = format!("{TSV_HEADER}production\tL4\ta\tplayer\t/Life\tPASS\n");
        with_production.insert("production/L4.tsv".to_owned(), production_file.into_bytes());
        let unexpected =
            BTreeMap::from([("production/L4.tsv".to_owned(), FileProblem::Unexpected)]);
        assert_eq!(stale_files(&with_production, &base), unexpected);
    }

    #[test]
    fn regression_set_hash_covers_exactly_the_regressed_records_and_their_status_now() {
        let empty = RegressionSet::default();
        assert_eq!(empty.hash(), Sha256::of(TSV_HEADER.as_bytes()));
        let base = records([(life("a"), Status::Pass), (life("b"), Status::Pass)]);
        let run = records([(life("a"), Status::Fail)]);
        let set = RegressionSet::new(&base, &run);
        let document = format!(
            "{TSV_HEADER}oracle\tL4\ta\tplayer\t/Life\tFAIL\noracle\tL4\tb\tplayer\t/Life\tABSENT\n"
        );
        assert_eq!(set.hash(), Sha256::of(document.as_bytes()));
        let wider_base = records([
            (life("a"), Status::Pass),
            (life("b"), Status::Pass),
            (life("c"), Status::Fail),
        ]);
        let rerun = records([(life("a"), Status::Fail), (life("c"), Status::Pass)]);
        assert_eq!(RegressionSet::new(&wider_base, &rerun).hash(), set.hash());
        let other_status = records([(life("a"), Status::Error)]);
        assert_ne!(RegressionSet::new(&base, &other_status).hash(), set.hash());
    }

    #[test]
    fn an_inventory_approval_does_not_approve_a_regression() {
        let base = records([(life("a"), Status::Pass)]);
        let runs = Runs::Twice {
            regression: records([(life("a"), Status::Fail)]),
            proposed: records([(life("a"), Status::Fail), (life("c"), Status::Pass)]),
        };
        let ratchet = evaluate(&base, &runs, diff(&[("c", ItemChange::Added)]));
        let hash = ratchet.regressions.hash();
        let cases = [
            (
                false,
                None,
                vec![Blocker::UnapprovedInventory, Blocker::UnapprovedRegressions],
            ),
            (true, None, vec![Blocker::UnapprovedRegressions]),
            (
                true,
                Some(Sha256::of(b"other set")),
                vec![Blocker::UnapprovedRegressions],
            ),
            (false, Some(hash), vec![Blocker::UnapprovedInventory]),
            (true, Some(hash), vec![]),
        ];
        for (inventory, regression, expected) in cases {
            let approvals = Approvals {
                inventory,
                regression,
            };
            assert_eq!(ratchet.blockers(&approvals), expected, "{approvals:?}");
        }
    }

    #[test]
    fn an_approved_inventory_change_is_listed_and_never_an_improvement() {
        let base = records([(life("a"), Status::Fail)]);
        let runs = Runs::Twice {
            regression: records([(life("a"), Status::Fail)]),
            proposed: records([(life("a"), Status::Pass), (life("c"), Status::Pass)]),
        };
        let inventory = diff(&[("a", input_changed()), ("c", ItemChange::Added)]);
        let ratchet = evaluate(&base, &runs, inventory.clone());
        assert!(ratchet.improvements.is_empty());
        let listed = |regression, proposed| RunStatuses {
            regression,
            proposed,
        };
        let expected = ChangeSet {
            inventory,
            records: BTreeMap::from([
                (life("a"), listed(Some(Status::Fail), Some(Status::Pass))),
                (life("c"), listed(None, Some(Status::Pass))),
            ]),
            advisory: BTreeMap::new(),
        };
        assert_eq!(ratchet.changes, Changes::Inventory(expected));
        let approved = Approvals {
            inventory: true,
            regression: None,
        };
        assert_eq!(ratchet.blockers(&approved), []);
    }

    #[test]
    fn a_same_id_input_change_reports_both_records() {
        let setup = key("oracle", "L4", "a", "player", "setup-mods");
        let base = records([(life("a"), Status::Pass), (setup.clone(), Status::Pass)]);
        let runs = Runs::Twice {
            regression: base.clone(),
            proposed: records([(life("a"), Status::Fail), (setup.clone(), Status::Pass)]),
        };
        let ratchet = evaluate(&base, &runs, diff(&[("a", input_changed())]));
        let both = |regression, proposed| RunStatuses {
            regression: Some(regression),
            proposed: Some(proposed),
        };
        let records = BTreeMap::from([
            (life("a"), both(Status::Pass, Status::Fail)),
            (setup, both(Status::Pass, Status::Pass)),
        ]);
        assert_eq!(ratchet.changes.set().records, records);
        assert!(ratchet.regressions.is_empty());
    }

    #[test]
    fn engine_improvements_on_unchanged_inputs_are_counted() {
        let base = records([(life("a"), Status::Fail), (life("b"), Status::Pass)]);
        let runs = Runs::Once(records([
            (life("a"), Status::Pass),
            (life("b"), Status::Pass),
            (life("n"), Status::Pass),
        ]));
        let ratchet = evaluate(&base, &runs, InventoryDiff::default());
        assert_eq!(ratchet.improvements, BTreeSet::from([life("a")]));
    }

    #[test]
    fn production_records_are_never_improvements_and_only_advisory_changes() {
        let production = |item: &str| key("production", "L4", item, "player", "/Life");
        let base = records([(life("a"), Status::Fail), (production("a"), Status::Fail)]);
        let runs = Runs::Twice {
            regression: records([(life("a"), Status::Pass), (production("a"), Status::Pass)]),
            proposed: records([
                (life("a"), Status::Pass),
                (production("a"), Status::Error),
                (production("c"), Status::Pass),
            ]),
        };
        let ratchet = evaluate(&base, &runs, diff(&[("c", ItemChange::Added)]));
        assert_eq!(ratchet.improvements, BTreeSet::from([life("a")]));
        let set = ratchet.changes.set();
        assert!(set.records.is_empty());
        let listed = |regression, proposed| RunStatuses {
            regression,
            proposed,
        };
        let advisory = BTreeMap::from([
            (
                production("a"),
                listed(Some(Status::Pass), Some(Status::Error)),
            ),
            (production("c"), listed(None, Some(Status::Pass))),
        ]);
        assert_eq!(set.advisory, advisory);
        assert!(ratchet.regressions.is_empty());
    }

    #[test]
    fn a_loosened_policy_does_not_hide_a_regression() {
        let base = records([(life("a"), Status::Pass)]);
        // The regression run is scored with BASE's tolerance, the proposed run with the looser one.
        let runs = Runs::Twice {
            regression: records([(life("a"), Status::Fail)]),
            proposed: records([(life("a"), Status::Pass)]),
        };
        let inventory = InventoryDiff {
            policy: BTreeMap::from([(PolicyFile::Tolerance, Change::Changed)]),
            ..InventoryDiff::default()
        };
        let ratchet = evaluate(&base, &runs, inventory);
        let inventory_only = Approvals {
            inventory: true,
            regression: None,
        };
        assert_eq!(
            ratchet.blockers(&inventory_only),
            [Blocker::UnapprovedRegressions]
        );
        assert_eq!(
            ratchet.blockers(&Approvals::default()),
            [Blocker::UnapprovedInventory, Blocker::UnapprovedRegressions]
        );
    }

    #[test]
    fn a_regressed_item_that_is_itself_an_inventory_change_still_needs_a_regression_approval() {
        let base = records([(life("a"), Status::Pass)]);
        let inventory_only = Approvals {
            inventory: true,
            regression: None,
        };
        let cases = [
            (ItemChange::Retired, records([])),
            (input_changed(), records([(life("a"), Status::Pass)])),
        ];
        for (change, proposed) in cases {
            let runs = Runs::Twice {
                regression: records([(life("a"), Status::Fail)]),
                proposed,
            };
            let ratchet = evaluate(&base, &runs, diff(&[("a", change.clone())]));
            assert_eq!(
                ratchet.blockers(&inventory_only),
                [Blocker::UnapprovedRegressions],
                "{change:?}"
            );
        }
    }

    #[test]
    fn the_single_run_shortcut_stands_for_both_runs() {
        let base = records([(life("a"), Status::Pass), (life("b"), Status::Fail)]);
        let runs = Runs::Once(base.clone());
        assert_eq!(runs.regression(), runs.proposed());
        let ratchet = evaluate(&base, &runs, InventoryDiff::default());
        assert_eq!(ratchet.changes, Changes::Inventory(ChangeSet::default()));
        assert!(ratchet.regressions.is_empty() && ratchet.improvements.is_empty());
        assert_eq!(ratchet.blockers(&Approvals::default()), []);
    }

    #[test]
    fn stale_files_lists_missing_unexpected_and_differing_files() {
        let proposed = records([
            (life("a"), Status::Pass),
            (key("parser", "L1", "line", "-", "parse"), Status::Fail),
        ]);
        let mut stale = committed(&records([(life("a"), Status::Fail)]));
        stale.insert("injected/L4.tsv".to_owned(), TSV_HEADER.as_bytes().to_vec());
        stale.insert("<x>/L4.tsv".to_owned(), Vec::new());
        let expected = BTreeMap::from([
            ("<x>/L4.tsv".to_owned(), FileProblem::Unexpected),
            ("injected/L4.tsv".to_owned(), FileProblem::Unexpected),
            ("oracle/L4.tsv".to_owned(), FileProblem::Differs),
            ("parser/L1.tsv".to_owned(), FileProblem::Missing),
        ]);
        assert_eq!(stale_files(&stale, &proposed), expected);
        assert!(stale_files(&committed(&proposed), &proposed).is_empty());
    }

    #[test]
    fn a_stale_committed_baseline_blocks_whatever_the_approvals() {
        let proposed = records([(life("a"), Status::Pass)]);
        let stale = committed(&records([(life("a"), Status::Fail)]));
        let runs = Runs::Once(proposed.clone());
        let ratchet = Ratchet::evaluate(
            &proposed,
            &runs,
            InventoryDiff::default(),
            &stale,
            PrKind::Ordinary,
        );
        let differs = BTreeMap::from([("oracle/L4.tsv".to_owned(), FileProblem::Differs)]);
        assert_eq!(ratchet.stale_baseline, differs);
        let all = Approvals {
            inventory: true,
            regression: Some(ratchet.regressions.hash()),
        };
        assert_eq!(ratchet.blockers(&all), [Blocker::StaleBaseline]);
    }

    #[test]
    fn a_pin_bump_reports_its_changes_as_new_pin_expectations() {
        let base = records([(life("a"), Status::Pass)]);
        let runs = Runs::Twice {
            regression: base.clone(),
            proposed: records([(life("a"), Status::Fail)]),
        };
        let golden = ItemChange::Changed(BTreeSet::from([Aspect::Golden]));
        let inventory = diff(&[("a", golden)]);
        let ratchet = Ratchet::evaluate(
            &base,
            &runs,
            inventory,
            &committed(runs.proposed()),
            PrKind::PinBump,
        );
        assert!(matches!(&ratchet.changes, Changes::NewPin(set) if set.records.len() == 1));
        assert!(ratchet.regressions.is_empty() && ratchet.improvements.is_empty());
    }

    #[test]
    fn baseline_files_split_by_mode_and_level_and_load_back() {
        let all = records([
            (life("a"), Status::Pass),
            (key("oracle", "L0", "moddb#1", "-", "result"), Status::Error),
            (key("parser", "L4", "a", "player", "/Life"), Status::Fail),
        ]);
        let written = files(&all);
        let paths: Vec<&str> = written.keys().map(String::as_str).collect();
        assert_eq!(paths, ["oracle/L0.tsv", "oracle/L4.tsv", "parser/L4.tsv"]);
        assert_eq!(
            written["oracle/L4.tsv"],
            format!("{TSV_HEADER}oracle\tL4\ta\tplayer\t/Life\tPASS\n")
        );
        assert_eq!(load(&committed(&all)).unwrap(), all);
    }

    #[test]
    fn misplaced_or_malformed_baseline_files_are_rejected() {
        let line = "oracle\tL4\ta\tplayer\t/Life\tPASS\n";
        let file = format!("{TSV_HEADER}{line}");
        let cases = [
            ("oracle/L4.txt", file.clone(), "baseline path"),
            ("oracle", file.clone(), "baseline path"),
            ("Oracle/L4.tsv", file.clone(), "baseline path"),
            ("oracle/L9.tsv", file.clone(), "baseline path"),
            ("oracle/x/L4.tsv", file.clone(), "baseline path"),
            (
                "oracle/L5.tsv",
                file.clone(),
                "baseline record outside its file",
            ),
            (
                "parser/L4.tsv",
                file.clone(),
                "baseline record outside its file",
            ),
            (
                "oracle/L4.tsv",
                TSV_HEADER.to_owned(),
                "empty baseline file",
            ),
            ("oracle/L4.tsv", line.to_owned(), "TSV header"),
            (
                "production/L4.tsv",
                file.replace("oracle", "production"),
                "baseline path",
            ),
        ];
        for (path, text, field) in cases {
            let files = BTreeMap::from([(path.to_owned(), text.into_bytes())]);
            let err = load(&files).unwrap_err();
            assert!(
                matches!(&err, Error::Invalid { field: f, .. } if *f == field),
                "{path}: {err}"
            );
        }
    }
}
