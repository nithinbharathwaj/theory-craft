//! Lints the trust boundaries of the `crosscheck-gate` workflow (docs/design/crosscheck.md §14.2)
//! and the SHA pinning of every action in every workflow (ADR-0005 §3).
//!
//! A job runs PR code when a checkout step sets `ref` or `repository`: under
//! `pull_request_target` the default checkout is BASE.

// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![expect(clippy::unwrap_used, reason = "test helpers")]

use std::fs;
use std::path::{Path, PathBuf};

use yaml_rust2::{Yaml, YamlLoader};

const GATE: &str = "crosscheck-gate.yml";

/// The jobs that must hold no permissions, whatever code they run.
const NO_PERMISSION_JOBS: &[&str] = &["build-candidate", "collect"];

/// The job that builds the candidate and must download nothing.
const BUILD_CANDIDATE: &str = "build-candidate";

/// The cache key prefix of PR-code jobs; no BASE job may restore any cache.
const UNTRUSTED_CACHE_PREFIX: &str = "untrusted-";

/// Git commands that would replace the checked-out BASE tree.
const TREE_SWITCHING_GIT: &[&str] = &[
    "git checkout",
    "git switch",
    "git worktree",
    "git restore",
    "git reset",
];

#[derive(Debug, PartialEq, Eq)]
enum Violation {
    /// The workflow-level `permissions` is not `{}`.
    WorkflowPermissions,
    /// A job does not declare its own `permissions`.
    UndeclaredPermissions(String),
    /// A job that must hold no permissions holds some.
    HasPermissions(String),
    /// A required job is missing.
    MissingJob(&'static str),
    /// A job reads a secret, or a job without permissions reads the workflow token.
    Secret(String),
    /// A job with permissions checks out or switches to PR code.
    PrCodeWithPermissions(String),
    /// A job that must download nothing downloads an artifact or depends on another job.
    Downloads(String),
    /// A download is not by artifact id taken from a job output, or reaches another run.
    DownloadNotById(String),
    /// A BASE job restores a cache, or a PR-code job uses a cache outside `untrusted-`.
    SharedCache(String),
    /// A checkout leaves credentials in the git config.
    PersistedCredentials(String),
    /// A `run:` script interpolates an expression instead of reading `env:`.
    ExpressionInRun(String),
    /// An action is not pinned to a full commit SHA.
    NotPinned(String),
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn load(text: &str) -> Yaml {
    let mut docs = YamlLoader::load_from_str(text).unwrap();
    assert_eq!(docs.len(), 1, "one YAML document per workflow");
    docs.remove(0)
}

fn read_workflow(name: &str) -> Yaml {
    let path = workspace().join(".github/workflows").join(name);
    load(&fs::read_to_string(path).unwrap())
}

fn entries(node: &Yaml) -> Vec<(&str, &Yaml)> {
    node.as_hash()
        .map(|hash| {
            hash.iter()
                .filter_map(|(k, v)| Some((k.as_str()?, v)))
                .collect()
        })
        .unwrap_or_default()
}

fn steps(job: &Yaml) -> &[Yaml] {
    job["steps"].as_vec().map_or(&[], Vec::as_slice)
}

/// The action a step uses without its version, such as `actions/checkout`.
fn action(step: &Yaml) -> Option<&str> {
    let uses = step["uses"].as_str()?;
    Some(uses.split_once('@').map_or(uses, |(name, _)| name))
}

/// Every string scalar under `node`, keys included.
fn strings<'a>(node: &'a Yaml, out: &mut Vec<&'a str>) {
    match node {
        Yaml::String(text) => out.push(text),
        Yaml::Array(items) => items.iter().for_each(|item| strings(item, out)),
        Yaml::Hash(hash) => hash.iter().for_each(|(k, v)| {
            strings(k, out);
            strings(v, out);
        }),
        _ => {}
    }
}

fn mentions(node: &Yaml, needle: &str) -> bool {
    let mut all = Vec::new();
    strings(node, &mut all);
    all.iter().any(|text| text.contains(needle))
}

/// `permissions: {}` holds none; a missing key, a mapping with entries, or `read-all` and
/// `write-all` hold some.
fn has_permissions(node: &Yaml) -> bool {
    node.as_hash().is_none_or(|hash| !hash.is_empty())
}

fn runs_pr_code(job: &Yaml) -> bool {
    steps(job).iter().any(|step| {
        action(step) == Some("actions/checkout")
            && (!step["with"]["ref"].is_badvalue() || !step["with"]["repository"].is_badvalue())
    })
}

fn is_job_output_expression(text: &str) -> bool {
    let Some(inner) = text
        .strip_prefix("${{ needs.")
        .and_then(|rest| rest.strip_suffix(" }}"))
    else {
        return false;
    };
    let is_name = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
    matches!(inner.split_once(".outputs."), Some((job, output)) if is_name(job) && is_name(output))
}

/// A download names exactly one job output in `artifact-ids` and nothing that selects by name or
/// reaches another run or repository.
fn downloads_by_id(with: &Yaml) -> bool {
    let allowed = ["artifact-ids", "path", "digest-mismatch"];
    let digest = &with["digest-mismatch"];
    with["artifact-ids"]
        .as_str()
        .is_some_and(is_job_output_expression)
        && entries(with).iter().all(|(key, _)| allowed.contains(key))
        && (digest.is_badvalue() || digest.as_str() == Some("error"))
}

fn lint_job(name: &str, job: &Yaml, out: &mut Vec<Violation>) {
    let pr_code = runs_pr_code(job);
    let permissions = &job["permissions"];
    if permissions.is_badvalue() {
        out.push(Violation::UndeclaredPermissions(name.to_owned()));
    }
    let privileged = has_permissions(permissions);
    if (pr_code || NO_PERMISSION_JOBS.contains(&name)) && privileged {
        out.push(Violation::HasPermissions(name.to_owned()));
    }
    let token_free = !privileged || pr_code;
    let secrets = mentions(job, "secrets.") || !job["secrets"].is_badvalue();
    if secrets || (token_free && mentions(job, "github.token")) {
        out.push(Violation::Secret(name.to_owned()));
    }
    let switches_tree = steps(job).iter().any(|step| {
        step["run"]
            .as_str()
            .is_some_and(|run| TREE_SWITCHING_GIT.iter().any(|git| run.contains(git)))
    });
    if privileged && (pr_code || switches_tree) {
        out.push(Violation::PrCodeWithPermissions(name.to_owned()));
    }
    let downloads = steps(job)
        .iter()
        .any(|step| action(step) == Some("actions/download-artifact"));
    if (pr_code || name == BUILD_CANDIDATE) && (downloads || !job["needs"].is_badvalue()) {
        out.push(Violation::Downloads(name.to_owned()));
    }
    for step in steps(job) {
        lint_step(name, pr_code, step, out);
    }
}

fn lint_step(job: &str, pr_code: bool, step: &Yaml, out: &mut Vec<Violation>) {
    let with = &step["with"];
    match action(step) {
        Some("actions/checkout") if with["persist-credentials"].as_bool() != Some(false) => {
            out.push(Violation::PersistedCredentials(job.to_owned()));
        }
        Some("actions/download-artifact") if !downloads_by_id(with) => {
            out.push(Violation::DownloadNotById(job.to_owned()));
        }
        Some("actions/cache" | "actions/cache/restore" | "Swatinem/rust-cache") => {
            let prefix = with["prefix-key"]
                .as_str()
                .or_else(|| with["key"].as_str())
                .unwrap_or_default();
            if !pr_code || !prefix.starts_with(UNTRUSTED_CACHE_PREFIX) {
                out.push(Violation::SharedCache(job.to_owned()));
            }
        }
        _ => {}
    }
    if step["run"].as_str().is_some_and(|run| run.contains("${{")) {
        out.push(Violation::ExpressionInRun(job.to_owned()));
    }
}

/// The trust-boundary violations of the gate workflow `doc`.
fn lint_gate(doc: &Yaml) -> Vec<Violation> {
    let mut out = Vec::new();
    if has_permissions(&doc["permissions"]) {
        out.push(Violation::WorkflowPermissions);
    }
    let jobs = entries(&doc["jobs"]);
    for required in NO_PERMISSION_JOBS {
        if !jobs.iter().any(|(name, _)| name == required) {
            out.push(Violation::MissingJob(required));
        }
    }
    for (name, job) in jobs {
        lint_job(name, job, &mut out);
    }
    out
}

/// `uses:` values not pinned to a 40-hex commit SHA. Local and Docker actions are not allowed.
fn unpinned(doc: &Yaml) -> Vec<Violation> {
    let is_sha =
        |rev: &str| rev.len() == 40 && rev.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    entries(&doc["jobs"])
        .iter()
        .flat_map(|(_, job)| steps(job).iter().chain([*job]))
        .filter_map(|node| node["uses"].as_str())
        .filter(|uses| {
            let remote = !uses.starts_with("./") && !uses.starts_with("docker://");
            !(remote && uses.split_once('@').is_some_and(|(_, rev)| is_sha(rev)))
        })
        .map(|uses| Violation::NotPinned(uses.to_owned()))
        .collect()
}

#[test]
fn crosscheck_gate_workflow_passes_the_lint() {
    assert_eq!(lint_gate(&read_workflow(GATE)), []);
}

#[test]
fn every_workflow_pins_every_action_by_sha() {
    let dir = workspace().join(".github/workflows");
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".yml") || name.ends_with(".yaml"))
        .collect();
    names.sort();
    assert!(names.contains(&GATE.to_owned()), "{names:?}");
    for name in names {
        assert_eq!(unpinned(&read_workflow(&name)), [], "{name}");
    }
}

#[test]
fn unpinned_tags_branches_local_and_docker_actions_are_found() {
    let doc = load(
        "jobs:
  a:
    uses: org/repo/.github/workflows/x.yml@main
  b:
    steps:
      - uses: actions/checkout@v7
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b
      - uses: ./local
      - uses: docker://alpine@sha256:0000000000000000000000000000000000000000000000000000000000000000
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1
      - run: echo hi
",
    );
    let found: Vec<String> = unpinned(&doc)
        .into_iter()
        .map(|v| match v {
            Violation::NotPinned(uses) => uses,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        found,
        [
            "org/repo/.github/workflows/x.yml@main",
            "actions/checkout@v7",
            "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b",
            "./local",
            "docker://alpine@sha256:0000000000000000000000000000000000000000000000000000000000000000",
        ]
    );
}

fn gate_text() -> String {
    fs::read_to_string(workspace().join(".github/workflows").join(GATE)).unwrap()
}

/// The gate workflow with its single `from` replaced by `to`.
fn planted(from: &str, to: &str) -> Yaml {
    let text = gate_text();
    assert_eq!(text.matches(from).count(), 1, "{from:?}");
    load(&text.replacen(from, to, 1))
}

/// The gate workflow with the first `from` in job `job`'s block replaced by `to`. The block runs
/// from `  <job>:` to the next line indented by exactly two spaces.
fn planted_in(job: &str, from: &str, to: &str) -> Yaml {
    let text = gate_text();
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let header = format!("  {job}:");
    let start = lines.iter().position(|l| l.trim_end() == header).unwrap();
    let is_job_level = |l: &&str| l.starts_with("  ") && !l.starts_with("   ");
    let end = lines[start + 1..]
        .iter()
        .position(is_job_level)
        .map_or(lines.len(), |i| start + 1 + i);
    let block = lines[start..end].concat();
    assert!(block.contains(from), "{from:?} is not in job {job}");
    let edited = block.replacen(from, to, 1);
    load(&format!(
        "{}{edited}{}",
        lines[..start].concat(),
        lines[end..].concat()
    ))
}

/// Inserts `extra` as the first steps of job `job`.
fn plant_step(job: &str, extra: &str) -> Yaml {
    planted_in(job, "    steps:\n", &format!("    steps:\n{extra}"))
}

fn name(job: &str) -> String {
    job.to_owned()
}

fn assert_found(cases: &[(&str, Yaml, Vec<Violation>)]) {
    for (case, doc, expected) in cases {
        assert_eq!(&lint_gate(doc), expected, "{case}");
    }
}

#[test]
fn lint_gate_finds_planted_permission_secret_and_checkout_violations() {
    let base_checkout = "    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1\n        with:\n";
    assert_found(&[
        (
            "workflow-level permissions",
            planted("\npermissions: {}\n", "\npermissions: write-all\n"),
            vec![Violation::WorkflowPermissions],
        ),
        (
            "collect with a read token",
            planted_in(
                "collect",
                "permissions: {}",
                "permissions:\n      contents: read",
            ),
            vec![Violation::HasPermissions(name("collect"))],
        ),
        (
            "build-candidate inheriting the default permissions",
            planted_in(BUILD_CANDIDATE, "    permissions: {}\n", ""),
            vec![
                Violation::UndeclaredPermissions(name(BUILD_CANDIDATE)),
                Violation::HasPermissions(name(BUILD_CANDIDATE)),
                Violation::PrCodeWithPermissions(name(BUILD_CANDIDATE)),
            ],
        ),
        (
            "a secret in collect",
            planted_in(
                "collect",
                "PLAN_SHA256: ",
                "KEY: ${{ secrets.KEY }}\n          PLAN_SHA256: ",
            ),
            vec![Violation::Secret(name("collect"))],
        ),
        (
            "the workflow token in build-candidate",
            plant_step(
                BUILD_CANDIDATE,
                "      - env:\n          T: ${{ github.token }}\n        run: true\n",
            ),
            vec![Violation::Secret(name(BUILD_CANDIDATE))],
        ),
        (
            "evaluate checking out the PR head",
            planted_in(
                "evaluate",
                base_checkout,
                &format!(
                    "{base_checkout}          ref: ${{{{ github.event.pull_request.head.ref }}}}\n"
                ),
            ),
            vec![
                Violation::HasPermissions(name("evaluate")),
                Violation::Secret(name("evaluate")),
                Violation::PrCodeWithPermissions(name("evaluate")),
                Violation::Downloads(name("evaluate")),
            ],
        ),
        (
            "plan switching to the fetched head",
            planted_in(
                "plan",
                "origin \"$HEAD_SHA\"",
                "origin \"$HEAD_SHA\" && git checkout FETCH_HEAD",
            ),
            vec![Violation::PrCodeWithPermissions(name("plan"))],
        ),
    ]);
}

#[test]
fn lint_gate_finds_planted_download_cache_credential_and_script_violations() {
    assert_found(&[
        (
            "a download in build-candidate",
            plant_step(
                BUILD_CANDIDATE,
                "      - uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333\n        with:\n          artifact-ids: ${{ needs.plan.outputs.artifact-id }}\n",
            ),
            vec![Violation::Downloads(name(BUILD_CANDIDATE))],
        ),
        (
            "build-candidate waiting on plan",
            planted_in(
                BUILD_CANDIDATE,
                "    permissions: {}\n",
                "    permissions: {}\n    needs: [plan]\n",
            ),
            vec![Violation::Downloads(name(BUILD_CANDIDATE))],
        ),
        (
            "a download by name",
            planted_in(
                "evaluate",
                "artifact-ids: ${{ needs.collect.outputs.artifact-id }}",
                "name: results",
            ),
            vec![Violation::DownloadNotById(name("evaluate"))],
        ),
        (
            "a download from another run",
            planted_in(
                "collect",
                "          path: ${{ runner.temp }}/plan\n",
                "          path: ${{ runner.temp }}/plan\n          run-id: 1\n",
            ),
            vec![Violation::DownloadNotById(name("collect"))],
        ),
        (
            "a cache in a BASE job",
            plant_step(
                "coverage-base",
                "      - uses: Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0\n        with:\n          prefix-key: untrusted-build-v0\n",
            ),
            vec![Violation::SharedCache(name("coverage-base"))],
        ),
        (
            "a PR-code cache outside the untrusted namespace",
            planted_in("coverage-candidate", "untrusted-coverage-v0", "v0-rust"),
            vec![Violation::SharedCache(name("coverage-candidate"))],
        ),
        (
            "persisted credentials",
            planted_in(
                BUILD_CANDIDATE,
                "          persist-credentials: false\n",
                "",
            ),
            vec![Violation::PersistedCredentials(name(BUILD_CANDIDATE))],
        ),
        (
            "a PR title interpolated into a script",
            planted_in(
                "plan",
                "run: target/debug/xtask guard",
                "run: echo \"${{ github.event.pull_request.title }}\" && target/debug/xtask guard",
            ),
            vec![Violation::ExpressionInRun(name("plan"))],
        ),
    ]);
}

#[test]
fn lint_gate_missing_required_jobs_are_reported() {
    let found = lint_gate(&load("permissions: {}\njobs: {}\n"));
    assert_eq!(
        found,
        [
            Violation::MissingJob("build-candidate"),
            Violation::MissingJob("collect"),
        ]
    );
}
