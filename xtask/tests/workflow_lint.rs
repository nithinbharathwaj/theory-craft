//! Lints every workflow (ADR-0005 §3) and the trust boundaries of the `crosscheck-gate` workflow
//! (docs/design/crosscheck.md §14.2) and of comment-triggered workflows such as
//! `crosscheck-approve` (§14.3).
//!
//! A job runs PR code when a checkout step sets `ref` or `repository`: under
//! `pull_request_target` the default checkout is BASE. A job is privileged when it can write
//! through its token, and in the gate `plan` and `evaluate` are privileged by name; privileged
//! jobs run only allowlisted commands.

// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![expect(clippy::unwrap_used, reason = "test helpers")]

use std::fs;
use std::path::{Path, PathBuf};

use yaml_rust2::{Yaml, YamlLoader};

const GATE: &str = "crosscheck-gate.yml";

const APPROVE: &str = "crosscheck-approve.yml";

const SCOREBOARD: &str = "crosscheck-scoreboard.yml";

/// The scoreboard's triggers, exactly: nightly and by hand, never a pull request.
const SCOREBOARD_TRIGGERS: &[&str] = &["schedule", "workflow_dispatch"];

/// The scoreboard's jobs and the exact permissions of each.
const SCOREBOARD_PERMISSIONS: &[(&str, &str)] = &[
    ("score", "contents: read\n"),
    ("append", "contents: write\n"),
];

/// The condition and environment the scoreboard's `append` job must have, so only runs on
/// `main` write the history.
const MAIN_ONLY: &str = "${{ github.ref == 'refs/heads/main' }}";
const SCOREBOARD_ENVIRONMENT: &str = "scoreboard";

const LIVE: &str = "crosscheck-live.yml";

/// Live mode's triggers, exactly: nightly and by hand, never a pull request.
const LIVE_TRIGGERS: &[&str] = SCOREBOARD_TRIGGERS;

/// Live mode's jobs, exactly, and the exact permissions of each: the jobs that run the oracle
/// hold none, and only the reporting job may write, to issues.
const LIVE_PERMISSIONS: &[(&str, &str)] = &[
    ("live", "{}"),
    ("l6", "{}"),
    ("report", "contents: read\nissues: write\n"),
];

/// Live mode's jobs that run the oracle, which may hold no credential.
const LIVE_ORACLE_JOBS: [&str; 2] = ["live", "l6"];

/// The condition of live mode's `report` job: after the `live` job whatever its outcome, unless the
/// run was cancelled, and on `main` only.
const LIVE_REPORT_IF: &str = "${{ !cancelled() && github.ref == 'refs/heads/main' }}";

const PAGES: &str = "pages.yml";

/// The Pages deploy's exact `on:`: pushes to `main` and by hand, never a pull request.
const PAGES_TRIGGERS: &str = "push:
  branches: [main]
workflow_dispatch:
";

/// The Pages deploy's jobs, exactly, and the exact permissions of each.
const PAGES_PERMISSIONS: &[(&str, &str)] = &[
    ("build", "contents: read\n"),
    ("deploy", "pages: write\nid-token: write\n"),
    ("smoke", "contents: read\n"),
];

/// The environment the Pages `deploy` job must run in, with [`MAIN_ONLY`].
const PAGES_ENVIRONMENT: &str = "github-pages";

/// The step that builds the class art, which the Pages `build` job must run before it uploads
/// the site (docs/design/ui/class-art.md, "Where it runs").
const PAGES_ART_BUILD: &str = "pnpm --dir apps/web art";

/// The step that fails the Pages `build` job when the site has no class art manifest. It must run,
/// unconditionally, before the upload.
const PAGES_ART_GUARD: &str = "ls apps/web/dist/art/pob-*/manifest.json";

/// The directory the Pages `build` job uploads: the built site, which the art guard checked.
const PAGES_DIST: &str = "apps/web/dist/";

const PAGES_ASSET_FETCH: &str = "pnpm --dir apps/web assets:fetch";

const PAGES_SITE_BUILD: &str = "pnpm --dir apps/web build";

const PAGES_DEEP_LINKS: &str = "cp apps/web/dist/index.html apps/web/dist/404.html";

const PAGES_ASSET_GUARD: &str = "ls apps/web/dist/assets/pob-*-*/assets-manifest.json";

const PAGES_SITE_RELEASE: &str = "pnpm --dir apps/web site:release";

const PAGES_SITE_URL: &str = "TC_SITE_URL";

/// The step the Pages `smoke` job must run, unconditionally, against the deployed site.
const PAGES_SMOKE: &str = "pnpm --dir apps/web e2e:deployed";

/// The environment the [`PAGES_SMOKE`] step must set: the URL `deploy` reported and this commit.
const PAGES_SMOKE_ENV: &[(&str, &str)] = &[
    ("TC_DEPLOYED_URL", "${{ needs.deploy.outputs.page-url }}"),
    ("TC_EXPECT_COMMIT", "${{ github.sha }}"),
];

/// The gate's exact `on:`.
const GATE_TRIGGERS: &str = "pull_request_target:
  branches: [main]
  types: [opened, synchronize, reopened, edited]
";

/// The environment of every PR-code job: trusted only for a same-repository head branch opened
/// by an owner, member or collaborator. The PR author does not control a fork's head, and a
/// deleted fork's null repository compares unequal. The names must match the repository's
/// environments exactly: an unknown name creates a new environment with no required reviewer.
const AUTHOR_ENVIRONMENT: &str = "${{ github.event.pull_request.head.repo.full_name == \
     github.repository && contains(fromJSON('[\"OWNER\",\"MEMBER\",\"COLLABORATOR\"]'), \
     github.event.pull_request.author_association) && 'gate-trusted' || 'gate-external' }}";

/// The gate's PR-code jobs: the only gate jobs exempt from the command allowlist.
const GATE_PR_CODE_JOBS: &[&str] = &["build-candidate", "coverage-candidate"];

/// Non-gate jobs allowed to write commit statuses, as `(file, job, reason)`.
const STATUS_WRITERS: &[(&str, &str, &str)] = &[(
    APPROVE,
    "approve",
    "sets the approval statuses (crosscheck §14.3)",
)];

/// The `github` context properties an expression may use outside `env:`, `if:` and
/// `concurrency:`. Everything else, `github.event` and `github.head_ref` above all, can carry
/// text an outside author controls.
const SAFE_GITHUB_PROPERTIES: &[&str] = &[
    "event_name",
    "repository",
    "run_attempt",
    "run_id",
    "server_url",
    "sha",
    "token",
];

/// The PR head checkout of the gate's PR-code jobs: a SHA, not text.
const HEAD_SHA_REF: &str = "${{ github.event.pull_request.head.sha }}";

/// Triggers whose events carry a comment or review an outside author wrote.
const COMMENT_TRIGGERS: &[&str] = &[
    "issue_comment",
    "pull_request_review",
    "pull_request_review_comment",
    "discussion_comment",
];

/// The approve job's exact permissions.
const APPROVE_PERMISSIONS: &str = "statuses: write\npull-requests: read\n";

/// Words of a `run:` script that fetch or switch to other code.
const FETCH_WORDS: &[&str] = &["fetch", "pull", "clone", "checkout", "worktree"];

/// The step that must precede a download of a PR-code job's artifact: the id, passed in
/// `env.ARTIFACT_ID`, is digits only.
const ID_CHECK: &str = r#"[[ "$ARTIFACT_ID" =~ ^[0-9]+$ ]]"#;

/// The jobs that must hold no permissions, whatever code they run.
const NO_PERMISSION_JOBS: &[&str] = &["build-candidate", "collect"];

/// The job that builds the candidate and must download nothing.
const BUILD_CANDIDATE: &str = "build-candidate";

/// The step that deletes the expected results from the PR checkout before the candidate is
/// built, so neither its build nor its binary can read them.
const DELETE_EXPECTED: &str =
    "rm -rf tests/crosscheck/golden tests/crosscheck/baseline tests/crosscheck/selftest";

/// Gate jobs that are privileged even without a write permission: they produce what is trusted.
const GATE_PRIVILEGED: &[&str] = &["plan", "evaluate"];

/// Triggers whose runs must never save to the cache.
const UNTRUSTED_TRIGGERS: &[&str] = &["pull_request_target", "issue_comment", "workflow_run"];

/// Commands a privileged job may run, as a whole single-line script.
const EXACT_COMMANDS: &[&str] = &[
    TOOLCHAIN_CHECK,
    "cargo build --locked --package tc-gate",
    ID_CHECK,
    r#"git -c core.hooksPath=/dev/null fetch --no-tags --quiet origin "$HEAD_SHA""#,
];

/// The step that must come before any toolchain install in a BASE job of the gate or approve
/// workflow: rustup reads a legacy `rust-toolchain` file before `rust-toolchain.toml`, and that
/// file can name a toolchain by path.
const TOOLCHAIN_CHECK: &str = "test ! -e rust-toolchain";

/// The job that measures BASE's coverage, the only job that may run [`COVERAGE_COMMAND`]: it
/// builds and tests every workspace member.
const COVERAGE_JOB: &str = "coverage-base";

/// The coverage measurement, allowed in [`COVERAGE_JOB`] of the gate only.
const COVERAGE_COMMAND: &str = r#"cargo llvm-cov --locked --workspace --json --summary-only --output-path "$RUNNER_TEMP/coverage.json""#;

/// Prefixes of the other single-line commands a privileged job may run.
const COMMAND_PREFIXES: &[&str] = &[
    "rustup ",
    "target/debug/tc-gate ",
    ".github/scripts/fuzz-report.sh ",
    ".github/scripts/assets-release.sh ",
];

/// The one multi-line script a privileged job may run: the gate's job-summary append.
const SUMMARY_SCRIPT: &str = r#"if [ -f "$RUNNER_TEMP/report.md" ]; then
  cat "$RUNNER_TEMP/report.md" >> "$GITHUB_STEP_SUMMARY"
fi
"#;

/// The redirect an allowlisted command may end with.
const TO_OUTPUTS: &str = r#" >> "$GITHUB_OUTPUT""#;

#[derive(Debug, PartialEq, Eq)]
enum Violation {
    /// The gate's `on:` is not exactly [`GATE_TRIGGERS`].
    Triggers,
    /// The gate's workflow-level `permissions` is not `{}`.
    WorkflowPermissions,
    /// The gate's workflow-level `cache-mode` is not `none`.
    WorkflowCache,
    /// A required gate job is missing.
    MissingJob(&'static str),
    /// A gate job does not declare its own `permissions`.
    UndeclaredPermissions(String),
    /// A gate job that must hold no permissions holds some.
    HasPermissions(String),
    /// A gate job reads a secret, or a gate job without permissions reads the workflow token.
    Secret(String),
    /// A gate job with permissions checks out PR code.
    PrCodeWithPermissions(String),
    /// A gate job that must download nothing downloads an artifact or depends on another job.
    Downloads(String),
    /// A gate job sets `cache-mode` or uses a cache action.
    CacheEnabled(String),
    /// A gate PR-code job lacks the exact author `environment`.
    NoEnvironment(String),
    /// A job is a reusable-workflow call.
    ReusableWorkflow(String),
    /// A job runs on something other than a GitHub-hosted `ubuntu-` runner.
    Runner(String),
    /// An action is not pinned to a full commit SHA.
    NotPinned(String),
    /// A checkout leaves credentials in the git config.
    PersistedCredentials(String),
    /// A `run:` or `github-script` script interpolates an expression instead of reading `env:`.
    ExpressionInScript(String),
    /// A download is not one job-output id from this run into `${{ runner.temp }}/`.
    DownloadNotById(String),
    /// An artifact of a PR-code job is downloaded without `skip-decompress: true`.
    DecompressesPrArtifact(String),
    /// `cargo` or `rustup` runs after the job downloaded or fetched something.
    BuildAfterDownload(String),
    /// A privileged job, or a gate job other than the PR-code jobs, runs an unlisted command.
    UnlistedCommand(String),
    /// An allowlisted job mentions the candidate outside a tc-gate command.
    TouchesCandidate(String),
    /// A workflow with an untrusted trigger opts into writing the cache.
    CacheWriteOnUntrustedTrigger,
    /// A job with a write permission may use the cache.
    CacheWithWritePermission(String),
    /// A workflow other than the gate can write commit statuses, and the job is not listed in
    /// [`STATUS_WRITERS`].
    StatusesOutsideGate(String),
    /// A PR-code job's artifact id is downloaded without a preceding [`ID_CHECK`] step on it.
    UncheckedArtifactId(String),
    /// A job of a [`COMMENT_TRIGGERS`] workflow checks out or fetches code other than BASE.
    PrCodeOnComment(String),
    /// A job uses `github` in an expression, other than a [`SAFE_GITHUB_PROPERTIES`] property,
    /// outside `env:`, `if:` and `concurrency:`.
    EventOutsideEnv(String),
    /// The approve job's permissions are not exactly [`APPROVE_PERMISSIONS`].
    ApprovePermissions,
    /// The candidate build runs cargo before a [`DELETE_EXPECTED`] step.
    ExpectedNotDeleted,
    /// The scoreboard's `on:` is not exactly [`SCOREBOARD_TRIGGERS`].
    ScoreboardTriggers,
    /// A scoreboard job is missing or its permissions are not exactly its
    /// [`SCOREBOARD_PERMISSIONS`] entry.
    ScoreboardPermissions(String),
    /// The scoreboard's `append` job does not run only on `main`, in the
    /// [`SCOREBOARD_ENVIRONMENT`].
    ScoreboardNotMainOnly,
    /// Live mode's `on:` is not exactly [`LIVE_TRIGGERS`], or its workflow-level `permissions`
    /// is not `{}`.
    LiveSettings,
    /// A live-mode job is missing or unlisted, or its permissions are not exactly its
    /// [`LIVE_PERMISSIONS`] entry.
    LivePermissions(String),
    /// A live-mode job of [`LIVE_ORACLE_JOBS`], or the workflow-level `env` it inherits, reads a
    /// secret or the workflow token, in any expression form.
    LiveCredentials,
    /// Live mode's `live` upload is archived, or the `report` job's download decompresses.
    LiveArtifacts,
    /// Live mode's `report` job's condition is not exactly [`LIVE_REPORT_IF`].
    LiveReportNotMainOnly,
    /// Live mode's `report` job does not wait for every job of [`LIVE_ORACLE_JOBS`], so a failed
    /// one would file nothing.
    LiveReportMissesJob,
    /// The Pages deploy's `on:` is not exactly [`PAGES_TRIGGERS`].
    PagesTriggers,
    /// A Pages job is missing or unlisted, or its permissions are not exactly its
    /// [`PAGES_PERMISSIONS`] entry.
    PagesPermissions(String),
    /// The Pages `deploy` job does not run only on `main`, in the [`PAGES_ENVIRONMENT`].
    PagesNotMainOnly,
    /// The Pages workflow's own `permissions` is not `{}`, or its runs can cancel one another.
    PagesWorkflowSettings,
    /// A Pages job does not set `cache-mode: none`, or uses a cache action.
    PagesCache(String),
    /// The Pages `build` job uploads without first running [`PAGES_ART_BUILD`].
    PagesArtBuild,
    /// The Pages `build` job has no [`PAGES_ART_GUARD`] step, or one after the upload or with an
    /// `if:` or `continue-on-error`.
    PagesArtGuard,
    /// The Pages `build` job's upload `path` is not [`PAGES_DIST`].
    PagesUploadPath,
    PagesAssetFetch,
    PagesAssetGuard,
    PagesSiteRelease,
    PagesSiteUrl,
    /// The Pages `smoke` job does not need `deploy`, has an `if:`, can fail without failing the
    /// run, or has no [`PAGES_SMOKE`] step, or one with an `if:`, `continue-on-error` or another environment
    /// than [`PAGES_SMOKE_ENV`].
    PagesSmoke,
    /// A workflow with a `pull_request*` trigger has a job that can write contents.
    ContentsWriteOnPullRequest(String),
    /// A job outside the gate and approve workflows can write issues or pull requests, and its
    /// workflow has a `pull_request*` or [`COMMENT_TRIGGERS`] trigger.
    ThreadWriteOnPrTrigger(String),
    /// A BASE job of the gate or approve workflow installs the toolchain without a preceding
    /// [`TOOLCHAIN_CHECK`] step.
    UncheckedToolchain(String),
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn load(text: &str) -> Yaml {
    let mut docs = YamlLoader::load_from_str(text).unwrap();
    assert_eq!(docs.len(), 1, "one YAML document per workflow");
    docs.remove(0)
}

fn workflow_text(file: &str) -> String {
    fs::read_to_string(workspace().join(".github/workflows").join(file)).unwrap()
}

fn workflow_files() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(workspace().join(".github/workflows"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".yml") || name.ends_with(".yaml"))
        .collect();
    names.sort();
    names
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

/// Every string scalar under `node`, keys included, except under `env`, `if` and `concurrency`
/// keys.
fn strings_outside_env<'a>(node: &'a Yaml, out: &mut Vec<&'a str>) {
    match node {
        Yaml::Hash(hash) => hash
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), Some("env" | "if" | "concurrency")))
            .for_each(|(key, value)| {
                strings(key, out);
                strings_outside_env(value, out);
            }),
        Yaml::Array(items) => items.iter().for_each(|item| strings_outside_env(item, out)),
        other => strings(other, out),
    }
}

/// Whether an expression in `text` uses the `github` context other than through a
/// [`SAFE_GITHUB_PROPERTIES`] property: `github.event…`, `github['event']`, `toJSON(github)`.
/// Expressions are case-insensitive, so `GITHUB.Event` counts too.
fn uses_unsafe_github(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    text.split("${{").skip(1).any(|rest| {
        let expression = rest.split_once("}}").map_or(rest, |(inner, _)| inner);
        expression.match_indices("github").any(|(at, _)| {
            let before = expression[..at].chars().next_back();
            if before.is_some_and(|c| is_word(c) || c == '.') {
                return false;
            }
            let after = &expression[at + "github".len()..];
            if after.starts_with(is_word) {
                return false;
            }
            let property: String = after
                .strip_prefix('.')
                .unwrap_or_default()
                .chars()
                .take_while(|&c| is_word(c))
                .collect();
            !SAFE_GITHUB_PROPERTIES.contains(&property.as_str())
        })
    })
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

/// Whether the job's effective permissions (its own, else the workflow's) can write `scope`,
/// or any scope when `scope` is `None`. Missing permissions mean the repository default, which
/// may be write, and any string but `read-all` counts as write.
fn can_write_scope(workflow: &Yaml, job: &Yaml, scope: Option<&str>) -> bool {
    let own = &job["permissions"];
    let permissions = if own.is_badvalue() {
        &workflow["permissions"]
    } else {
        own
    };
    match permissions {
        Yaml::Hash(_) => entries(permissions).iter().any(|(name, level)| {
            scope.is_none_or(|scope| scope == *name) && level.as_str() == Some("write")
        }),
        Yaml::String(all) => all != "read-all",
        _ => true,
    }
}

fn can_write(workflow: &Yaml, job: &Yaml) -> bool {
    can_write_scope(workflow, job, None)
}

fn cache_mode<'a>(workflow: &'a Yaml, job: &'a Yaml) -> Option<&'a str> {
    job["cache-mode"]
        .as_str()
        .or_else(|| workflow["cache-mode"].as_str())
}

fn triggers(workflow: &Yaml) -> Vec<&str> {
    match &workflow["on"] {
        Yaml::String(one) => vec![one.as_str()],
        Yaml::Array(list) => list.iter().filter_map(Yaml::as_str).collect(),
        map => entries(map).into_iter().map(|(name, _)| name).collect(),
    }
}

fn runs_pr_code(job: &Yaml) -> bool {
    steps(job).iter().any(|step| {
        action(step) == Some("actions/checkout")
            && (!step["with"]["ref"].is_badvalue() || !step["with"]["repository"].is_badvalue())
    })
}

/// The job named by `${{ needs.<job>.outputs.<output> }}`, if `text` is exactly that.
fn output_job(text: &str) -> Option<&str> {
    let inner = text.strip_prefix("${{ needs.")?.strip_suffix(" }}")?;
    let is_name = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'-' || b == b'_')
    };
    let (job, output) = inner.split_once(".outputs.")?;
    (is_name(job) && is_name(output)).then_some(job)
}

/// A download names one job output in `artifact-ids`, lands under `${{ runner.temp }}/`, keeps
/// the digest check, and has nothing that selects by name or reaches another run.
fn downloads_by_id(with: &Yaml) -> bool {
    let allowed = ["artifact-ids", "path", "digest-mismatch", "skip-decompress"];
    let digest = &with["digest-mismatch"];
    with["artifact-ids"].as_str().and_then(output_job).is_some()
        && with["path"]
            .as_str()
            .is_some_and(|path| path.starts_with("${{ runner.temp }}/"))
        && entries(with).iter().all(|(key, _)| allowed.contains(key))
        && (digest.is_badvalue() || digest.as_str() == Some("error"))
}

fn id_check(step: &Yaml) -> Option<(&str, Option<&str>)> {
    let keys = ["name", "if", "env", "run"];
    let only_keys = entries(step).iter().all(|(key, _)| keys.contains(key));
    let [("ARTIFACT_ID", id)] = entries(&step["env"])[..] else {
        return None;
    };
    if !only_keys || step["run"].as_str() != Some(ID_CHECK) {
        return None;
    }
    let when = &step["if"];
    let when = if when.is_badvalue() {
        None
    } else {
        Some(when.as_str()?)
    };
    Some((id.as_str()?, when))
}

fn allowed_command(run: &str) -> bool {
    if run == SUMMARY_SCRIPT {
        return true;
    }
    let line = run.strip_suffix(TO_OUTPUTS).unwrap_or(run);
    let plain = !line.contains(['\n', ';', '&', '|', '`', '<', '>']) && !line.contains("$(");
    plain
        && (EXACT_COMMANDS.contains(&line) || COMMAND_PREFIXES.iter().any(|p| line.starts_with(p)))
}

/// Facts about one job that the rules share.
struct JobCtx<'a> {
    file: &'a str,
    workflow: &'a Yaml,
    name: &'a str,
    job: &'a Yaml,
    pr_jobs: &'a [&'a str],
}

impl JobCtx<'_> {
    fn privileged(&self) -> bool {
        can_write(self.workflow, self.job)
            || (self.file == GATE && GATE_PRIVILEGED.contains(&self.name))
    }

    /// Whether the job may run only allowlisted commands: every privileged job, and every gate
    /// job but the named PR-code jobs, so no BASE gate job can fetch and run PR code.
    fn allowlisted(&self) -> bool {
        self.privileged() || (self.file == GATE && !GATE_PR_CODE_JOBS.contains(&self.name))
    }

    fn flag(&self, out: &mut Vec<Violation>, violation: fn(String) -> Violation) {
        out.push(violation(self.name.to_owned()));
    }
}

/// The rules for every job of every workflow.
fn lint_job(ctx: &JobCtx<'_>, out: &mut Vec<Violation>) {
    let job = ctx.job;
    if !job["uses"].is_badvalue() {
        ctx.flag(out, Violation::ReusableWorkflow);
    }
    if !job["runs-on"]
        .as_str()
        .is_some_and(|label| label.starts_with("ubuntu-"))
    {
        ctx.flag(out, Violation::Runner);
    }
    if can_write(ctx.workflow, job) && cache_mode(ctx.workflow, job) != Some("none") {
        ctx.flag(out, Violation::CacheWithWritePermission);
    }
    let listed = STATUS_WRITERS
        .iter()
        .any(|(file, name, _)| *file == ctx.file && *name == ctx.name);
    if ctx.file != GATE && !listed && can_write_scope(ctx.workflow, job, Some("statuses")) {
        ctx.flag(out, Violation::StatusesOutsideGate);
    }
    let base_job = [GATE, APPROVE].contains(&ctx.file) && !GATE_PR_CODE_JOBS.contains(&ctx.name);
    if base_job || (ctx.file == LIVE && ctx.name == "report") {
        let runs: Vec<&str> = steps(job)
            .iter()
            .filter_map(|s| s["run"].as_str())
            .collect();
        let install = runs
            .iter()
            .position(|run| run.starts_with("rustup toolchain install"));
        if install.is_some_and(|at| !runs[..at].contains(&TOOLCHAIN_CHECK)) {
            ctx.flag(out, Violation::UncheckedToolchain);
        }
    }
    let pr_triggered = triggers(ctx.workflow)
        .iter()
        .any(|t| t.starts_with("pull_request") || COMMENT_TRIGGERS.contains(t));
    let writes_threads = ["issues", "pull-requests"]
        .into_iter()
        .any(|scope| can_write_scope(ctx.workflow, job, Some(scope)));
    if ![GATE, APPROVE].contains(&ctx.file) && pr_triggered && writes_threads {
        ctx.flag(out, Violation::ThreadWriteOnPrTrigger);
    }
    let mut outside_env = Vec::new();
    strings_outside_env(job, &mut outside_env);
    if outside_env
        .iter()
        .any(|text| ![AUTHOR_ENVIRONMENT, HEAD_SHA_REF].contains(text) && uses_unsafe_github(text))
    {
        ctx.flag(out, Violation::EventOutsideEnv);
    }
    let fetches = steps(job).iter().any(|step| {
        let run = step["run"].as_str().unwrap_or_default();
        run.split_whitespace()
            .any(|word| FETCH_WORDS.contains(&word))
    });
    let on_comment = triggers(ctx.workflow)
        .iter()
        .any(|trigger| COMMENT_TRIGGERS.contains(trigger));
    if on_comment && (runs_pr_code(job) || fetches) {
        ctx.flag(out, Violation::PrCodeOnComment);
    }
    let mut fetched = false;
    let mut checked_ids = Vec::new();
    for step in steps(job) {
        lint_step(ctx, step, fetched, &checked_ids, out);
        let run = step["run"].as_str().unwrap_or_default();
        let git_fetch = run.contains("git") && run.split_whitespace().any(|word| word == "fetch");
        fetched |= action(step) == Some("actions/download-artifact") || git_fetch;
        checked_ids.extend(id_check(step));
    }
}

fn lint_step(
    ctx: &JobCtx<'_>,
    step: &Yaml,
    fetched: bool,
    checked_ids: &[(&str, Option<&str>)],
    out: &mut Vec<Violation>,
) {
    let with = &step["with"];
    match action(step) {
        Some("actions/checkout") if with["persist-credentials"].as_bool() != Some(false) => {
            ctx.flag(out, Violation::PersistedCredentials);
        }
        Some("actions/download-artifact") => {
            if !downloads_by_id(with) {
                ctx.flag(out, Violation::DownloadNotById);
            }
            let ids = with["artifact-ids"].as_str();
            let source = ids.and_then(output_job);
            let pr_artifact = source.is_some_and(|job| ctx.pr_jobs.contains(&job));
            if pr_artifact && with["skip-decompress"].as_bool() != Some(true) {
                ctx.flag(out, Violation::DecompressesPrArtifact);
            }
            let condition = step["if"].as_str();
            let checked = ids.is_some_and(|ids| {
                checked_ids
                    .iter()
                    .any(|&(id, when)| id == ids && when.is_none_or(|when| Some(when) == condition))
            });
            if pr_artifact && !checked {
                ctx.flag(out, Violation::UncheckedArtifactId);
            }
        }
        Some("actions/github-script") if mentions(&with["script"], "${{") => {
            ctx.flag(out, Violation::ExpressionInScript);
        }
        _ => {}
    }
    let Some(run) = step["run"].as_str() else {
        return;
    };
    if run.contains("${{") {
        ctx.flag(out, Violation::ExpressionInScript);
    }
    if fetched && (run.contains("cargo ") || run.contains("rustup ")) {
        ctx.flag(out, Violation::BuildAfterDownload);
    }
    if ctx.allowlisted() {
        let coverage = ctx.file == GATE && ctx.name == COVERAGE_JOB && run == COVERAGE_COMMAND;
        if !coverage && !allowed_command(run) {
            ctx.flag(out, Violation::UnlistedCommand);
        }
        if !run.starts_with("target/debug/tc-gate ") && run.contains("candidate") {
            ctx.flag(out, Violation::TouchesCandidate);
        }
    }
}

/// The gate's own rules for one job.
fn lint_gate_job(ctx: &JobCtx<'_>, out: &mut Vec<Violation>) {
    let (name, job) = (ctx.name, ctx.job);
    if name == BUILD_CANDIDATE {
        let runs: Vec<&str> = steps(job)
            .iter()
            .filter_map(|s| s["run"].as_str())
            .collect();
        let deleted = runs
            .iter()
            .position(|run| run.trim_end() == DELETE_EXPECTED);
        let built = runs.iter().position(|run| run.contains("cargo"));
        if deleted.is_none_or(|deleted| built.is_some_and(|built| built < deleted)) {
            out.push(Violation::ExpectedNotDeleted);
        }
    }
    let pr_code = runs_pr_code(job);
    let permissions = &job["permissions"];
    if permissions.is_badvalue() {
        ctx.flag(out, Violation::UndeclaredPermissions);
    }
    let privileged = has_permissions(permissions);
    if (pr_code || NO_PERMISSION_JOBS.contains(&name)) && privileged {
        ctx.flag(out, Violation::HasPermissions);
    }
    let token_free = !privileged || pr_code;
    let secrets = mentions(job, "secrets.") || !job["secrets"].is_badvalue();
    if secrets || (token_free && mentions(job, "github.token")) {
        ctx.flag(out, Violation::Secret);
    }
    if privileged && pr_code {
        ctx.flag(out, Violation::PrCodeWithPermissions);
    }
    let downloads = steps(job)
        .iter()
        .any(|step| action(step) == Some("actions/download-artifact"));
    if (pr_code || name == BUILD_CANDIDATE) && (downloads || !job["needs"].is_badvalue()) {
        ctx.flag(out, Violation::Downloads);
    }
    let cache_step = steps(job).iter().any(|step| {
        action(step).is_some_and(|a| a.starts_with("actions/cache") || a.ends_with("rust-cache"))
    });
    if cache_step || !job["cache-mode"].is_badvalue() {
        ctx.flag(out, Violation::CacheEnabled);
    }
    if pr_code && job["environment"].as_str() != Some(AUTHOR_ENVIRONMENT) {
        ctx.flag(out, Violation::NoEnvironment);
    }
}

/// Every violation in the workflow `file` parsed as `doc`.
fn lint(file: &str, doc: &Yaml) -> Vec<Violation> {
    let mut out = Vec::new();
    let jobs = entries(&doc["jobs"]);
    if file == GATE {
        if doc["on"] != load(GATE_TRIGGERS) {
            out.push(Violation::Triggers);
        }
        if has_permissions(&doc["permissions"]) {
            out.push(Violation::WorkflowPermissions);
        }
        if doc["cache-mode"].as_str() != Some("none") {
            out.push(Violation::WorkflowCache);
        }
        for required in NO_PERMISSION_JOBS {
            if !jobs.iter().any(|(name, _)| name == required) {
                out.push(Violation::MissingJob(required));
            }
        }
    }
    if file == APPROVE && !exactly(&doc["jobs"]["approve"]["permissions"], APPROVE_PERMISSIONS) {
        out.push(Violation::ApprovePermissions);
    }
    if file == SCOREBOARD {
        lint_scoreboard(doc, &mut out);
    }
    if file == LIVE {
        lint_live(doc, &mut out);
    }
    if file == PAGES {
        lint_pages(doc, &mut out);
    }
    if triggers(doc).iter().any(|t| t.starts_with("pull_request")) {
        for (name, job) in &jobs {
            if can_write_scope(doc, job, Some("contents")) {
                out.push(Violation::ContentsWriteOnPullRequest((*name).to_owned()));
            }
        }
    }
    let untrusted = triggers(doc).iter().any(|t| UNTRUSTED_TRIGGERS.contains(t));
    let writes_cache =
        |node: &Yaml| matches!(node["cache-mode"].as_str(), Some("write" | "write-only"));
    if untrusted && (writes_cache(doc) || jobs.iter().any(|(_, job)| writes_cache(job))) {
        out.push(Violation::CacheWriteOnUntrustedTrigger);
    }
    let pr_jobs: Vec<&str> = jobs
        .iter()
        .filter(|(_, job)| runs_pr_code(job))
        .map(|(name, _)| *name)
        .collect();
    for (name, job) in &jobs {
        let ctx = JobCtx {
            file,
            workflow: doc,
            name,
            job,
            pr_jobs: &pr_jobs,
        };
        lint_job(&ctx, &mut out);
        if file == GATE {
            lint_gate_job(&ctx, &mut out);
        }
    }
    out.extend(unpinned(doc));
    out
}

/// Whether `permissions` is a mapping of exactly the scopes and levels of `want`.
fn exactly(permissions: &Yaml, want: &str) -> bool {
    let sorted = |node: &Yaml| {
        let mut all: Vec<(String, Option<String>)> = entries(node)
            .into_iter()
            .map(|(scope, level)| (scope.to_owned(), level.as_str().map(str::to_owned)))
            .collect();
        all.sort();
        all
    };
    permissions.is_hash() && sorted(permissions) == sorted(&load(want))
}

/// The scoreboard's own rules: its triggers, its jobs' permissions, and `append` on `main` only.
fn lint_scoreboard(doc: &Yaml, out: &mut Vec<Violation>) {
    let mut on = triggers(doc);
    on.sort_unstable();
    if on != SCOREBOARD_TRIGGERS {
        out.push(Violation::ScoreboardTriggers);
    }
    for (job, permissions) in SCOREBOARD_PERMISSIONS {
        if !exactly(&doc["jobs"][*job]["permissions"], permissions) {
            out.push(Violation::ScoreboardPermissions((*job).to_owned()));
        }
    }
    let append = &doc["jobs"]["append"];
    if append["if"].as_str() != Some(MAIN_ONLY)
        || append["environment"].as_str() != Some(SCOREBOARD_ENVIRONMENT)
    {
        out.push(Violation::ScoreboardNotMainOnly);
    }
}

/// The live workflow's own rules: its triggers, no workflow-level permissions, exactly its two
/// jobs with their permissions, no credential in `live`, and `report` on `main` only.
fn lint_live(doc: &Yaml, out: &mut Vec<Violation>) {
    let mut on = triggers(doc);
    on.sort_unstable();
    if on != LIVE_TRIGGERS || has_permissions(&doc["permissions"]) {
        out.push(Violation::LiveSettings);
    }
    for (job, permissions) in LIVE_PERMISSIONS {
        if !exactly(&doc["jobs"][*job]["permissions"], permissions) {
            out.push(Violation::LivePermissions((*job).to_owned()));
        }
    }
    for (name, _) in entries(&doc["jobs"]) {
        if !LIVE_PERMISSIONS.iter().any(|(job, _)| *job == name) {
            out.push(Violation::LivePermissions(name.to_owned()));
        }
    }
    let live = &doc["jobs"]["live"];
    let oracle_jobs = LIVE_ORACLE_JOBS.map(|name| &doc["jobs"][name]);
    let mut texts = Vec::new();
    for job in oracle_jobs {
        strings(job, &mut texts);
    }
    strings(&doc["env"], &mut texts);
    let secrets = oracle_jobs.iter().any(|job| !job["secrets"].is_badvalue());
    if texts.iter().any(|text| reads_credential(text)) || secrets {
        out.push(Violation::LiveCredentials);
    }
    let uploads_unarchived = steps(live)
        .iter()
        .filter(|step| action(step) == Some("actions/upload-artifact"))
        .all(|step| step["with"]["archive"].as_bool() == Some(false));
    let downloads_raw = steps(&doc["jobs"]["report"])
        .iter()
        .filter(|step| action(step) == Some("actions/download-artifact"))
        .all(|step| step["with"]["skip-decompress"].as_bool() == Some(true));
    if !uploads_unarchived || !downloads_raw {
        out.push(Violation::LiveArtifacts);
    }
    if doc["jobs"]["report"]["if"].as_str() != Some(LIVE_REPORT_IF) {
        out.push(Violation::LiveReportNotMainOnly);
    }
    let needs = &doc["jobs"]["report"]["needs"];
    let waits_for = |name: &str| {
        needs.as_str() == Some(name)
            || needs
                .as_vec()
                .is_some_and(|list| list.iter().any(|job| job.as_str() == Some(name)))
    };
    if !LIVE_ORACLE_JOBS.iter().all(|job| waits_for(job)) {
        out.push(Violation::LiveReportMissesJob);
    }
}

/// Whether an expression in `text` reads a secret or the workflow token: it names `secrets` in
/// any form, or `github` other than through a [`SAFE_GITHUB_PROPERTIES`] property but `token`
/// (`github.token`, `github['token']`, `toJSON(github)`). Expressions are case-insensitive.
fn reads_credential(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    text.split("${{").skip(1).any(|rest| {
        let expression = rest.split_once("}}").map_or(rest, |(inner, _)| inner);
        let named = |name: &'static str| -> Vec<&str> {
            expression
                .match_indices(name)
                .filter_map(|(at, _)| {
                    let before = expression[..at].chars().next_back();
                    let after = &expression[at + name.len()..];
                    let whole = !before.is_some_and(|c| is_word(c) || c == '.')
                        && !after.starts_with(is_word);
                    whole.then_some(after)
                })
                .collect()
        };
        !named("secrets").is_empty()
            || named("github").into_iter().any(|after| {
                let property: String = after
                    .strip_prefix('.')
                    .unwrap_or_default()
                    .chars()
                    .take_while(|&c| is_word(c))
                    .collect();
                property == "token" || !SAFE_GITHUB_PROPERTIES.contains(&property.as_str())
            })
    })
}

/// The Pages deploy's own rules: its triggers, its jobs and their permissions, `deploy` on `main`
/// only, in its environment, no cache, the class art in the uploaded site, and the smoke test
/// after `deploy`.
fn lint_pages(doc: &Yaml, out: &mut Vec<Violation>) {
    if doc["on"] != load(PAGES_TRIGGERS) {
        out.push(Violation::PagesTriggers);
    }
    for (job, permissions) in PAGES_PERMISSIONS {
        if !exactly(&doc["jobs"][*job]["permissions"], permissions) {
            out.push(Violation::PagesPermissions((*job).to_owned()));
        }
    }
    for (name, _) in entries(&doc["jobs"]) {
        if !PAGES_PERMISSIONS.iter().any(|(job, _)| *job == name) {
            out.push(Violation::PagesPermissions(name.to_owned()));
        }
    }
    let deploy = &doc["jobs"]["deploy"];
    if deploy["if"].as_str() != Some(MAIN_ONLY)
        || deploy["environment"]["name"].as_str() != Some(PAGES_ENVIRONMENT)
    {
        out.push(Violation::PagesNotMainOnly);
    }
    if has_permissions(&doc["permissions"])
        || doc["concurrency"]["cancel-in-progress"].as_bool() != Some(false)
    {
        out.push(Violation::PagesWorkflowSettings);
    }
    for (name, job) in entries(&doc["jobs"]) {
        let cache_step = steps(job).iter().any(|step| {
            action(step)
                .is_some_and(|a| a.starts_with("actions/cache") || a.ends_with("rust-cache"))
        });
        if cache_step || job["cache-mode"].as_str() != Some("none") {
            out.push(Violation::PagesCache(name.to_owned()));
        }
    }
    lint_pages_build(&doc["jobs"]["build"], out);
    lint_pages_smoke(&doc["jobs"]["smoke"], out);
    lint_pages_site_url(doc, out);
}

fn lint_pages_site_url(doc: &Yaml, out: &mut Vec<Violation>) {
    let set = doc["env"][PAGES_SITE_URL]
        .as_str()
        .is_some_and(|url| !url.is_empty());
    let overridden = ["build", "smoke"].iter().any(|job| {
        let job = &doc["jobs"][*job];
        steps(job)
            .iter()
            .chain([job])
            .any(|node| !node["env"][PAGES_SITE_URL].is_badvalue())
    });
    if !set || overridden {
        out.push(Violation::PagesSiteUrl);
    }
}

/// Whether `step` always runs and fails its job when it fails: no `if:` and no
/// `continue-on-error`.
fn unconditional(step: &Yaml) -> bool {
    step["if"].is_badvalue() && step["continue-on-error"].is_badvalue()
}

/// The Pages `build` job builds the class art, checks it is in the site before the upload, and
/// uploads the site directory.
fn lint_pages_build(build: &Yaml, out: &mut Vec<Violation>) {
    let steps = steps(build);
    let upload = steps
        .iter()
        .position(|step| action(step) == Some("actions/upload-pages-artifact"));
    let before_upload = &steps[..upload.unwrap_or(0)];
    if !before_upload
        .iter()
        .any(|step| step["run"].as_str() == Some(PAGES_ART_BUILD))
    {
        out.push(Violation::PagesArtBuild);
    }
    let guards: Vec<usize> = (0..steps.len())
        .filter(|&i| steps[i]["run"].as_str() == Some(PAGES_ART_GUARD))
        .collect();
    let misplaced = guards
        .iter()
        .any(|&i| upload.is_none_or(|upload| i > upload) || !unconditional(&steps[i]));
    if guards.is_empty() || misplaced {
        out.push(Violation::PagesArtGuard);
    }
    if upload.is_none_or(|i| steps[i]["with"]["path"].as_str() != Some(PAGES_DIST)) {
        out.push(Violation::PagesUploadPath);
    }
    let at = |run: &str| -> Vec<usize> {
        (0..steps.len())
            .filter(|&i| steps[i]["run"].as_str() == Some(run))
            .collect()
    };
    let build_at = at(PAGES_SITE_BUILD);
    let deep_links_at = at(PAGES_DEEP_LINKS);
    let release_at = at(PAGES_SITE_RELEASE);
    let upload_at = Vec::from_iter(upload);
    let rules = [
        (
            PAGES_ASSET_FETCH,
            vec![],
            vec![&build_at, &upload_at],
            Violation::PagesAssetFetch,
        ),
        (
            PAGES_ASSET_GUARD,
            vec![&build_at],
            vec![&release_at, &upload_at],
            Violation::PagesAssetGuard,
        ),
        (
            PAGES_SITE_RELEASE,
            vec![&build_at, &deep_links_at],
            vec![&upload_at],
            Violation::PagesSiteRelease,
        ),
    ];
    for (run, after, before, violation) in rules {
        let found = at(run);
        let placed = !found.is_empty()
            && after.iter().all(|anchors| !anchors.is_empty())
            && found.iter().all(|&i| {
                unconditional(&steps[i])
                    && after.iter().flat_map(|a| a.iter()).all(|&a| a < i)
                    && before.iter().flat_map(|b| b.iter()).all(|&b| i < b)
            });
        if !placed {
            out.push(violation);
        }
    }
}

/// The Pages `smoke` job runs whenever `deploy` succeeds and fails the run when the deployed site
/// fails [`PAGES_SMOKE`].
fn lint_pages_smoke(smoke: &Yaml, out: &mut Vec<Violation>) {
    let needs = &smoke["needs"];
    let needs_deploy = needs.as_str() == Some("deploy")
        || needs
            .as_vec()
            .is_some_and(|jobs| jobs.iter().any(|job| job.as_str() == Some("deploy")));
    let runs: Vec<&Yaml> = steps(smoke)
        .iter()
        .filter(|step| step["run"].as_str() == Some(PAGES_SMOKE))
        .collect();
    let smoked = !runs.is_empty()
        && runs.iter().all(|step| {
            unconditional(step)
                && PAGES_SMOKE_ENV
                    .iter()
                    .all(|(key, value)| step["env"][*key].as_str() == Some(value))
        });
    if !needs_deploy || !unconditional(smoke) || !smoked {
        out.push(Violation::PagesSmoke);
    }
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
fn every_workflow_passes_the_lint() {
    let files = workflow_files();
    for required in [GATE, APPROVE, SCOREBOARD, LIVE, PAGES] {
        assert!(files.contains(&required.to_owned()), "{files:?}");
    }
    for file in files {
        assert_eq!(lint(&file, &load(&workflow_text(&file))), [], "{file}");
    }
}

#[test]
fn load_rejects_duplicate_job_and_step_keys() {
    let duplicate_job = "jobs:\n  a:\n    runs-on: ubuntu-24.04\n  a:\n    runs-on: ubuntu-24.04\n";
    let duplicate_step_key = "jobs:\n  a:\n    steps:\n      - run: x\n        run: y\n";
    for text in [duplicate_job, duplicate_step_key] {
        assert!(YamlLoader::load_from_str(text).is_err(), "{text}");
    }
}

#[test]
fn unpinned_tags_branches_local_and_docker_actions_are_found() {
    let doc = load(
        "jobs:
  b:
    steps:
      - uses: actions/checkout@v7
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b
      - uses: ./local
      - uses: docker://alpine@sha256:0000000000000000000000000000000000000000000000000000000000000000
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1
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
            "actions/checkout@v7",
            "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b",
            "./local",
            "docker://alpine@sha256:0000000000000000000000000000000000000000000000000000000000000000",
        ]
    );
}

/// The lint of `file` with its single `from` replaced by `to`.
fn planted(file: &str, from: &str, to: &str) -> Vec<Violation> {
    let text = workflow_text(file);
    assert_eq!(text.matches(from).count(), 1, "{from:?}");
    lint(file, &load(&text.replacen(from, to, 1)))
}

/// The lint of `file` with the first `from` in job `job`'s block replaced by `to`. The block runs
/// from `  <job>:` to the next line indented by exactly two spaces.
fn planted_in(file: &str, job: &str, from: &str, to: &str) -> Vec<Violation> {
    let text = workflow_text(file);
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
    let text = format!(
        "{}{edited}{}",
        lines[..start].concat(),
        lines[end..].concat()
    );
    lint(file, &load(&text))
}

/// Inserts `extra` as the first steps of job `job` in the gate.
fn plant_step(job: &str, extra: &str) -> Vec<Violation> {
    planted_in(GATE, job, "    steps:\n", &format!("    steps:\n{extra}"))
}

fn name(job: &str) -> String {
    job.to_owned()
}

fn assert_found(cases: &[(&str, Vec<Violation>, Vec<Violation>)]) {
    for (case, found, expected) in cases {
        assert_eq!(found, expected, "{case}");
    }
}

const CHECKOUT: &str = "      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1\n        with:\n";

#[test]
fn lint_gate_finds_planted_trigger_permission_and_secret_violations() {
    assert_found(&[
        (
            "a pull_request trigger",
            planted(GATE, "\non:\n", "\non:\n  pull_request:\n"),
            vec![Violation::Triggers],
        ),
        (
            "workflow-level permissions",
            planted(GATE, "\npermissions: {}\n", "\npermissions: write-all\n"),
            vec![Violation::WorkflowPermissions],
        ),
        (
            "collect with a read token",
            planted_in(
                GATE,
                "collect",
                "permissions: {}",
                "permissions:\n      contents: read",
            ),
            vec![Violation::HasPermissions(name("collect"))],
        ),
        (
            "build-candidate inheriting the default permissions",
            planted_in(GATE, BUILD_CANDIDATE, "    permissions: {}\n", ""),
            vec![
                Violation::UndeclaredPermissions(name(BUILD_CANDIDATE)),
                Violation::HasPermissions(name(BUILD_CANDIDATE)),
                Violation::PrCodeWithPermissions(name(BUILD_CANDIDATE)),
            ],
        ),
        (
            "a secret in collect",
            planted_in(
                GATE,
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
    ]);
}

#[test]
fn lint_gate_finds_planted_checkout_and_environment_violations() {
    assert_found(&[
        (
            "evaluate checking out the PR head",
            planted_in(
                GATE,
                "evaluate",
                CHECKOUT,
                &format!(
                    "{CHECKOUT}          ref: ${{{{ github.event.pull_request.head.ref }}}}\n"
                ),
            ),
            vec![
                Violation::EventOutsideEnv(name("evaluate")),
                Violation::HasPermissions(name("evaluate")),
                Violation::Secret(name("evaluate")),
                Violation::PrCodeWithPermissions(name("evaluate")),
                Violation::Downloads(name("evaluate")),
                Violation::NoEnvironment(name("evaluate")),
            ],
        ),
        (
            "plan switching to the fetched head",
            planted_in(
                GATE,
                "plan",
                "origin \"$HEAD_SHA\"",
                "origin \"$HEAD_SHA\" && git checkout FETCH_HEAD",
            ),
            vec![Violation::UnlistedCommand(name("plan"))],
        ),
        (
            "a PR-code job without an environment",
            planted_in(
                GATE,
                "coverage-candidate",
                "    environment: >-\n",
                "    x-environment: >-\n",
            ),
            vec![Violation::NoEnvironment(name("coverage-candidate"))],
        ),
        (
            "a misspelt environment",
            planted_in(GATE, BUILD_CANDIDATE, "'gate-external'", "'gate-externa1'"),
            vec![
                Violation::EventOutsideEnv(name(BUILD_CANDIDATE)),
                Violation::NoEnvironment(name(BUILD_CANDIDATE)),
            ],
        ),
    ]);
}

#[test]
fn lint_gate_finds_planted_download_violations() {
    assert_found(&[
        (
            "a download in build-candidate",
            plant_step(
                BUILD_CANDIDATE,
                "      - uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333\n        with:\n          artifact-ids: ${{ needs.plan.outputs.artifact-id }}\n          path: ${{ runner.temp }}/plan/\n",
            ),
            vec![
                Violation::BuildAfterDownload(name(BUILD_CANDIDATE)),
                Violation::BuildAfterDownload(name(BUILD_CANDIDATE)),
                Violation::Downloads(name(BUILD_CANDIDATE)),
            ],
        ),
        (
            "build-candidate waiting on plan",
            planted_in(
                GATE,
                BUILD_CANDIDATE,
                "    permissions: {}\n",
                "    permissions: {}\n    needs: [plan]\n",
            ),
            vec![Violation::Downloads(name(BUILD_CANDIDATE))],
        ),
        (
            "a download by name",
            planted_in(
                GATE,
                "evaluate",
                "artifact-ids: ${{ needs.collect.outputs.artifact-id }}",
                "name: results",
            ),
            vec![Violation::DownloadNotById(name("evaluate"))],
        ),
        (
            "a download from another run",
            planted_in(
                GATE,
                "collect",
                "          path: ${{ runner.temp }}/plan/\n",
                "          path: ${{ runner.temp }}/plan/\n          run-id: 1\n",
            ),
            vec![Violation::DownloadNotById(name("collect"))],
        ),
        (
            "a download into the checkout",
            planted_in(
                GATE,
                "collect",
                "path: ${{ runner.temp }}/plan/",
                "path: plan/",
            ),
            vec![Violation::DownloadNotById(name("collect"))],
        ),
        (
            "the candidate unzipped",
            planted_in(GATE, "collect", "          skip-decompress: true\n", ""),
            vec![Violation::DecompressesPrArtifact(name("collect"))],
        ),
        (
            "cargo after a download",
            planted_in(
                GATE,
                "collect",
                "      - name: Run the candidate",
                "      - run: cargo build --locked --package tc-gate\n      - name: Run the candidate",
            ),
            vec![Violation::BuildAfterDownload(name("collect"))],
        ),
    ]);
}

#[test]
fn lint_gate_finds_planted_candidate_cache_credential_and_script_violations() {
    let rust_cache = "      - uses: Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0\n";
    assert_found(&[
        (
            "evaluate hashing the candidate in shell",
            planted_in(
                GATE,
                "evaluate",
                "      - name: Job summary\n",
                "      - run: rustup run sha256sum candidate-bin\n      - name: Job summary\n",
            ),
            vec![
                Violation::BuildAfterDownload(name("evaluate")),
                Violation::TouchesCandidate(name("evaluate")),
            ],
        ),
        (
            "a cache step in a PR-code job",
            plant_step(BUILD_CANDIDATE, rust_cache),
            vec![Violation::CacheEnabled(name(BUILD_CANDIDATE))],
        ),
        (
            "a job-level cache-mode",
            planted_in(
                GATE,
                "evaluate",
                "    permissions:\n",
                "    cache-mode: read\n    permissions:\n",
            ),
            vec![
                Violation::CacheWithWritePermission(name("evaluate")),
                Violation::CacheEnabled(name("evaluate")),
            ],
        ),
        (
            "a workflow cache that saves",
            planted(GATE, "\ncache-mode: none\n", "\ncache-mode: write\n"),
            vec![
                Violation::WorkflowCache,
                Violation::CacheWriteOnUntrustedTrigger,
                Violation::CacheWithWritePermission(name("evaluate")),
                Violation::CacheWithWritePermission(name("plan-failed")),
            ],
        ),
        (
            "persisted credentials",
            planted_in(
                GATE,
                BUILD_CANDIDATE,
                "          persist-credentials: false\n",
                "",
            ),
            vec![Violation::PersistedCredentials(name(BUILD_CANDIDATE))],
        ),
        (
            "a PR title interpolated into a script",
            planted_in(
                GATE,
                "build-candidate",
                "run: cp target/",
                "run: echo \"${{ github.event.pull_request.title }}\" && cp target/",
            ),
            vec![
                Violation::EventOutsideEnv(name(BUILD_CANDIDATE)),
                Violation::ExpressionInScript(name(BUILD_CANDIDATE)),
            ],
        ),
        (
            "an expression in a github-script script",
            planted_in(
                GATE,
                "plan-failed",
                "sha: process.env.HEAD_SHA,",
                "sha: '${{ github.event.pull_request.head.sha }}',",
            ),
            vec![
                Violation::EventOutsideEnv(name("plan-failed")),
                Violation::ExpressionInScript(name("plan-failed")),
            ],
        ),
    ]);
}

#[test]
fn lint_finds_planted_violations_in_other_workflows() {
    assert_found(&[
        (
            "a download by pattern",
            planted_in(
                "fuzz.yml",
                "report",
                "artifact-ids: ${{ needs.fuzz.outputs.xml_parse }}",
                "pattern: crash-*",
            ),
            vec![Violation::DownloadNotById(name("report"))],
        ),
        (
            "a write job that may use the cache",
            planted_in("fuzz.yml", "report", "    cache-mode: none\n", ""),
            vec![Violation::CacheWithWritePermission(name("report"))],
        ),
        (
            "an unlisted command in a write job",
            planted_in(
                "fuzz.yml",
                "report",
                "run: .github/scripts/fuzz-report.sh",
                "run: bash .github/scripts/fuzz-report.sh",
            ),
            vec![Violation::UnlistedCommand(name("report"))],
        ),
        (
            "statuses outside the gate",
            planted_in(
                "fuzz.yml",
                "report",
                "      issues: write\n",
                "      issues: write\n      statuses: write\n",
            ),
            vec![Violation::StatusesOutsideGate(name("report"))],
        ),
        (
            "a self-hosted runner",
            planted_in(
                "ci.yml",
                "rust",
                "runs-on: ubuntu-24.04",
                "runs-on: self-hosted",
            ),
            vec![Violation::Runner(name("rust"))],
        ),
        (
            "a reusable workflow call",
            planted_in(
                "ci.yml",
                "rust",
                "    runs-on: ubuntu-24.04\n",
                "    runs-on: ubuntu-24.04\n    uses: o/r/.github/workflows/x.yml@3d3c42e5aac5ba805825da76410c181273ba90b1\n",
            ),
            vec![Violation::ReusableWorkflow(name("rust"))],
        ),
        (
            "an untrusted trigger that writes the cache",
            planted(
                "ci.yml",
                "\non:\n",
                "\ncache-mode: write-only\non:\n  workflow_run:\n    workflows: [x]\n",
            ),
            vec![Violation::CacheWriteOnUntrustedTrigger],
        ),
    ]);
}

#[test]
fn lint_gate_missing_required_jobs_are_reported() {
    let text = "on:
  pull_request_target:
    branches: [main]
    types: [opened, synchronize, reopened, edited]
permissions: {}
cache-mode: none
jobs: {}
";
    let found = lint(GATE, &load(text));
    assert_eq!(
        found,
        [
            Violation::MissingJob("build-candidate"),
            Violation::MissingJob("collect"),
        ]
    );
}

#[test]
fn lint_gate_finds_planted_environment_and_head_checkout_violations() {
    let fetch = "      - run: git -c core.hooksPath=/dev/null fetch --no-tags --quiet origin \"$HEAD_SHA\"\n";
    assert_found(&[
        (
            "the author-only environment",
            planted_in(
                GATE,
                BUILD_CANDIDATE,
                "${{ github.event.pull_request.head.repo.full_name == github.repository\n      && ",
                "${{ ",
            ),
            vec![
                Violation::EventOutsideEnv(name(BUILD_CANDIDATE)),
                Violation::NoEnvironment(name(BUILD_CANDIDATE)),
            ],
        ),
        (
            "a fetch and a checkout of the head in separate steps",
            planted_in(
                GATE,
                "collect",
                "      - name: Build tc-gate\n",
                &format!(
                    "{fetch}      - run: git checkout FETCH_HEAD\n      - name: Build tc-gate\n"
                ),
            ),
            vec![
                Violation::UnlistedCommand(name("collect")),
                Violation::BuildAfterDownload(name("collect")),
            ],
        ),
        (
            "a worktree of the head",
            planted_in(
                GATE,
                "coverage-base",
                "      - name: Measure line coverage\n",
                "      - run: git worktree add ../head \"$HEAD_SHA\"\n      - name: Measure line coverage\n",
            ),
            vec![Violation::UnlistedCommand(name("coverage-base"))],
        ),
        (
            "a toolchain install before the legacy toolchain check",
            planted_in(
                GATE,
                "evaluate",
                "        run: test ! -e rust-toolchain\n",
                "        run: echo skipped\n",
            ),
            vec![
                Violation::UncheckedToolchain(name("evaluate")),
                Violation::UnlistedCommand(name("evaluate")),
            ],
        ),
        (
            "the coverage measurement outside coverage-base",
            plant_step("evaluate", &format!("      - run: {COVERAGE_COMMAND}\n")),
            vec![Violation::UnlistedCommand(name("evaluate"))],
        ),
    ]);
}

#[test]
fn lint_gate_finds_planted_artifact_id_violations() {
    assert_found(&[
        (
            "an unchecked candidate artifact id",
            planted_in(
                GATE,
                "collect",
                "        run: '[[ \"$ARTIFACT_ID\" =~ ^[0-9]+$ ]]'\n",
                "        run: 'true'\n",
            ),
            vec![
                Violation::UnlistedCommand(name("collect")),
                Violation::UncheckedArtifactId(name("collect")),
            ],
        ),
        (
            "an id check that never runs",
            planted_in(
                GATE,
                "collect",
                "      - name: Check the artifact id from build-candidate\n",
                "      - name: Check the artifact id from build-candidate\n        if: false\n",
            ),
            vec![Violation::UncheckedArtifactId(name("collect"))],
        ),
        (
            "an id check whose failure is ignored",
            planted_in(
                GATE,
                "collect",
                "      - name: Check the artifact id from build-candidate\n",
                "      - name: Check the artifact id from build-candidate\n        continue-on-error: true\n",
            ),
            vec![Violation::UncheckedArtifactId(name("collect"))],
        ),
        (
            "an id check under another condition than its download",
            planted_in(
                GATE,
                "evaluate",
                "        if: ${{ needs.coverage-candidate.outputs.artifact-id != '' }}\n        env:\n",
                "        if: ${{ needs.plan.outputs.artifact-id != '' }}\n        env:\n",
            ),
            vec![Violation::UncheckedArtifactId(name("evaluate"))],
        ),
    ]);
}

/// Whether `found` flags a status write in job `job`.
fn flags_statuses(found: &[Violation], job: &str) -> bool {
    found.contains(&Violation::StatusesOutsideGate(name(job)))
}

#[test]
fn lint_finds_status_writes_outside_the_gate_from_effective_permissions() {
    let top = "\npermissions:\n  contents: read\n";
    let cases = [
        (
            "workflow-level statuses",
            "\npermissions:\n  contents: read\n  statuses: write\n",
        ),
        ("workflow-level write-all", "\npermissions: write-all\n"),
        ("no permissions block", "\n"),
    ];
    for (case, to) in cases {
        assert!(
            flags_statuses(&planted("repro.yml", top, to), "repro"),
            "{case}"
        );
    }
    let read_all = planted("repro.yml", top, "\npermissions: read-all\n");
    assert!(!flags_statuses(&read_all, "repro"));
}

#[test]
fn lint_finds_issue_and_pull_request_writes_on_pr_and_comment_triggers() {
    let schedule = "  schedule:\n";
    let flagged = Violation::ThreadWriteOnPrTrigger(name("report"));
    for trigger in [
        "pull_request",
        "pull_request_target",
        "pull_request_review",
        "issue_comment",
        "discussion_comment",
    ] {
        let found = planted(
            "gate-selftest.yml",
            schedule,
            &format!("  {trigger}:\n{schedule}"),
        );
        assert!(found.contains(&flagged), "{trigger}: {found:?}");
    }
    let on_pr = |permissions: &str| {
        let text = workflow_text("gate-selftest.yml")
            .replacen(schedule, &format!("  pull_request:\n{schedule}"), 1)
            .replacen("      issues: write\n", permissions, 1);
        lint("gate-selftest.yml", &load(&text))
    };
    assert!(on_pr("      pull-requests: write\n").contains(&flagged));
    assert!(!on_pr("      issues: read\n").contains(&flagged));
}

#[test]
fn lint_approve_finds_planted_pr_code_and_comment_text_violations() {
    let checkout = "          persist-credentials: false\n";
    let fetch = "      - run: git fetch origin \"refs/pull/$PR_NUMBER/head\"\n";
    let script_step = "      - uses: actions/github-script@3a2844b7e9c422d3c10d287c895573f7108da1b3\n        \
                       with:\n          script: console.log(process.env.BODY)\n          \
                       previews: ${{ github.event.comment.body }}\n";
    let approve = "      - name: Set the approval status\n";
    assert_found(&[
        (
            "a checkout of the PR head",
            planted(
                APPROVE,
                checkout,
                &format!(
                    "{checkout}          ref: refs/pull/${{{{ github.event.issue.number }}}}/head\n"
                ),
            ),
            vec![
                Violation::EventOutsideEnv(name("approve")),
                Violation::PrCodeOnComment(name("approve")),
            ],
        ),
        (
            "a fetch of the PR head",
            planted(APPROVE, approve, &format!("{fetch}{approve}")),
            vec![
                Violation::PrCodeOnComment(name("approve")),
                Violation::UnlistedCommand(name("approve")),
            ],
        ),
        (
            "the comment interpolated into a script",
            planted(
                APPROVE,
                "--comment-id \"$COMMENT_ID\"",
                "--comment \"${{ github.event.comment.body }}\"",
            ),
            vec![
                Violation::EventOutsideEnv(name("approve")),
                Violation::ExpressionInScript(name("approve")),
            ],
        ),
        (
            "the comment in an action input",
            planted(APPROVE, approve, &format!("{script_step}{approve}")),
            vec![Violation::EventOutsideEnv(name("approve"))],
        ),
        (
            "the comment through env",
            planted(
                APPROVE,
                "          COMMENT_ID: ",
                "          BODY: ${{ github.event.comment.body }}\n          COMMENT_ID: ",
            ),
            vec![],
        ),
    ]);
}

#[test]
fn lint_finds_event_expressions_outside_env_in_any_form() {
    let id = "--comment-id \"$COMMENT_ID\"";
    let in_script = |expression: &str| {
        let found = planted(APPROVE, id, &format!("--comment \"{expression}\""));
        assert!(found.contains(&Violation::ExpressionInScript(name("approve"))));
        found.contains(&Violation::EventOutsideEnv(name("approve")))
    };
    for expression in [
        "${{ github['event']['comment']['body'] }}",
        "${{ github[\"event\"].comment.body }}",
        "${{ toJSON(github.event) }}",
        "${{ toJSON(github) }}",
        "${{ github.head_ref }}",
        "${{ format('{0}', github.event.comment.body) }}",
    ] {
        assert!(in_script(expression), "{expression}");
    }
    for expression in [
        "${{ github.repository }}",
        "${{ github.run_id }}",
        "${{ inputs.github }}",
    ] {
        assert!(!in_script(expression), "{expression}");
    }
    let checkout = "          persist-credentials: false\n";
    let input = |value: &str| {
        planted(
            APPROVE,
            checkout,
            &format!("{checkout}          path: {value}\n"),
        )
    };
    assert_eq!(
        input("${{ github.event.issue.title }}"),
        [Violation::EventOutsideEnv(name("approve"))]
    );
    assert_eq!(input("x-${{ github.sha }}"), []);
    for value in [
        "${{ GITHUB.event.comment.body }}",
        "${{ Github.Event.Comment.Body }}",
        "${{ github.ref }}",
        "${{ github.REF_name }}",
    ] {
        assert_eq!(
            input(value),
            [Violation::EventOutsideEnv(name("approve"))],
            "{value}"
        );
    }
    assert_eq!(input("${{ GITHUB.REPOSITORY }}"), []);
}

#[test]
fn lint_finds_pr_code_on_every_comment_trigger_and_pins_approve_permissions() {
    let trigger = "  issue_comment:";
    let fetch = "      - run: git fetch origin \"refs/pull/$PR_NUMBER/head\"\n";
    let approve = "      - name: Set the approval status\n";
    let text = workflow_text(APPROVE).replacen(approve, &format!("{fetch}{approve}"), 1);
    for other in [
        "pull_request_review",
        "pull_request_review_comment",
        "discussion_comment",
    ] {
        let text = text.replacen(trigger, &format!("  {other}:"), 1);
        let found = lint(APPROVE, &load(&text));
        assert!(
            found.contains(&Violation::PrCodeOnComment(name("approve"))),
            "{other}: {found:?}"
        );
    }
    let permissions = "      statuses: write\n      pull-requests: read\n";
    assert_found(&[
        (
            "a wider token",
            planted(
                APPROVE,
                permissions,
                &format!("{permissions}      contents: write\n"),
            ),
            vec![Violation::ApprovePermissions],
        ),
        (
            "a narrower token",
            planted(APPROVE, permissions, "      statuses: write\n"),
            vec![Violation::ApprovePermissions],
        ),
        (
            "write instead of read",
            planted(
                APPROVE,
                permissions,
                "      statuses: write\n      pull-requests: write\n",
            ),
            vec![Violation::ApprovePermissions],
        ),
    ]);
}

#[test]
fn lint_pins_the_scoreboard_triggers_permissions_and_main_only_append() {
    let score = "      contents: read\n";
    let append = "      contents: write\n";
    let main_only = format!("    if: {MAIN_ONLY}\n");
    assert_found(&[
        (
            "a pull request trigger",
            planted(SCOREBOARD, "  workflow_dispatch:\n", "  pull_request:\n"),
            vec![
                Violation::ScoreboardTriggers,
                Violation::ContentsWriteOnPullRequest(name("append")),
            ],
        ),
        (
            "an extra trigger",
            planted(
                SCOREBOARD,
                "  workflow_dispatch:\n",
                "  workflow_dispatch:\n  push:\n",
            ),
            vec![Violation::ScoreboardTriggers],
        ),
        (
            "a score job with another scope",
            planted_in(
                SCOREBOARD,
                "score",
                score,
                &format!("{score}      issues: read\n"),
            ),
            vec![Violation::ScoreboardPermissions(name("score"))],
        ),
        (
            "an append job with more than contents",
            planted_in(
                SCOREBOARD,
                "append",
                append,
                &format!("{append}      issues: write\n"),
            ),
            vec![Violation::ScoreboardPermissions(name("append"))],
        ),
        (
            "an append job on any ref",
            planted_in(SCOREBOARD, "append", &main_only, ""),
            vec![Violation::ScoreboardNotMainOnly],
        ),
        (
            "an append job outside its environment",
            planted_in(SCOREBOARD, "append", "    environment: scoreboard\n", ""),
            vec![Violation::ScoreboardNotMainOnly],
        ),
    ]);
}

#[test]
fn lint_requires_the_live_report_to_wait_for_every_oracle_job() {
    for (from, to) in [
        ("needs: [live, l6]", "needs: live"),
        ("needs: [live, l6]", "needs: [l6]"),
    ] {
        assert_eq!(
            planted(LIVE, from, to),
            vec![Violation::LiveReportMissesJob],
            "{to}"
        );
    }
    assert_eq!(
        planted(LIVE, "needs: [live, l6]", "needs: [l6, live]"),
        vec![]
    );
}

#[test]
fn lint_pins_live_mode_triggers_permissions_credentials_and_main_only_report() {
    let fetch = "      - run: cargo xtask pob fetch\n";
    let with_env = |env: &str| format!("{fetch}        env:\n          {env}\n");
    let cases = [
        (
            "pull_request trigger",
            planted(
                LIVE,
                "  workflow_dispatch:\n",
                "  workflow_dispatch:\n  pull_request:\n",
            ),
            vec![
                Violation::LiveSettings,
                Violation::ThreadWriteOnPrTrigger(name("report")),
            ],
        ),
        (
            "workflow permissions",
            planted(
                LIVE,
                "\npermissions: {}\n",
                "\npermissions:\n  contents: read\n",
            ),
            vec![Violation::LiveSettings],
        ),
        (
            "live with a token scope",
            planted_in(
                LIVE,
                "live",
                "    permissions: {}\n",
                "    permissions:\n      contents: read\n",
            ),
            vec![Violation::LivePermissions(name("live"))],
        ),
        (
            "report writing contents",
            planted_in(
                LIVE,
                "report",
                "      contents: read\n",
                "      contents: write\n",
            ),
            vec![Violation::LivePermissions(name("report"))],
        ),
        (
            "an extra job",
            planted(
                LIVE,
                "\n  report:\n",
                "\n  extra:\n    runs-on: ubuntu-24.04\n    permissions: {}\n\n  report:\n",
            ),
            vec![Violation::LivePermissions(name("extra"))],
        ),
        (
            "live reading the token",
            planted_in(LIVE, "live", fetch, &with_env("T: ${{ github.token }}")),
            vec![Violation::LiveCredentials],
        ),
        (
            "live reading a secret",
            planted_in(LIVE, "live", fetch, &with_env("T: ${{ secrets.T }}")),
            vec![Violation::LiveCredentials],
        ),
        (
            "l6 reading the token",
            planted_in(LIVE, "l6", fetch, &with_env("T: ${{ github.token }}")),
            vec![Violation::LiveCredentials],
        ),
        (
            "report off main",
            planted_in(
                LIVE,
                "report",
                "    if: ${{ !cancelled() && github.ref == 'refs/heads/main' }}\n",
                "    if: ${{ always() }}\n",
            ),
            vec![Violation::LiveReportNotMainOnly],
        ),
    ];
    assert_found(&cases);
}

#[test]
fn lint_finds_live_credentials_in_any_expression_form_and_in_workflow_env() {
    let fetch = "      - run: cargo xtask pob fetch\n";
    let with_env = |env: &str| format!("{fetch}        env:\n          {env}\n");
    let mut cases: Vec<(&str, Vec<Violation>, Vec<Violation>)> = [
        ("indexed token", "T: ${{ github['token'] }}"),
        ("whole context", "T: ${{ toJSON(github) }}"),
        ("indexed secret", "T: ${{ secrets['T'] }}"),
        ("all secrets", "T: ${{ toJSON(secrets) }}"),
        ("upper case", "T: ${{ GITHUB.TOKEN }}"),
    ]
    .into_iter()
    .map(|(case, env)| {
        let found = planted_in(LIVE, "live", fetch, &with_env(env));
        (case, found, vec![Violation::LiveCredentials])
    })
    .collect();
    let workflow_env = "env:\n  CARGO_TERM_COLOR: always\n";
    cases.push((
        "workflow env",
        planted(
            LIVE,
            workflow_env,
            &format!("{workflow_env}  T: ${{{{ secrets.T }}}}\n"),
        ),
        vec![Violation::LiveCredentials],
    ));
    cases.push((
        "safe context",
        planted_in(LIVE, "live", fetch, &with_env("T: ${{ github.sha }}")),
        vec![],
    ));
    assert_found(&cases);
}

#[test]
fn lint_requires_raw_live_artifacts_and_a_checked_report_toolchain() {
    let cases = [
        (
            "archived upload",
            planted_in(LIVE, "live", "          archive: false\n", ""),
            vec![Violation::LiveArtifacts],
        ),
        (
            "decompressing download",
            planted_in(LIVE, "report", "          skip-decompress: true\n", ""),
            vec![Violation::LiveArtifacts],
        ),
        (
            "unchecked toolchain",
            planted_in(
                LIVE,
                "report",
                "        run: test ! -e rust-toolchain\n",
                "        run: \"true\"\n",
            ),
            vec![
                Violation::UncheckedToolchain(name("report")),
                Violation::UnlistedCommand(name("report")),
            ],
        ),
    ];
    assert_found(&cases);
}

#[test]
fn lint_finds_a_contents_writer_in_any_pull_request_workflow() {
    let doc = load(
        "on:
  pull_request_target:
permissions: {}
jobs:
  a:
    runs-on: ubuntu-24.04
    timeout-minutes: 5
    permissions:
      contents: write
    cache-mode: none
    steps:
      - run: test ! -e rust-toolchain
",
    );
    assert!(
        lint("other.yml", &doc).contains(&Violation::ContentsWriteOnPullRequest(name("a"))),
        "{:?}",
        lint("other.yml", &doc)
    );
}

#[test]
fn lint_requires_the_expected_results_deleted_before_the_candidate_build() {
    let delete = format!("        run: {DELETE_EXPECTED}\n");
    let early = "        run: cargo fetch --locked\n";
    assert_found(&[
        (
            "no delete step",
            planted_in(GATE, BUILD_CANDIDATE, &delete, "        run: true\n"),
            vec![Violation::ExpectedNotDeleted],
        ),
        (
            "a narrower delete",
            planted_in(
                GATE,
                BUILD_CANDIDATE,
                &delete,
                "        run: rm -rf tests/crosscheck/golden\n",
            ),
            vec![Violation::ExpectedNotDeleted],
        ),
        (
            "cargo before the delete",
            planted_in(GATE, BUILD_CANDIDATE, &delete, early),
            vec![Violation::ExpectedNotDeleted],
        ),
    ]);
}

#[test]
fn lint_pins_the_pages_triggers_permissions_and_main_only_deploy() {
    let read = "      contents: read\n";
    let deploy = "      pages: write\n      id-token: write\n";
    let main_only = format!("    if: {MAIN_ONLY}\n");
    assert_found(&[
        (
            "a pull request trigger",
            planted(PAGES, "  workflow_dispatch:\n", "  pull_request:\n"),
            vec![Violation::PagesTriggers],
        ),
        (
            "a push from any branch",
            planted(PAGES, "    branches: [main]\n", ""),
            vec![Violation::PagesTriggers],
        ),
        (
            "a schedule",
            planted(
                PAGES,
                "  workflow_dispatch:\n",
                "  workflow_dispatch:\n  schedule:\n    - cron: \"0 0 * * *\"\n",
            ),
            vec![Violation::PagesTriggers],
        ),
        (
            "a build with another scope",
            planted_in(PAGES, "build", read, &format!("{read}      pages: read\n")),
            vec![Violation::PagesPermissions(name("build"))],
        ),
        (
            "a deploy without its OIDC token",
            planted_in(PAGES, "deploy", deploy, "      pages: write\n"),
            vec![Violation::PagesPermissions(name("deploy"))],
        ),
        (
            "a smoke test with another scope",
            planted_in(PAGES, "smoke", read, &format!("{read}      issues: read\n")),
            vec![Violation::PagesPermissions(name("smoke"))],
        ),
        (
            "an unlisted job",
            planted(
                PAGES,
                "  smoke:\n",
                "  extra:\n    runs-on: ubuntu-24.04\n    permissions: {}\n    cache-mode: none\n  smoke:\n",
            ),
            vec![Violation::PagesPermissions(name("extra"))],
        ),
        (
            "a deploy on any ref",
            planted_in(PAGES, "deploy", &main_only, ""),
            vec![Violation::PagesNotMainOnly],
        ),
        (
            "a deploy outside its environment",
            planted_in(
                PAGES,
                "deploy",
                "      name: github-pages\n",
                "      name: preview\n",
            ),
            vec![Violation::PagesNotMainOnly],
        ),
    ]);
}

#[test]
fn lint_pins_the_pages_workflow_settings_and_cache() {
    assert_found(&[
        (
            "a workflow-level token",
            planted(
                PAGES,
                "\npermissions: {}\n",
                "\npermissions:\n  contents: read\n",
            ),
            vec![Violation::PagesWorkflowSettings],
        ),
        (
            "runs that cancel one another",
            planted(
                PAGES,
                "  cancel-in-progress: false\n",
                "  cancel-in-progress: true\n",
            ),
            vec![Violation::PagesWorkflowSettings],
        ),
        (
            "a build that may use the cache",
            planted_in(PAGES, "build", "    cache-mode: none\n", ""),
            vec![Violation::PagesCache(name("build"))],
        ),
        (
            "a cache action in the build",
            planted_in(
                PAGES,
                "build",
                "      - run: pnpm install --frozen-lockfile\n",
                "      - uses: actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0\n      - run: pnpm install --frozen-lockfile\n",
            ),
            vec![Violation::PagesCache(name("build"))],
        ),
    ]);
}

#[test]
fn lint_requires_the_class_art_in_the_uploaded_pages_site() {
    let art = format!("        run: {PAGES_ART_BUILD}\n");
    let guard = format!(
        "      - name: Check the class art is in the site\n        run: {PAGES_ART_GUARD}\n"
    );
    let upload = "      - uses: actions/upload-pages-artifact@fc324d3547104276b827a68afc52ff2a11cc49c9 # v5.0.0\n        with:\n          path: apps/web/dist/\n";
    assert_found(&[
        (
            "no class art build",
            planted_in(PAGES, "build", &art, "        run: true\n"),
            vec![Violation::PagesArtBuild],
        ),
        (
            "the class art built after the upload",
            {
                let text = workflow_text(PAGES)
                    .replacen(&art, "        run: true\n", 1)
                    .replacen(
                        upload,
                        &format!("{upload}      - run: {PAGES_ART_BUILD}\n"),
                        1,
                    );
                lint(PAGES, &load(&text))
            },
            vec![Violation::PagesArtBuild],
        ),
        (
            "no art guard",
            planted_in(PAGES, "build", &guard, ""),
            vec![Violation::PagesArtGuard],
        ),
        (
            "the art guard after the upload",
            planted_in(
                PAGES,
                "build",
                &format!("{guard}{upload}"),
                &format!("{upload}{guard}"),
            ),
            vec![Violation::PagesArtGuard],
        ),
        (
            "a conditional art guard",
            planted_in(
                PAGES,
                "build",
                &guard,
                &format!("{guard}        if: false\n"),
            ),
            vec![Violation::PagesArtGuard],
        ),
        (
            "an art guard that may fail",
            planted_in(
                PAGES,
                "build",
                &guard,
                &format!("{guard}        continue-on-error: true\n"),
            ),
            vec![Violation::PagesArtGuard],
        ),
        (
            "an upload of another directory",
            planted_in(
                PAGES,
                "build",
                "          path: apps/web/dist/\n",
                "          path: .\n",
            ),
            vec![Violation::PagesUploadPath],
        ),
    ]);
}

fn pages_moved(step: &str, after: &str) -> Vec<Violation> {
    let text = workflow_text(PAGES);
    assert_eq!(text.matches(step).count(), 1, "{step:?}");
    let text = text.replacen(step, "", 1);
    assert_eq!(text.matches(after).count(), 1, "{after:?}");
    lint(
        PAGES,
        &load(&text.replacen(after, &format!("{after}{step}"), 1)),
    )
}

#[test]
fn lint_requires_the_asset_package_and_release_in_the_uploaded_pages_site() {
    let fetch = format!(
        "      - name: Fetch the asset package the lock pins\n        run: {PAGES_ASSET_FETCH}\n"
    );
    let build =
        format!("          TC_BASE_PATH: /theory-craft/\n        run: {PAGES_SITE_BUILD}\n");
    let deep_links =
        format!("      - name: Serve the app for deep links\n        run: {PAGES_DEEP_LINKS}\n");
    let guard = format!(
        "      - name: Check the asset package is in the site\n        run: {PAGES_ASSET_GUARD}\n"
    );
    let release = format!(
        "      - name: Keep the previous release and index this one\n        env:\n          TC_COMMIT: ${{{{ github.sha }}}}\n        run: {PAGES_SITE_RELEASE}\n"
    );
    let upload = "          path: apps/web/dist/\n";
    let conditional = |step: &str| format!("{step}        if: false\n");
    assert_found(&[
        (
            "no asset fetch",
            planted_in(PAGES, "build", &fetch, ""),
            vec![Violation::PagesAssetFetch],
        ),
        (
            "a conditional asset fetch",
            planted_in(PAGES, "build", &fetch, &conditional(&fetch)),
            vec![Violation::PagesAssetFetch],
        ),
        (
            "the asset fetch after the site build",
            pages_moved(&fetch, &build),
            vec![Violation::PagesAssetFetch],
        ),
        (
            "no asset guard",
            planted_in(PAGES, "build", &guard, ""),
            vec![Violation::PagesAssetGuard],
        ),
        (
            "a conditional asset guard",
            planted_in(PAGES, "build", &guard, &conditional(&guard)),
            vec![Violation::PagesAssetGuard],
        ),
        (
            "the asset guard before the site build",
            pages_moved(&guard, &fetch),
            vec![Violation::PagesAssetGuard],
        ),
        (
            "the asset guard after the release, which carries the previous package",
            pages_moved(&guard, &release),
            vec![Violation::PagesAssetGuard],
        ),
        (
            "no release",
            planted_in(PAGES, "build", &release, ""),
            vec![Violation::PagesSiteRelease],
        ),
        (
            "a conditional release",
            planted_in(PAGES, "build", &release, &conditional(&release)),
            vec![Violation::PagesSiteRelease],
        ),
        (
            "the release before the 404 copy",
            pages_moved(&deep_links, &release),
            vec![Violation::PagesSiteRelease],
        ),
        (
            "the release after the upload",
            pages_moved(&release, upload),
            vec![Violation::PagesSiteRelease],
        ),
    ]);
}

#[test]
fn lint_requires_the_workflow_site_url_in_the_pages_build_and_smoke() {
    let url = "  TC_SITE_URL: https://nithinbharathwaj.github.io/theory-craft/\n";
    let other = "      TC_SITE_URL: https://example.com/\n";
    assert_found(&[
        (
            "no site url",
            planted(PAGES, url, ""),
            vec![Violation::PagesSiteUrl],
        ),
        (
            "an empty site url",
            planted(PAGES, url, "  TC_SITE_URL: ''\n"),
            vec![Violation::PagesSiteUrl],
        ),
        (
            "a build with its own site url",
            planted_in(
                PAGES,
                "build",
                "    cache-mode: none\n",
                &format!("    cache-mode: none\n    env:\n{other}"),
            ),
            vec![Violation::PagesSiteUrl],
        ),
        (
            "a smoke step with its own site url",
            planted_in(
                PAGES,
                "smoke",
                "          TC_EXPECT_COMMIT: ${{ github.sha }}\n",
                &format!("          TC_EXPECT_COMMIT: ${{{{ github.sha }}}}\n    {other}"),
            ),
            vec![Violation::PagesSiteUrl],
        ),
    ]);
}

#[test]
fn lint_requires_the_pages_smoke_test_of_the_deployed_commit() {
    let smoke = format!("        run: {PAGES_SMOKE}\n");
    assert_found(&[
        (
            "a smoke test before the deploy",
            planted_in(PAGES, "smoke", "    needs: deploy\n", ""),
            vec![Violation::PagesSmoke],
        ),
        (
            "a smoke test that may fail",
            planted_in(
                PAGES,
                "smoke",
                "    needs: deploy\n",
                "    needs: deploy\n    continue-on-error: true\n",
            ),
            vec![Violation::PagesSmoke],
        ),
        (
            "a skipped smoke job",
            planted_in(
                PAGES,
                "smoke",
                "    needs: deploy\n",
                "    needs: deploy\n    if: ${{ false }}\n",
            ),
            vec![Violation::PagesSmoke],
        ),
        (
            "no smoke step",
            planted_in(PAGES, "smoke", &smoke, "        run: true\n"),
            vec![Violation::PagesSmoke],
        ),
        (
            "a conditional smoke step",
            planted_in(
                PAGES,
                "smoke",
                &smoke,
                &format!("{smoke}        if: false\n"),
            ),
            vec![Violation::PagesSmoke],
        ),
        (
            "a smoke step that may fail",
            planted_in(
                PAGES,
                "smoke",
                &smoke,
                &format!("{smoke}        continue-on-error: true\n"),
            ),
            vec![Violation::PagesSmoke],
        ),
        (
            "a smoke test of another commit",
            planted_in(
                PAGES,
                "smoke",
                "          TC_EXPECT_COMMIT: ${{ github.sha }}\n",
                "          TC_EXPECT_COMMIT: main\n",
            ),
            vec![Violation::PagesSmoke],
        ),
        (
            "a smoke test of another site",
            planted_in(
                PAGES,
                "smoke",
                "          TC_DEPLOYED_URL: ${{ needs.deploy.outputs.page-url }}\n",
                "          TC_DEPLOYED_URL: https://example.com/\n",
            ),
            vec![Violation::PagesSmoke],
        ),
    ]);
}
