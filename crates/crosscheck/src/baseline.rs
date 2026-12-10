//! The committed baseline, the baseline rule and the regression rule with its regression-set
//! hash (docs/design/crosscheck.md §9.5, §9.6).

use std::collections::{BTreeMap, BTreeSet};

use crate::Error;
use crate::inventory::Sha256;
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

#[cfg(test)]
mod tests {
    use super::*;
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
