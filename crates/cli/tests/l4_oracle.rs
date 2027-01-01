//! Every active L4 fixture through the candidate's `l4-oracle` answer and the judge's scoring,
//! as the gate runs them: the fixture's committed `build.xml` on the repository's game data,
//! scored against its goldens under the committed slices, tolerance and closed prefixes. Every
//! record must pass but those `tests/crosscheck/meta/pin_divergences.toml` lists, and the
//! committed baseline must hold exactly these records.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tc_cli::l4::Evaluator;
use tc_crosscheck::baseline;
use tc_crosscheck::compare::ClosedPrefixes;
use tc_crosscheck::l4::{Applicability, Golden, Policy, Slice, closed_prefixes, score};
use tc_crosscheck::pin_divergences::PinDivergences;
use tc_crosscheck::records::{ItemId, Records, Status};
use tc_crosscheck::tolerance::Tolerance;

const GOLDEN: &str = "tests/crosscheck/golden/L4";
const SLICES: &str = "tests/crosscheck/fixtures-inventory/slices";
const BASELINE: &str = "tests/crosscheck/baseline";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn text(path: &str) -> String {
    fs::read_to_string(repo().join(path)).unwrap()
}

/// The data directory, relative to the repository.
fn data_dir() -> String {
    tc_data::locked_data_path(&text(tc_data::POB_LOCK)).unwrap()
}

fn active_fixtures() -> Vec<String> {
    let inventory: toml::Table =
        toml::from_str(&text("tests/crosscheck/fixtures-inventory/fixtures.toml")).unwrap();
    inventory["fixture"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|fixture| fixture["status"].as_str() == Some("active"))
        .map(|fixture| fixture["id"].as_str().unwrap().to_owned())
        .collect()
}

fn slices() -> Vec<Slice> {
    let mut names: Vec<String> = fs::read_dir(repo().join(SLICES))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
        .iter()
        .filter_map(|file| {
            let name = file.strip_suffix(".toml").unwrap().parse().unwrap();
            Slice::parse(&name, &text(&format!("{SLICES}/{file}"))).unwrap()
        })
        .collect()
}

/// The records of fixture `id`, answered by `evaluator` and scored as the gate scores them: an
/// answer that fails scores every applicable record `ERROR`, and its reason is returned with them.
fn records(
    evaluator: &mut Evaluator,
    id: &str,
    slices: &[Slice],
    policy: Policy<'_>,
) -> (Records, Option<&'static str>) {
    let build = format!("{GOLDEN}/{id}/build.xml");
    let answer = evaluator.answer(&repo(), &build, Some(&data_dir()));
    let read = |file: &str| fs::read(repo().join(format!("{GOLDEN}/{id}/{file}"))).unwrap();
    let golden = Golden::parse(&read("golden.json"), &read("mods.json")).unwrap();
    let item: ItemId = id.parse().unwrap();
    let applicability = Applicability::of(&item, slices).unwrap();
    let records = score(&item, &applicability, &golden, answer.as_ref().ok(), policy).unwrap();
    (records, answer.err())
}

/// The committed baseline files, by path under [`BASELINE`].
fn committed_baseline() -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let Ok(modes) = fs::read_dir(repo().join(BASELINE)) else {
        return files;
    };
    for mode in modes {
        let mode = mode.unwrap();
        for file in fs::read_dir(mode.path()).unwrap() {
            let file = file.unwrap();
            let path = format!(
                "{}/{}",
                mode.file_name().into_string().unwrap(),
                file.file_name().into_string().unwrap()
            );
            files.insert(path, fs::read_to_string(file.path()).unwrap());
        }
    }
    files
}

/// Every active fixture's records pass, but the assertions the pin divergences list, each failing
/// on as many fixtures as listed, and the committed baseline holds exactly them. With
/// `TC_UPDATE_BASELINE=1` the test first writes the baseline: every record, scored as the gate
/// scores it, so a fixture the engine cannot answer is `ERROR` and the baseline still equals the
/// gate's `proposed` run.
#[test]
fn l4_oracle_every_active_fixture_passes_and_matches_the_baseline() {
    let tolerance = Tolerance::from_toml(&text("tests/crosscheck/tolerance.toml")).unwrap();
    let closed = closed_prefixes(&text("crates/core/stats/outputs.toml")).unwrap();
    let policy = Policy {
        tolerance: &tolerance,
        closed: &closed,
    };
    let slices = slices();
    let mut evaluator = Evaluator::default();
    let fixtures = active_fixtures();
    assert!(fixtures.len() > 50, "{} active fixtures", fixtures.len());
    let mut all = Records::default();
    let mut errors = Vec::new();
    for id in &fixtures {
        let (records, error) = records(&mut evaluator, id, &slices, policy);
        for (key, status) in records.iter() {
            all.insert(key.clone(), status).unwrap();
        }
        if let Some(reason) = error {
            errors.push((id.as_str(), reason));
        }
    }
    assert!(all.len() > 1000, "{} records", all.len());
    let expected = baseline::files(&all);
    if std::env::var_os("TC_UPDATE_BASELINE").is_some_and(|value| value == "1") {
        for (path, text) in &expected {
            let path = repo().join(BASELINE).join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }
    let failures = all
        .iter()
        .filter(|(_, status)| *status != Status::Pass)
        .map(|(key, status)| format!("{}: {status}", key.assertion));
    let known = PinDivergences::load(&repo()).unwrap();
    if let Err(drift) = known.check("l4.oracle").unwrap().verify(failures) {
        panic!("{drift}");
    }
    assert!(errors.is_empty(), "answer errors: {errors:#?}");
    assert!(
        committed_baseline() == expected,
        "the baseline is stale; run with TC_UPDATE_BASELINE=1"
    );
}

#[test]
fn l4_oracle_answer_with_a_perturbed_output_fails_its_record() {
    let tolerance = Tolerance::from_toml(&text("tests/crosscheck/tolerance.toml")).unwrap();
    let closed = ClosedPrefixes::default();
    let policy = Policy {
        tolerance: &tolerance,
        closed: &closed,
    };
    let id = "life-flat-warrior-l50";
    let build = format!("{GOLDEN}/{id}/build.xml");
    let mut answer = Evaluator::default()
        .answer(&repo(), &build, Some(&data_dir()))
        .unwrap();
    let life = answer["output"]["Life"].as_f64().unwrap();
    answer["output"]["Life"] = (life + 1.0).into();
    let read = |file: &str| fs::read(repo().join(format!("{GOLDEN}/{id}/{file}"))).unwrap();
    let golden = Golden::parse(&read("golden.json"), &read("mods.json")).unwrap();
    let item: ItemId = id.parse().unwrap();
    let applicability = Applicability::of(&item, &slices()).unwrap();
    let records = score(&item, &applicability, &golden, Some(&answer), policy).unwrap();
    let life: Vec<Status> = records
        .iter()
        .filter(|(key, _)| key.assertion.as_str() == "/Life")
        .map(|(_, status)| status)
        .collect();
    assert_eq!(life, [Status::Fail]);
}

#[test]
fn l4_oracle_answer_without_data_or_build_is_a_fixed_error() {
    let mut evaluator = Evaluator::default();
    let build = format!("{GOLDEN}/empty-warrior-l1/build.xml");
    let data = data_dir();
    let cases = [
        (build.as_str(), None, "no data directory"),
        (build.as_str(), Some("../data"), "data path is not relative"),
        (build.as_str(), Some("tests"), "data does not load"),
        ("missing.xml", Some(data.as_str()), "input unreadable"),
        (
            "/etc/passwd",
            Some(data.as_str()),
            "input path is not relative",
        ),
        (
            "harness/pob.lock.toml",
            Some(data.as_str()),
            "build.xml is rejected",
        ),
    ];
    for (input, data, message) in cases {
        assert_eq!(
            evaluator.answer(&repo(), input, data),
            Err(message),
            "{input} {data:?}"
        );
    }
}
