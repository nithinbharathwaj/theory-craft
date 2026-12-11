use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use tc_crosscheck::baseline::{Blocker, ChangeSet, Changes, Ratchet, RegressionSet};
use tc_crosscheck::records::Records;

use super::*;
use crate::gate::github::tests::FakeApi;

const REPO: &str = "owner/theory-craft";

fn sha(c: char) -> String {
    c.to_string().repeat(40)
}

fn hash(c: char) -> String {
    c.to_string().repeat(64)
}

/// Serves comment `id` on PR `pr` of the test repository, by `login`, never edited. Its
/// `updated_at` is later than `created_at`, as after a reaction, which is not an edit.
pub(crate) fn serve_comment(api: &mut FakeApi, id: u64, pr: u64, login: &str, body: &str) {
    serve_comment_edited(api, id, pr, login, body, None);
}

/// Serves comment `id` and its node, with `lastEditedAt` set to `last_edited_at`.
fn serve_comment_edited(
    api: &mut FakeApi,
    id: u64,
    pr: u64,
    login: &str,
    body: &str,
    last_edited_at: Option<&str>,
) {
    let node_id = format!("IC_{id}");
    let comment = json!({
        "id": id,
        "node_id": node_id,
        "created_at": "2026-12-11T10:00:00Z",
        "updated_at": "2026-12-11T10:07:00Z",
        "body": body,
        "user": { "login": login },
        "issue_url": format!("https://api.github.com/repos/{REPO}/issues/{pr}"),
        "html_url": format!("https://github.com/{REPO}/pull/{pr}#issuecomment-{id}"),
    });
    api.responses.insert(
        format!("repos/{REPO}/issues/comments/{id}"),
        comment.to_string().into_bytes(),
    );
    let node = json!({ "data": { "node": {
        "__typename": "IssueComment",
        "lastEditedAt": last_edited_at,
    } } });
    api.nodes.insert(node_id, node.to_string().into_bytes());
}

/// Serves `login`'s repository role.
pub(crate) fn serve_role(api: &mut FakeApi, login: &str, role: &str) {
    let permission = json!({ "permission": "write", "role_name": role });
    api.responses.insert(
        format!("repos/{REPO}/collaborators/{login}/permission"),
        permission.to_string().into_bytes(),
    );
}

/// A status as GitHub lists it, with an inventory approval's description at base `b…`.
fn status(context: &str, state: &str, creator: &str, target_url: &str) -> Value {
    let description = format!("base {}", sha('b'));
    described(context, state, creator, target_url, &description)
}

fn described(
    context: &str,
    state: &str,
    creator: &str,
    target_url: &str,
    description: &str,
) -> Value {
    json!({
        "context": context,
        "state": state,
        "description": description,
        "target_url": target_url,
        "creator": { "login": creator },
    })
}

/// Serves on each SHA the statuses `api` has posted to it, newest first, as the workflow account.
pub(crate) fn serve_posted_statuses(api: &mut FakeApi) {
    let mut by_sha: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for (path, fields) in api.posts.borrow().iter().rev() {
        let Some(sha) = path.strip_prefix(&format!("repos/{REPO}/statuses/")) else {
            continue;
        };
        let field = |name: &str| {
            fields
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
                .unwrap()
        };
        let posted = described(
            &field("context"),
            &field("state"),
            WORKFLOW_ACCOUNT,
            &field("target_url"),
            &field("description"),
        );
        by_sha.entry(sha.to_owned()).or_default().push(posted);
    }
    for (sha, statuses) in by_sha {
        api.statuses(&sha, &Value::Array(statuses));
    }
}

/// A PR 7 with head `a…`, base `b…`, and a maintainer `owner` and a writer `writer`.
fn pr() -> FakeApi {
    let mut api = FakeApi::pr(&sha('a'), &sha('b'));
    serve_role(&mut api, "owner", "admin");
    serve_role(&mut api, "keeper", "maintain");
    serve_role(&mut api, "writer", "write");
    api
}

/// `pr()` after `login` commented `body` as comment 1 and the approve workflow ran on it.
fn approved(login: &str, body: &str) -> (FakeApi, Result<Outcome>) {
    let mut api = pr();
    serve_comment(&mut api, 1, 7, login, body);
    let outcome = approve(&api, REPO, 7, 1);
    serve_posted_statuses(&mut api);
    (api, outcome)
}

fn inventory_command(head: &str) -> String {
    format!("/crosscheck approve inventory {head}")
}

fn regression_command(head: &str, set: &str) -> String {
    format!("/crosscheck approve regression {head} {set}")
}

/// The statuses `api` was asked to set, as `(path, context, description, target_url)`.
fn set_statuses(api: &FakeApi) -> Vec<[String; 4]> {
    api.posts
        .borrow()
        .iter()
        .map(|(path, fields)| {
            let get = |name: &str| {
                fields
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
                    .unwrap()
            };
            assert_eq!(get("state"), "success");
            [
                path.clone(),
                get("context"),
                get("description"),
                get("target_url"),
            ]
        })
        .collect()
}

#[test]
fn approve_inventory_on_the_current_head_sets_its_status_on_that_sha() {
    for login in ["owner", "keeper"] {
        let (api, outcome) = approved(login, &inventory_command(&sha('a')));
        assert_eq!(outcome.unwrap(), Outcome::Approved);
        assert_eq!(
            set_statuses(&api),
            [[
                format!("repos/{REPO}/statuses/{}", sha('a')),
                INVENTORY_CONTEXT.to_owned(),
                format!("base {}", sha('b')),
                format!("https://github.com/{REPO}/pull/7#issuecomment-1"),
            ]]
        );
        let approvals = read(&api, REPO, 7, &sha('a')).unwrap();
        assert_eq!(
            approvals,
            Approvals {
                inventory: true,
                regression: None
            }
        );
    }
}

#[test]
fn approve_regression_records_the_base_and_the_set_hash() {
    let (api, outcome) = approved("owner", &regression_command(&sha('a'), &hash('c')));
    assert_eq!(outcome.unwrap(), Outcome::Approved);
    let [[_, context, description, _]] = &set_statuses(&api)[..] else {
        panic!("one status expected");
    };
    assert_eq!(context, REGRESSION_CONTEXT);
    assert_eq!(
        description,
        &format!("base {}, set {}", sha('b'), hash('c'))
    );
    assert!(description.len() <= 140, "GitHub's description limit");
    let approvals = read(&api, REPO, 7, &sha('a')).unwrap();
    assert_eq!(approvals.regression, Some(hash('c').parse().unwrap()));
    assert!(!approvals.inventory);
}

#[test]
fn approve_an_older_sha_is_rejected_and_sets_nothing() {
    let (api, outcome) = approved("owner", &inventory_command(&sha('9')));
    let err = outcome.unwrap_err();
    assert!(err.to_string().contains("the PR's head is aaaa"), "{err}");
    assert!(api.posts.borrow().is_empty());
    assert_eq!(
        read(&api, REPO, 7, &sha('a')).unwrap(),
        Approvals::default()
    );
}

#[test]
fn approve_by_a_non_maintainer_is_ignored() {
    for login in ["writer", "dependabot[bot]", ""] {
        let (api, outcome) = approved(login, &inventory_command(&sha('a')));
        assert_eq!(outcome.unwrap(), Outcome::NotMaintainer, "{login:?}");
        assert!(api.posts.borrow().is_empty());
        assert_eq!(
            read(&api, REPO, 7, &sha('a')).unwrap(),
            Approvals::default()
        );
    }
    let (_, outcome) = approved("writer", "/crosscheck approve everything");
    assert_eq!(outcome.unwrap(), Outcome::NotMaintainer);
}

#[test]
fn approve_other_comments_set_nothing_and_malformed_commands_fail() {
    for body in ["LGTM", "/crosscheck", "/crosscheck approved inventory", ""] {
        let (api, outcome) = approved("owner", body);
        assert_eq!(outcome.unwrap(), Outcome::NotACommand, "{body:?}");
        assert!(api.posts.borrow().is_empty());
    }
    let (api, outcome) = approved("owner", "/crosscheck approve inventory HEAD");
    assert!(
        outcome
            .unwrap_err()
            .to_string()
            .starts_with("an approval is one line")
    );
    assert!(api.posts.borrow().is_empty());
    let mut api = pr();
    serve_comment(&mut api, 1, 8, "owner", &inventory_command(&sha('a')));
    let err = approve(&api, REPO, 7, 1).unwrap_err();
    assert_eq!(err.to_string(), "comment 1 is not on PR 7");
}

#[test]
fn command_parse_accepts_exactly_the_two_forms() {
    let (head, set) = (sha('a'), hash('c'));
    let inventory = Command {
        head: head.clone(),
        scope: Scope::Inventory,
    };
    let regression = Command {
        head: head.clone(),
        scope: Scope::Regression(set.parse().unwrap()),
    };
    let accepted = [
        (inventory_command(&head), &inventory),
        (
            format!("  /crosscheck  approve\tinventory {head} \n"),
            &inventory,
        ),
        (regression_command(&head, &set), &regression),
    ];
    for (body, expected) in accepted {
        assert_eq!(
            &Command::parse(&body).unwrap().unwrap(),
            expected,
            "{body:?}"
        );
    }
    let rejected = [
        "/crosscheck approve".to_owned(),
        format!("/crosscheck approve inventory {}", head.to_uppercase()),
        format!("/crosscheck approve inventory {}", &head[..39]),
        format!("/crosscheck approve inventory {head} {set}"),
        format!("/crosscheck approve regression {head}"),
        format!("/crosscheck approve regression {head} {}", &set[..63]),
        format!("/crosscheck approve regression {set} {head}"),
        format!("/crosscheck approve inventory {head}\nthanks"),
        format!("/crosscheck approve baseline {head}"),
    ];
    for body in rejected {
        assert!(Command::parse(&body).unwrap().is_err(), "{body:?}");
    }
    for body in [
        "/crosscheck approver",
        "please /crosscheck approve",
        "/Crosscheck approve",
    ] {
        assert!(Command::parse(body).is_none(), "{body:?}");
    }
}

#[test]
fn read_a_new_push_invalidates_the_approval() {
    let (mut api, outcome) = approved("owner", &inventory_command(&sha('a')));
    outcome.unwrap();
    let pushed = sha('c');
    api.statuses(&pushed, &json!([]));
    assert_eq!(read(&api, REPO, 7, &pushed).unwrap(), Approvals::default());
}

/// A regression set over one record that was `PASS` at BASE and is `status` now.
fn regressed(status: &str) -> RegressionSet {
    let tsv = |status: &str| {
        let text = format!(
            "mode\tlevel\titem\tactor\tassertion\tstatus\noracle\tL4\ta\tplayer\t/Life\t{status}\n"
        );
        Records::from_tsv(text.as_bytes()).unwrap()
    };
    let set = RegressionSet::new(&tsv("PASS"), &tsv(status));
    assert!(!set.is_empty());
    set
}

fn ratchet(regressions: RegressionSet) -> Ratchet {
    Ratchet {
        regressions,
        improvements: BTreeSet::new(),
        new_passes: BTreeSet::new(),
        changes: Changes::Inventory(ChangeSet::default()),
        stale_baseline: BTreeMap::new(),
    }
}

#[test]
fn read_after_a_base_update_a_regression_approval_holds_only_for_the_same_set() {
    let approved_set = regressed("FAIL");
    let mut api = pr();
    let command = regression_command(&sha('a'), &approved_set.hash().to_string());
    serve_comment(&mut api, 1, 7, "owner", &command);
    approve(&api, REPO, 7, 1).unwrap();
    api.responses
        .extend(FakeApi::pr(&sha('a'), &sha('e')).responses);
    serve_posted_statuses(&mut api);
    let approvals = read(&api, REPO, 7, &sha('a')).unwrap();
    assert_eq!(ratchet(approved_set).blockers(&approvals), []);
    assert_eq!(
        ratchet(regressed("ERROR")).blockers(&approvals),
        [Blocker::UnapprovedRegressions]
    );
}

#[test]
fn read_an_inventory_approval_presented_for_a_regression_is_rejected() {
    let (mut api, outcome) = approved("owner", &inventory_command(&sha('a')));
    outcome.unwrap();
    let approvals = read(&api, REPO, 7, &sha('a')).unwrap();
    assert_eq!(
        ratchet(regressed("FAIL")).blockers(&approvals),
        [Blocker::UnapprovedRegressions]
    );
    let link = format!("https://github.com/{REPO}/pull/7#issuecomment-1");
    let relabelled = status(REGRESSION_CONTEXT, "success", WORKFLOW_ACCOUNT, &link);
    api.statuses(&sha('a'), &json!([relabelled]));
    assert_eq!(
        read(&api, REPO, 7, &sha('a')).unwrap(),
        Approvals::default()
    );
}

#[test]
fn read_ignores_statuses_that_do_not_trace_to_a_maintainer_comment_on_this_head() {
    let link = |id: u64| format!("https://github.com/{REPO}/pull/7#issuecomment-{id}");
    let mut api = pr();
    serve_comment(&mut api, 1, 7, "owner", &inventory_command(&sha('a')));
    serve_comment(&mut api, 2, 7, "writer", &inventory_command(&sha('a')));
    serve_comment(&mut api, 3, 7, "owner", &inventory_command(&sha('9')));
    serve_comment(&mut api, 4, 8, "owner", &inventory_command(&sha('a')));
    serve_comment(&mut api, 5, 7, "owner", "LGTM");
    let ignored = [
        status(INVENTORY_CONTEXT, "failure", WORKFLOW_ACCOUNT, &link(1)),
        status(INVENTORY_CONTEXT, "success", "writer", &link(1)),
        status(
            INVENTORY_CONTEXT,
            "success",
            WORKFLOW_ACCOUNT,
            "https://example.com/1",
        ),
        status(INVENTORY_CONTEXT, "success", WORKFLOW_ACCOUNT, &link(2)),
        status(INVENTORY_CONTEXT, "success", WORKFLOW_ACCOUNT, &link(3)),
        status(INVENTORY_CONTEXT, "success", WORKFLOW_ACCOUNT, &link(4)),
        status(INVENTORY_CONTEXT, "success", WORKFLOW_ACCOUNT, &link(5)),
    ];
    for one in ignored {
        api.statuses(&sha('a'), &json!([one]));
        assert_eq!(
            read(&api, REPO, 7, &sha('a')).unwrap(),
            Approvals::default(),
            "{one}"
        );
    }
    let valid = status(INVENTORY_CONTEXT, "success", WORKFLOW_ACCOUNT, &link(1));
    let revoked = status(INVENTORY_CONTEXT, "failure", WORKFLOW_ACCOUNT, &link(1));
    api.statuses(&sha('a'), &json!([revoked, &valid]));
    assert!(
        !read(&api, REPO, 7, &sha('a')).unwrap().inventory,
        "the newest status counts"
    );
    api.statuses(&sha('a'), &json!([status("ci", "success", "x", ""), valid]));
    assert!(read(&api, REPO, 7, &sha('a')).unwrap().inventory);
    assert!(read(&api, REPO, 7, "HEAD").is_err());
}

#[test]
fn read_finds_an_approval_on_a_later_page_and_bounds_the_search() {
    let link = format!("https://github.com/{REPO}/pull/7#issuecomment-1");
    let mut api = pr();
    serve_comment(&mut api, 1, 7, "owner", &inventory_command(&sha('a')));
    let gate = status("crosscheck/gate", "failure", WORKFLOW_ACCOUNT, "");
    let full = Value::Array(vec![gate; 100]);
    let path = |page: usize| {
        format!(
            "repos/{REPO}/commits/{}/statuses?per_page=100&page={page}",
            sha('a')
        )
    };
    for page in 1..=MAX_STATUS_PAGES {
        api.responses
            .insert(path(page), full.to_string().into_bytes());
    }
    let err = read(&api, REPO, 7, &sha('a')).unwrap_err();
    assert!(err.to_string().starts_with("more than 10 pages"), "{err}");
    let approval = status(INVENTORY_CONTEXT, "success", WORKFLOW_ACCOUNT, &link);
    api.responses.insert(
        path(MAX_STATUS_PAGES),
        json!([approval]).to_string().into_bytes(),
    );
    assert!(read(&api, REPO, 7, &sha('a')).unwrap().inventory);
}

#[test]
fn comment_id_and_login_accept_only_their_exact_forms() {
    assert_eq!(
        comment_id("https://github.com/o/r/pull/7#issuecomment-42"),
        Some(42)
    );
    for url in [
        "https://github.com/o/r/pull/7",
        "x#issuecomment-",
        "x#issuecomment-+1",
        "x#issuecomment-1a",
    ] {
        assert_eq!(comment_id(url), None, "{url}");
    }
    assert!(is_login("nithin-b") && is_login("a") && is_login(&"a".repeat(39)));
    for login in ["", "-a", "a-", "a/b", "../a", "bot[bot]", &"a".repeat(40)] {
        assert!(!is_login(login), "{login}");
    }
}

#[test]
fn approve_an_edited_comment_is_rejected_and_sets_nothing() {
    let mut api = pr();
    let body = inventory_command(&sha('a'));
    serve_comment_edited(&mut api, 1, 7, "owner", &body, Some("2026-12-11T10:05:00Z"));
    let err = approve(&api, REPO, 7, 1).unwrap_err();
    assert!(err.to_string().contains("was edited"), "{err}");
    assert!(api.posts.borrow().is_empty());
}

#[test]
fn read_a_comment_edited_after_approval_approves_nothing() {
    let set = hash('c');
    let (mut api, outcome) = approved("owner", &regression_command(&sha('a'), &set));
    outcome.unwrap();
    let edits = [
        regression_command(&sha('a'), &hash('d')),
        regression_command(&sha('a'), &set),
    ];
    for edited in edits {
        serve_comment_edited(
            &mut api,
            1,
            7,
            "owner",
            &edited,
            Some("2026-12-11T10:05:00Z"),
        );
        let approvals = read(&api, REPO, 7, &sha('a')).unwrap();
        assert_eq!(approvals, Approvals::default(), "{edited}");
    }
}

#[test]
fn read_requires_the_description_and_link_approve_would_have_written() {
    let mut api = pr();
    let link = format!("https://github.com/{REPO}/pull/7#issuecomment-1");
    serve_comment(
        &mut api,
        1,
        7,
        "owner",
        &regression_command(&sha('a'), &hash('c')),
    );
    let base = sha('b');
    let set = |description: &str, url: &str| {
        described(
            REGRESSION_CONTEXT,
            "success",
            WORKFLOW_ACCOUNT,
            url,
            description,
        )
    };
    let good = format!("base {base}, set {}", hash('c'));
    let rejected = [
        set(&format!("base {base}, set {}", hash('d')), &link),
        set(&format!("base {base}"), &link),
        set(
            &format!("base {}, set {}", "B".repeat(40), hash('c')),
            &link,
        ),
        set(&format!("{good} "), &link),
        set(
            &good,
            &format!("https://evil.example/{REPO}/pull/7#issuecomment-1"),
        ),
        set(&good, &format!("{link}?x")),
    ];
    for one in rejected {
        api.statuses(&sha('a'), &json!([one]));
        let approvals = read(&api, REPO, 7, &sha('a')).unwrap();
        assert_eq!(approvals, Approvals::default(), "{one}");
    }
    api.statuses(&sha('a'), &json!([set(&good, &link)]));
    let approvals = read(&api, REPO, 7, &sha('a')).unwrap();
    assert_eq!(approvals.regression, Some(hash('c').parse().unwrap()));
}

#[test]
fn read_an_unreadable_comment_or_role_approves_nothing_but_a_broken_api_fails() {
    let (mut api, outcome) = approved("owner", &inventory_command(&sha('a')));
    outcome.unwrap();
    let comment = format!("repos/{REPO}/issues/comments/1");
    let role = format!("repos/{REPO}/collaborators/owner/permission");
    for missing in [&comment, &role] {
        let mut gone = FakeApi {
            responses: api.responses.clone(),
            ..FakeApi::default()
        };
        gone.responses.remove(missing);
        assert_eq!(
            read(&gone, REPO, 7, &sha('a')).unwrap(),
            Approvals::default()
        );
    }
    for broken in [comment, role] {
        api.broken.insert(broken.clone());
        let err = read(&api, REPO, 7, &sha('a')).unwrap_err();
        assert!(format!("{err:#}").contains("connection reset"), "{err:#}");
        api.broken.remove(&broken);
    }
    assert!(read(&api, REPO, 7, &sha('a')).unwrap().inventory);
}

#[test]
fn approve_a_refused_role_lookup_fails_instead_of_ignoring_the_maintainer() {
    let mut api = pr();
    serve_comment(&mut api, 1, 7, "owner", &inventory_command(&sha('a')));
    let role = format!("repos/{REPO}/collaborators/owner/permission");
    api.forbidden.insert(role.clone());
    let err = approve(&api, REPO, 7, 1).unwrap_err();
    assert!(err.to_string().contains("HTTP 403"), "{err}");
    assert!(api.posts.borrow().is_empty());
    api.forbidden.remove(&role);
    api.responses.remove(&role);
    assert_eq!(approve(&api, REPO, 7, 1).unwrap(), Outcome::NotMaintainer);
}

#[test]
fn read_a_refused_role_or_an_unresolvable_comment_node_approves_nothing() {
    let (mut api, outcome) = approved("owner", &inventory_command(&sha('a')));
    outcome.unwrap();
    let role = format!("repos/{REPO}/collaborators/owner/permission");
    api.forbidden.insert(role.clone());
    assert_eq!(
        read(&api, REPO, 7, &sha('a')).unwrap(),
        Approvals::default()
    );
    api.forbidden.remove(&role);
    let pull_request = json!({ "data": { "node": { "__typename": "PullRequest" } } });
    for node in [
        pull_request,
        json!({ "data": { "node": null } }),
        json!({ "errors": [] }),
    ] {
        api.nodes
            .insert("IC_1".to_owned(), node.to_string().into_bytes());
        assert_eq!(
            read(&api, REPO, 7, &sha('a')).unwrap(),
            Approvals::default(),
            "{node}"
        );
    }
    api.nodes.clear();
    let err = approve(&api, REPO, 7, 1).unwrap_err();
    assert!(err.to_string().contains("does not resolve"), "{err}");
    api.broken.insert("graphql".to_owned());
    assert!(read(&api, REPO, 7, &sha('a')).is_err());
}
