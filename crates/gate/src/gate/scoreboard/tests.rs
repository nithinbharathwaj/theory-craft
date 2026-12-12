use tc_judge::driver::results::Outcome;

use super::*;
use crate::gate::github::tests::FakeApi;
use crate::gate::side::tests::l4_files;
use crate::git::tests::{repo, scratch};

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// A `score.v1` line of `commit`.
fn line(commit: &str) -> String {
    let comparator = "c".repeat(64);
    format!(
        "{{\"schema\":\"score.v1\",\"commit\":\"{commit}\",\"comparator\":\"{comparator}\",\"groups\":[]}}\n"
    )
}

/// A run of `main` at [`COMMIT`] in `o/r`.
const MAIN_RUN: Target<'static> = Target {
    repository: "o/r",
    commit: COMMIT,
    git_ref: "refs/heads/main",
};

/// A fake whose `history.jsonl` on the scoreboard branch holds `history` with blob sha `abc`.
fn with_history(history: &[u8]) -> FakeApi {
    let mut api = FakeApi::default();
    let file = serde_json::json!({
        "sha": "abc",
        "encoding": "base64",
        "content": base64::encode(history),
    });
    api.responses.insert(
        "repos/o/r/contents/history.jsonl?ref=scoreboard".to_owned(),
        file.to_string().into_bytes(),
    );
    api
}

#[test]
fn append_extends_the_history_on_the_scoreboard_branch() {
    let old = line(&"a".repeat(40));
    let api = with_history(old.as_bytes());
    let new = line(COMMIT);
    append(&api, &MAIN_RUN, new.as_bytes()).unwrap();
    let puts = api.puts.borrow();
    let [(path, body)] = puts.as_slice() else {
        panic!("{puts:?}");
    };
    assert_eq!(path, "repos/o/r/contents/history.jsonl");
    assert_eq!(body["branch"], "scoreboard");
    assert_eq!(body["sha"], "abc");
    let content = base64::decode(body["content"].as_str().unwrap()).unwrap();
    assert_eq!(content, format!("{old}{new}").into_bytes());
}

#[test]
fn append_creates_a_missing_history_without_a_blob_sha() {
    let api = FakeApi::default();
    append(&api, &MAIN_RUN, line(COMMIT).as_bytes()).unwrap();
    let puts = api.puts.borrow();
    assert_eq!(puts.len(), 1);
    assert!(puts[0].1.get("sha").is_none());
    let content = base64::decode(puts[0].1["content"].as_str().unwrap()).unwrap();
    assert_eq!(content, line(COMMIT).into_bytes());
}

#[test]
fn append_refuses_a_line_that_is_not_one_score_of_the_commit_and_writes_nothing() {
    let other = line(&"b".repeat(40));
    let two = format!("{}{}", line(COMMIT), line(COMMIT));
    let schema = line(COMMIT).replace("score.v1", "score.v2");
    let unended = line(COMMIT).trim_end().to_owned();
    for bad in [other, two, schema, unended, "{}\n".to_owned()] {
        let api = FakeApi::default();
        assert!(append(&api, &MAIN_RUN, bad.as_bytes()).is_err(), "{bad}");
        assert!(api.puts.borrow().is_empty());
    }
    let refused = [
        with_history(b"{}"),
        with_history(line(COMMIT).as_bytes()),
        with_history(b"not json\n"),
    ];
    for api in refused {
        assert!(append(&api, &MAIN_RUN, line(COMMIT).as_bytes()).is_err());
        assert!(api.puts.borrow().is_empty());
    }
    let branch = Target {
        git_ref: "refs/heads/feature",
        ..MAIN_RUN
    };
    let api = FakeApi::default();
    assert!(append(&api, &branch, line(COMMIT).as_bytes()).is_err());
    assert!(api.puts.borrow().is_empty());
}

#[test]
fn score_stages_the_commits_fixtures_and_counts_the_answers() {
    let files = l4_files();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let (checkout, commit) = repo("scoreboard-score", &files);
    let work = scratch("scoreboard-work");
    let work = work.path().join("w");
    let line = score(checkout.path(), &commit, &work, |inputs, items| {
        assert!(inputs.join("regression/l4/a/build.xml").is_file());
        assert!(!inputs.join("regression/l4/a/golden.json").exists());
        let entry = serde_json::json!({ "layers": [{ "mods": { "$t": "empty" } }] });
        let mods = serde_json::json!({ "enemy": entry, "player": entry });
        let output = serde_json::json!({ "output": { "Life": 11 }, "mods": mods });
        Ok(items
            .iter()
            .map(|item| ItemResult {
                id: item.id.clone(),
                outcome: Outcome::Ok {
                    output: output.clone(),
                },
            })
            .collect())
    })
    .unwrap();
    let json: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(json["schema"], "score.v1");
    assert_eq!(json["commit"], commit.as_str());
    let group = &json["groups"][0];
    assert_eq!(
        (&group["mode"], &group["level"]),
        (&"oracle".into(), &"L4".into())
    );
    let statuses = &group["statuses"];
    assert_eq!(
        (&statuses["PASS"], &statuses["FAIL"]),
        (&1.into(), &1.into()),
        "{line}"
    );
    assert_eq!(
        (&group["items"], &group["items_passing"]),
        (&1.into(), &0.into())
    );
}
