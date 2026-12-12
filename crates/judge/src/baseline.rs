//! The committed baseline and the two-run ratchet: the regression rule, the baseline rule,
//! improvements, inventory changes and the approvals they need (docs/design/crosscheck.md §9.6,
//! §14.3).

use std::collections::{BTreeMap, BTreeSet};

use crate::Error;
use crate::inventory::{Change, InventoryDiff, ItemRef, Selection, Sha256};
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

/// The header line of the document whose sha256 is the regression-set hash.
pub const REGRESSION_HEADER: &str = "mode\tlevel\titem\tactor\tassertion\tbase\tstatus\n";

/// One regressed record: its BASE status, `PASS` or absent (`None`), and its status now, or
/// `None` if absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Regression {
    /// Its status in the BASE baseline.
    pub base: Option<Status>,
    /// Its status in the `regression` run.
    pub now: Option<Status>,
}

/// The regressions of a `regression` run, `production` records excepted: each BASE `PASS`
/// record that is now another status or absent, and each new record of an item that already
/// has BASE records in its mode whose status is not `PASS`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegressionSet {
    records: BTreeMap<RecordKey, Regression>,
}

impl RegressionSet {
    /// The regression rule over the BASE baseline and the `regression` run.
    ///
    /// Spec: crosscheck.md §9.6.
    #[must_use]
    pub fn new(base: &Records, regression: &Records) -> Self {
        let lost = base
            .iter()
            .filter(|(key, status)| *status == Status::Pass && key.mode != Mode::Production)
            .filter_map(|(key, base)| {
                let now = regression.get(key);
                let regressed = Regression {
                    base: Some(base),
                    now,
                };
                (now != Some(Status::Pass)).then(|| (key.clone(), regressed))
            });
        let tracked = tracked_items(base);
        let failing_new = new_keys(base, &tracked, regression)
            .filter(|(_, status)| *status != Status::Pass)
            .map(|(key, now)| {
                let regressed = Regression {
                    base: None,
                    now: Some(now),
                };
                (key.clone(), regressed)
            });
        Self {
            records: lost.chain(failing_new).collect(),
        }
    }

    /// The regressed records in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&RecordKey, Regression)> {
        self.records
            .iter()
            .map(|(key, regressed)| (key, *regressed))
    }

    /// Whether nothing regressed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The regression-set hash a regression approval binds to: the sha256 of
    /// [`REGRESSION_HEADER`] followed by one line per regressed record, in key order: its five
    /// key fields, its BASE status, then its status now, tab-separated, each status `ABSENT`
    /// where it has none.
    ///
    /// Spec: crosscheck.md §9.6, §14.3.
    #[must_use]
    pub fn hash(&self) -> Sha256 {
        let absent = |status: Option<Status>| status.map_or("ABSENT", Status::as_str);
        let mut document = String::from(REGRESSION_HEADER);
        for (key, regressed) in self.iter() {
            let statuses = format!("{}\t{}", absent(regressed.base), absent(regressed.now));
            push_line(&mut document, key, &statuses);
        }
        Sha256::of(document.as_bytes())
    }
}

/// The items, each in one mode, that have records in `base`, as their written fields.
fn tracked_items(base: &Records) -> BTreeSet<[&str; 3]> {
    base.iter().map(|(key, _)| item_fields(key)).collect()
}

fn item_fields(key: &RecordKey) -> [&str; 3] {
    [key.mode.as_str(), key.level.as_str(), key.item.as_str()]
}

/// The records of `regression` that `base` lacks, `production` ones excepted, for items in
/// `tracked`.
fn new_keys<'a>(
    base: &Records,
    tracked: &BTreeSet<[&str; 3]>,
    regression: &'a Records,
) -> impl Iterator<Item = (&'a RecordKey, Status)> {
    regression.iter().filter(move |(key, _)| {
        key.mode != Mode::Production
            && base.get(key).is_none()
            && tracked.contains(&item_fields(key))
    })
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
    /// The records whose scope changed under BASE's eval kinds: `Added` for a `regression`-run
    /// record of an item with no BASE records in its mode, `Retired` for a BASE baseline record
    /// whose item the `regression` run no longer selects. Neither is a regression.
    pub scope: BTreeMap<RecordKey, Change>,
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
    /// Inventory or scope changes without an inventory approval.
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
    /// New `PASS` records of items that already have BASE records in their mode: listed, never
    /// improvements, and needing no approval.
    pub new_passes: BTreeSet<RecordKey>,
    /// The inventory changes and the records they touch.
    pub changes: Changes,
    /// The baseline rule's result: the committed files that differ.
    pub stale_baseline: BTreeMap<String, FileProblem>,
}

impl Ratchet {
    /// Applies the regression and baseline rules to the runs, and lists the inventory changes
    /// `diff` and the scope changes with the records they touch. `runs` follows the
    /// scoring-policy contract of [`Runs`] and holds the records of the items in `selection`.
    ///
    /// Spec: crosscheck.md §9.6, §14.5.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] if `runs` does not match `selection` and `diff`: one run and two
    /// selections or the reverse, one run with inventory changes, or a record of an item its
    /// run did not select.
    pub fn evaluate(
        base: &Records,
        selection: &Selection,
        runs: &Runs,
        diff: InventoryDiff,
        committed: &BTreeMap<String, Vec<u8>>,
        kind: PrKind,
    ) -> Result<Self, Error> {
        check_runs(selection, runs, &diff)?;
        let regression = runs.regression();
        let (scope, in_scope) = scope(base, selection, regression)?;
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
            scope,
        };
        Ok(Self {
            regressions: RegressionSet::new(&in_scope, regression),
            improvements,
            new_passes: new_keys(base, &tracked_items(base), regression)
                .filter(|(_, status)| *status == Status::Pass)
                .map(|(key, _)| key.clone())
                .collect(),
            changes: match kind {
                PrKind::Ordinary => Changes::Inventory(set),
                PrKind::PinBump => Changes::NewPin(set),
            },
            stale_baseline: stale_files(committed, runs.proposed()),
        })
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
                (!self.changes.set().inventory.is_empty() || !self.changes.set().scope.is_empty())
                    && !approvals.inventory,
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

/// Checks that `runs` is what `selection` and `diff` call for.
fn check_runs(selection: &Selection, runs: &Runs, diff: &InventoryDiff) -> Result<(), Error> {
    let pairs = match (selection, runs) {
        (Selection::Once(items), Runs::Once(records)) if diff.is_empty() => vec![(items, records)],
        (
            Selection::Twice {
                regression,
                proposed,
            },
            Runs::Twice {
                regression: regression_records,
                proposed: proposed_records,
            },
        ) => vec![
            (regression, regression_records),
            (proposed, proposed_records),
        ],
        _ => {
            return Err(Error::invalid(
                "runs",
                "do not match the selection and diff",
            ));
        }
    };
    for (items, records) in pairs {
        let selected: BTreeSet<&ItemRef> = items.iter().collect();
        if let Some((key, _)) = records
            .iter()
            .find(|(key, _)| !selected.contains(&item_of(key)))
        {
            return Err(Error::invalid(
                "record of an unselected item",
                key.item.as_str(),
            ));
        }
    }
    Ok(())
}

/// The scope changes, and the BASE baseline records still in scope.
fn scope(
    base: &Records,
    selection: &Selection,
    regression: &Records,
) -> Result<(BTreeMap<RecordKey, Change>, Records), Error> {
    let selected: BTreeSet<&ItemRef> = selection.regression().iter().collect();
    let mut changes = BTreeMap::new();
    let mut in_scope = Records::default();
    for (key, status) in base.iter() {
        if selected.contains(&item_of(key)) {
            in_scope.insert(key.clone(), status)?;
        } else {
            changes.insert(key.clone(), Change::Retired);
        }
    }
    let tracked = tracked_items(base);
    let entered = regression.iter().filter(|(key, _)| {
        key.mode != Mode::Production
            && base.get(key).is_none()
            && !tracked.contains(&item_fields(key))
    });
    for (key, _) in entered {
        changes.insert(key.clone(), Change::Added);
    }
    Ok((changes, in_scope))
}

fn item_of(key: &RecordKey) -> ItemRef {
    ItemRef {
        level: key.level,
        id: key.item.clone(),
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
            let listed =
                statuses.regression != statuses.proposed || diff.items.contains_key(&item_of(key));
            listed.then(|| (key.clone(), statuses))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::tests::item_ref;
    use crate::inventory::{Aspect, ItemChange, PolicyFile};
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

    /// The items that have records in `records`.
    fn items(records: &Records) -> Vec<ItemRef> {
        let items: BTreeSet<ItemRef> = records.iter().map(|(key, _)| item_of(key)).collect();
        items.into_iter().collect()
    }

    /// The selection that `runs` answers: the items each run has records for.
    fn selection(runs: &Runs) -> Selection {
        match runs {
            Runs::Once(records) => Selection::Once(items(records)),
            Runs::Twice {
                regression,
                proposed,
            } => Selection::Twice {
                regression: items(regression),
                proposed: items(proposed),
            },
        }
    }

    /// Evaluates a pull request of `kind` whose runs selected the items they have records for.
    fn evaluate_as(
        base: &Records,
        runs: &Runs,
        diff: InventoryDiff,
        committed: &BTreeMap<String, Vec<u8>>,
        kind: PrKind,
    ) -> Ratchet {
        Ratchet::evaluate(base, &selection(runs), runs, diff, committed, kind).unwrap()
    }

    /// Evaluates an ordinary pull request whose committed baseline is up to date.
    fn evaluate(base: &Records, runs: &Runs, diff: InventoryDiff) -> Ratchet {
        evaluate_as(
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
            let lost = Regression {
                base: Some(Status::Pass),
                now,
            };
            assert_eq!(
                set.iter().collect::<Vec<_>>(),
                [(&life("a"), lost)],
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
        assert_eq!(empty.hash(), Sha256::of(REGRESSION_HEADER.as_bytes()));
        let base = records([(life("a"), Status::Pass), (life("b"), Status::Pass)]);
        let run = records([(life("a"), Status::Fail)]);
        let set = RegressionSet::new(&base, &run);
        let document = format!(
            "{REGRESSION_HEADER}oracle\tL4\ta\tplayer\t/Life\tPASS\tFAIL\n\
             oracle\tL4\tb\tplayer\t/Life\tPASS\tABSENT\n"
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
            scope: BTreeMap::new(),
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
    fn a_kind_added_to_base_lists_its_records_as_scope_and_needs_an_inventory_approval() {
        let base = records([(life("a"), Status::Pass)]);
        let both = records([(life("a"), Status::Pass), (life("k"), Status::Fail)]);
        let runs = Runs::Once(both);
        let ratchet = evaluate(&base, &runs, InventoryDiff::default());
        let scope = BTreeMap::from([(life("k"), Change::Added)]);
        assert_eq!(ratchet.changes.set().scope, scope);
        assert!(ratchet.regressions.is_empty() && ratchet.improvements.is_empty());
        assert_eq!(
            ratchet.blockers(&Approvals::default()),
            [Blocker::UnapprovedInventory]
        );
        let approved = Approvals {
            inventory: true,
            regression: None,
        };
        assert_eq!(ratchet.blockers(&approved), []);
    }

    #[test]
    fn a_kind_removed_from_base_leaves_scope_without_absent_regressions() {
        let base = records([(life("a"), Status::Pass), (life("k"), Status::Pass)]);
        let runs = Runs::Once(records([(life("a"), Status::Pass)]));
        let ratchet = evaluate(&base, &runs, InventoryDiff::default());
        let scope = BTreeMap::from([(life("k"), Change::Retired)]);
        assert_eq!(ratchet.changes.set().scope, scope);
        assert!(ratchet.regressions.is_empty());
        assert_eq!(
            ratchet.blockers(&Approvals::default()),
            [Blocker::UnapprovedInventory]
        );
        let selected_but_absent = Selection::Once(vec![item_ref("L4", "a"), item_ref("L4", "k")]);
        let committed = committed(runs.proposed());
        let kind = PrKind::Ordinary;
        let diff = InventoryDiff::default();
        let ratchet =
            Ratchet::evaluate(&base, &selected_but_absent, &runs, diff, &committed, kind).unwrap();
        assert!(ratchet.changes.set().scope.is_empty());
        let lost = Regression {
            base: Some(Status::Pass),
            now: None,
        };
        assert_eq!(
            ratchet.regressions.iter().collect::<Vec<_>>(),
            [(&life("k"), lost)]
        );
    }

    #[test]
    fn a_new_pass_of_a_tracked_item_is_listed_but_needs_no_approval() {
        let base = records([(life("a"), Status::Fail)]);
        let mana = key("oracle", "L4", "a", "player", "/Mana");
        let runs = Runs::Once(records([
            (life("a"), Status::Fail),
            (mana.clone(), Status::Pass),
        ]));
        let ratchet = evaluate(&base, &runs, InventoryDiff::default());
        assert_eq!(ratchet.new_passes, BTreeSet::from([mana]));
        assert!(ratchet.improvements.is_empty() && ratchet.regressions.is_empty());
        assert!(ratchet.changes.set().scope.is_empty());
        assert_eq!(ratchet.blockers(&Approvals::default()), []);
    }

    #[test]
    fn a_new_non_pass_of_a_tracked_item_is_a_regression_from_absent() {
        let base = records([(life("a"), Status::Pass)]);
        let extra = key("oracle", "L4", "a", "player", "/SkillDPS/#2");
        let runs = Runs::Once(records([
            (life("a"), Status::Pass),
            (extra.clone(), Status::Present),
        ]));
        let ratchet = evaluate(&base, &runs, InventoryDiff::default());
        let new = Regression {
            base: None,
            now: Some(Status::Present),
        };
        assert_eq!(
            ratchet.regressions.iter().collect::<Vec<_>>(),
            [(&extra, new)]
        );
        assert!(ratchet.changes.set().scope.is_empty() && ratchet.new_passes.is_empty());
        let document =
            format!("{REGRESSION_HEADER}oracle\tL4\ta\tplayer\t/SkillDPS/#2\tABSENT\tPRESENT\n");
        let hash = Sha256::of(document.as_bytes());
        assert_eq!(ratchet.regressions.hash(), hash);
        let inventory_only = Approvals {
            inventory: true,
            regression: None,
        };
        assert_eq!(
            ratchet.blockers(&inventory_only),
            [Blocker::UnapprovedRegressions]
        );
        let approved = Approvals {
            inventory: false,
            regression: Some(hash),
        };
        assert_eq!(ratchet.blockers(&approved), []);
    }

    #[test]
    fn a_new_mode_of_a_tracked_item_is_a_scope_change_not_a_regression() {
        let base = records([(life("a"), Status::Pass)]);
        let parser = key("parser", "L4", "a", "player", "/Life");
        let runs = Runs::Once(records([
            (life("a"), Status::Pass),
            (parser.clone(), Status::Fail),
        ]));
        let ratchet = evaluate(&base, &runs, InventoryDiff::default());
        assert!(ratchet.regressions.is_empty());
        let scope = BTreeMap::from([(parser, Change::Added)]);
        assert_eq!(ratchet.changes.set().scope, scope);
    }

    #[test]
    fn the_hash_tells_a_lost_pass_from_a_new_failure() {
        let run = records([(life("a"), Status::Fail)]);
        let lost = RegressionSet::new(&records([(life("a"), Status::Pass)]), &run);
        let tracked = records([(key("oracle", "L4", "a", "player", "/Mana"), Status::Fail)]);
        let new = RegressionSet::new(&tracked, &run);
        let now = |set: &RegressionSet| -> Vec<(RecordKey, Option<Status>)> {
            set.iter()
                .map(|(key, regressed)| (key.clone(), regressed.now))
                .collect()
        };
        assert_eq!(now(&lost), now(&new));
        let bases: Vec<Option<Status>> = new.iter().map(|(_, regressed)| regressed.base).collect();
        assert_eq!(bases, [None]);
        assert_ne!(lost.hash(), new.hash());
    }

    #[test]
    fn runs_that_do_not_match_the_selection_or_diff_are_rejected() {
        let a = records([(life("a"), Status::Pass)]);
        let once = Runs::Once(a.clone());
        let twice = Runs::Twice {
            regression: a.clone(),
            proposed: a.clone(),
        };
        let only_a = vec![item_ref("L4", "a")];
        let select_once = Selection::Once(only_a.clone());
        let select_twice = Selection::Twice {
            regression: only_a.clone(),
            proposed: only_a,
        };
        let changed = diff(&[("a", input_changed())]);
        let none = InventoryDiff::default();
        let cases = [
            (&select_once, &twice, &none),
            (&select_twice, &once, &none),
            (&select_once, &once, &changed),
            (&Selection::Once(vec![item_ref("L4", "b")]), &once, &none),
            (
                &Selection::Twice {
                    regression: vec![item_ref("L4", "a")],
                    proposed: vec![],
                },
                &twice,
                &none,
            ),
        ];
        for (selection, runs, diff) in cases {
            let result = Ratchet::evaluate(
                &a,
                selection,
                runs,
                diff.clone(),
                &committed(&a),
                PrKind::Ordinary,
            );
            assert!(
                matches!(result, Err(Error::Invalid { .. })),
                "{selection:?} {runs:?}"
            );
        }
        let ok = Ratchet::evaluate(
            &a,
            &select_twice,
            &twice,
            changed,
            &committed(&a),
            PrKind::Ordinary,
        );
        assert!(ok.is_ok());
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
        let ratchet = evaluate_as(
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
        let ratchet = evaluate_as(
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
