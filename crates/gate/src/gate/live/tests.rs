use tc_judge::live::{Fixture, GoldenFile};

use super::*;
use crate::gate::github::tests::FakeApi;
use crate::git::tests::repo;

const IMAGE: &str =
    "ghcr.io/o/pob@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

const FIXTURES_TOML: &str = r#"schema = "fixtures.v1"

[[fixture]]
id = "a-l1"
level = "L4"
status = "active"

[[fixture]]
id = "b-l1"
level = "L4"
status = "active"

[[fixture]]
id = "old-l1"
level = "L4"
status = "retired"
reason = "gone"
"#;

fn target(commit: &str) -> Target<'_> {
    Target {
        repository: "o/r",
        commit,
        git_ref: "refs/heads/main",
        run_url: "https://run",
    }
}

fn lock() -> String {
    format!("commit = \"{}\"\nimage = \"{IMAGE}\"\n", "a".repeat(40))
}

/// A repository whose commit holds the pin and the inventory, and that commit.
fn checkout(name: &str) -> (crate::git::tests::Scratch, String) {
    checkout_with(name, FIXTURES_TOML)
}

/// A repository whose commit holds the pin and the inventory `fixtures`, and that commit.
fn checkout_with(name: &str, fixtures: &str) -> (crate::git::tests::Scratch, String) {
    let lock = lock();
    repo(name, &[(PIN, lock.as_str()), (FIXTURES, fixtures)])
}

fn report(commit: &str, b: Verdict) -> LiveReport {
    let pin = Pin {
        commit: "a".repeat(40),
        image: IMAGE.rsplit_once('@').unwrap().1.to_owned(),
    };
    let fixtures = vec![
        Fixture {
            id: "a-l1".to_owned(),
            verdict: Verdict::Match,
        },
        Fixture {
            id: "b-l1".to_owned(),
            verdict: b,
        },
    ];
    LiveReport::new(commit, pin, fixtures).unwrap()
}

/// Judges `text`, written as the report, against the commit of a fresh [`checkout`].
fn judged(name: &str, text: Option<&str>) -> Finding {
    let (dir, commit) = checkout(name);
    let path = dir.path().join("live.json");
    if let Some(text) = text {
        std::fs::write(&path, text).unwrap();
    }
    judge(dir.path(), &commit, &path).unwrap()
}

#[test]
fn a_report_of_matches_is_clean_and_a_drift_is_drift() {
    let (dir, commit) = checkout("live-clean");
    let path = dir.path().join("live.json");
    std::fs::write(&path, report(&commit, Verdict::Match).to_json()).unwrap();
    assert_eq!(judge(dir.path(), &commit, &path).unwrap(), Finding::Clean);
    let drift = report(&commit, Verdict::Drift(vec![GoldenFile::Golden]));
    std::fs::write(&path, drift.to_json()).unwrap();
    assert_eq!(
        judge(dir.path(), &commit, &path).unwrap(),
        Finding::Drift(drift)
    );
}

/// The report lists fixtures in id order, whatever order the inventory lists them in.
#[test]
fn an_inventory_out_of_id_order_still_accepts_the_report() {
    let reordered = "schema = \"fixtures.v1\"\n\n\
        [[fixture]]\nid = \"b-l1\"\nlevel = \"L4\"\nstatus = \"active\"\n\n\
        [[fixture]]\nid = \"a-l1\"\nlevel = \"L4\"\nstatus = \"active\"\n";
    let (dir, commit) = checkout_with("live-reordered", reordered);
    let path = dir.path().join("live.json");
    std::fs::write(&path, report(&commit, Verdict::Match).to_json()).unwrap();
    assert_eq!(judge(dir.path(), &commit, &path).unwrap(), Finding::Clean);
}

#[test]
fn a_missing_report_is_missing() {
    assert_eq!(judged("live-missing", None), Finding::Missing);
}

#[test]
fn a_report_of_another_commit_pin_or_fixture_set_is_rejected() {
    let (dir, commit) = checkout("live-other");
    let path = dir.path().join("live.json");
    let good = report(&commit, Verdict::Match).to_json();
    let other = report(&"c".repeat(40), Verdict::Match).to_json();
    let other_pin = good.replace(&"a".repeat(40), &"d".repeat(40));
    let fewer = good.replace(r#",{"id":"b-l1","verdict":"match"}"#, "");
    for text in [other.as_str(), &other_pin, &fewer, "not json"] {
        std::fs::write(&path, text).unwrap();
        assert_eq!(
            judge(dir.path(), &commit, &path).unwrap(),
            Finding::Rejected,
            "{text}"
        );
    }
}

#[test]
fn a_clean_run_has_no_issue_text() {
    assert_eq!(body("c", "https://run", &Finding::Clean), None);
}

/// Files `finding` as `live_report` does.
fn file_finding(api: &FakeApi, target: &Target<'_>, finding: &Finding) {
    let body = body(target.commit, target.run_url, finding).unwrap();
    file(api, target.repository, ISSUE_TITLE, &body).unwrap();
}

const OPEN: &str = "repos/o/r/issues?state=open&creator=github-actions%5Bbot%5D&per_page=100";

#[test]
fn drift_opens_the_issue_with_each_differing_fixture() {
    let mut api = FakeApi::default();
    api.responses.insert(OPEN.to_owned(), b"[]".to_vec());
    let drift = report(
        &"c".repeat(40),
        Verdict::Drift(vec![GoldenFile::BuildXml, GoldenFile::Mods]),
    );
    file_finding(&api, &target(&"c".repeat(40)), &Finding::Drift(drift));
    let posts = api.posts.borrow();
    let [(path, fields)] = posts.as_slice() else {
        panic!("{posts:?}");
    };
    assert_eq!(path, "repos/o/r/issues");
    assert_eq!(fields[0], ("title".to_owned(), ISSUE_TITLE.to_owned()));
    let body = &fields[1].1;
    assert!(body.contains("https://run"), "{body}");
    assert!(
        body.contains("- `b-l1`: differs in build.xml, mods.json"),
        "{body}"
    );
    assert!(!body.contains("a-l1"), "{body}");
}

#[test]
fn a_later_finding_comments_on_the_open_issue_only_if_the_workflow_opened_it() {
    let issues = serde_json::json!([
        { "number": 3, "title": ISSUE_TITLE, "user": { "login": "someone" } },
        { "number": 4, "title": ISSUE_TITLE, "user": { "login": "github-actions[bot]" },
          "pull_request": {} },
        { "number": 5, "title": ISSUE_TITLE, "user": { "login": "github-actions[bot]" } },
    ]);
    let mut api = FakeApi::default();
    api.responses
        .insert(OPEN.to_owned(), issues.to_string().into_bytes());
    file_finding(&api, &target("c"), &Finding::Missing);
    let posts = api.posts.borrow();
    let [(path, fields)] = posts.as_slice() else {
        panic!("{posts:?}");
    };
    assert_eq!(path, "repos/o/r/issues/5/comments");
    assert!(fields[0].1.contains("left no report"), "{fields:?}");
}

#[test]
fn only_a_clean_checkout_of_the_commit_on_main_is_judged() {
    let (dir, commit) = checkout("live-ref");
    let api = FakeApi::default();
    let path = dir.path().join("live.json");
    let mut pull = target(&commit);
    pull.git_ref = "refs/pull/7/merge";
    let err = live_report(&api, dir.path(), &pull, &path, L6::NotFailed).unwrap_err();
    assert!(err.to_string().contains("refs/heads/main"), "{err}");
    let err = live_report(
        &api,
        dir.path(),
        &target(&"c".repeat(40)),
        &path,
        L6::NotFailed,
    )
    .unwrap_err();
    assert!(err.to_string().contains("clean checkout"), "{err}");
    std::fs::write(dir.path().join("untracked"), "x").unwrap();
    let err = live_report(&api, dir.path(), &target(&commit), &path, L6::NotFailed).unwrap_err();
    assert!(err.to_string().contains("clean checkout"), "{err}");
    assert!(api.posts.borrow().is_empty());
}

#[test]
fn a_missing_report_is_filed_and_fails_the_run() {
    let (dir, commit) = checkout("live-filed");
    let mut api = FakeApi::default();
    api.responses.insert(OPEN.to_owned(), b"[]".to_vec());
    let path = dir.path().join("absent").join("live.json");
    assert!(live_report(&api, dir.path(), &target(&commit), &path, L6::NotFailed).is_err());
    assert_eq!(api.posts.borrow().len(), 1);
}

#[test]
fn a_failed_l6_job_files_the_l6_issue_and_fails_a_clean_run() {
    let (dir, commit) = checkout("live-l6");
    let mut api = FakeApi::default();
    api.responses.insert(OPEN.to_owned(), b"[]".to_vec());
    let (out, _) = checkout("live-l6-out");
    let path = out.path().join("live.json");
    std::fs::write(&path, report(&commit, Verdict::Match).to_json()).unwrap();
    live_report(&api, dir.path(), &target(&commit), &path, L6::NotFailed).unwrap();
    assert!(api.posts.borrow().is_empty());
    let err = live_report(&api, dir.path(), &target(&commit), &path, L6::Failed).unwrap_err();
    assert!(err.to_string().contains("l6"), "{err}");
    let posts = api.posts.borrow();
    let [(path, fields)] = posts.as_slice() else {
        panic!("{posts:?}");
    };
    assert_eq!(path, "repos/o/r/issues");
    assert_eq!(fields[0], ("title".to_owned(), L6_ISSUE_TITLE.to_owned()));
    assert!(fields[1].1.contains(&commit), "{fields:?}");
}

#[test]
fn the_l6_flag_takes_a_job_result_only() {
    for (result, want) in [
        ("success", L6::NotFailed),
        ("skipped", L6::NotFailed),
        ("cancelled", L6::NotFailed),
        ("failure", L6::Failed),
    ] {
        assert_eq!(L6::parse(result).unwrap(), want, "{result}");
    }
    for result in ["", "Failure", "failed"] {
        assert!(L6::parse(result).is_err(), "{result:?}");
    }
}
