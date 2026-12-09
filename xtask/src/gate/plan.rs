//! `cargo xtask gate plan`: records the run identity, selects items and stages their inputs
//! (docs/design/crosscheck.md §14.2, job `plan`).
//!
//! BASE is `github.sha`, the commit whose code is running, so the identity's base must be the
//! checked-out commit. The PR head is only ever read as git objects.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use tc_crosscheck::driver::identity::RunIdentity;
use tc_crosscheck::driver::kinds::Kinds;
use tc_crosscheck::driver::plan::{Plan, PlanItem, PlanSchema};
use tc_crosscheck::driver::sha256_hex;

use crate::flags::Flags;
use crate::git;

const FLAGS: &[&str] = &[
    "repository",
    "pr",
    "head",
    "base",
    "run-id",
    "run-attempt",
    "out",
];

/// Parses the flags, writes the plan and prints `plan_sha256=<hex>` for the job outputs.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, FLAGS)?;
    let identity = RunIdentity {
        repository: flags.get("repository")?.to_owned(),
        pr_number: flags.parse_value("pr")?,
        head_sha: flags.get("head")?.to_owned(),
        base_sha: flags.get("base")?.to_owned(),
        run_id: flags.parse_value("run-id")?,
        run_attempt: flags.parse_value("run-attempt")?,
    };
    let sha = write_plan(root, identity, &flags.path("out")?)?;
    println!("plan_sha256={sha}");
    Ok(())
}

/// Checks `identity` against the checkout at `root`, then writes `plan.json` and the staged
/// inputs directory `inputs/` into the fresh directory `out`. Returns the plan's sha256.
pub fn write_plan(root: &Path, identity: RunIdentity, out: &Path) -> Result<String> {
    identity.validate()?;
    let running = git::commit(root, "HEAD")?;
    ensure!(
        running == identity.base_sha,
        "base {} is not the checked-out commit {running}",
        identity.base_sha
    );
    let head = git::commit(root, &identity.head_sha)
        .with_context(|| format!("PR head {} is not fetched", identity.head_sha))?;
    ensure!(head == identity.head_sha, "PR head resolves to {head}");
    let kinds = Kinds::builtin()?;
    let items: Vec<PlanItem> = inventory()
        .into_iter()
        .filter(|item| kinds.supports(&item.kind))
        .collect();
    fs::create_dir(out).with_context(|| format!("creating {}", out.display()))?;
    fs::create_dir(out.join("inputs")).context("creating the inputs directory")?;
    let plan = Plan {
        schema: PlanSchema::V1,
        identity,
        items,
        files: Vec::new(),
    };
    let bytes = serde_json::to_vec_pretty(&plan).context("serialising plan.json")?;
    Plan::parse(&bytes).context("the written plan does not validate")?;
    fs::write(out.join("plan.json"), &bytes).context("writing plan.json")?;
    Ok(sha256_hex(&bytes))
}

/// The protected inventory BASE knows. It is empty until the first eval kind joins it (PLAN
/// M0-19), so every plan selects nothing and stages no files.
fn inventory() -> Vec<PlanItem> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::{commit_files, git, repo, scratch};

    fn identity(head_sha: &str, base_sha: &str) -> RunIdentity {
        RunIdentity {
            repository: "owner/theory-craft".to_owned(),
            pr_number: 7,
            head_sha: head_sha.to_owned(),
            base_sha: base_sha.to_owned(),
            run_id: 100,
            run_attempt: 1,
        }
    }

    /// A repository whose `main` is checked out, plus a fetched PR head commit.
    fn pr_repo(name: &str) -> (std::path::PathBuf, String, String) {
        let (dir, base) = repo(name, &[("a.txt", "a")]);
        git(&dir, &["checkout", "-q", "-b", "pr"]);
        let head = commit_files(&dir, &[("a.txt", "b")]);
        git(&dir, &["checkout", "-q", "main"]);
        (dir, base, head)
    }

    #[test]
    fn write_plan_records_the_identity_and_selects_nothing_yet() {
        let (dir, base, head) = pr_repo("plan-ok");
        let out = scratch("plan-ok-out").join("gate");
        let sha = write_plan(&dir, identity(&head, &base), &out).unwrap();
        let bytes = fs::read(out.join("plan.json")).unwrap();
        assert_eq!(sha, sha256_hex(&bytes));
        let plan = Plan::parse(&bytes).unwrap();
        assert_eq!(plan.identity, identity(&head, &base));
        assert!(plan.items.is_empty() && plan.files.is_empty());
        assert_eq!(fs::read_dir(out.join("inputs")).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(out.parent().unwrap()).unwrap();
    }

    #[test]
    fn write_plan_rejects_a_base_that_is_not_the_running_code() {
        let (dir, base, head) = pr_repo("plan-base");
        let out = scratch("plan-base-out").join("gate");
        let err = write_plan(&dir, identity(&head, &head), &out).unwrap_err();
        assert!(
            err.to_string().contains("is not the checked-out commit"),
            "{err}"
        );
        assert!(!out.exists());
        let missing = "0".repeat(40);
        let err = write_plan(&dir, identity(&missing, &base), &out).unwrap_err();
        assert!(err.to_string().contains("is not fetched"), "{err}");
        let err = write_plan(&dir, identity("HEAD", &base), &out).unwrap_err();
        assert!(err.to_string().contains("head_sha"), "{err}");
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(out.parent().unwrap()).unwrap();
    }

    #[test]
    fn write_plan_refuses_an_existing_output_directory() {
        let (dir, base, head) = pr_repo("plan-exists");
        let out = scratch("plan-exists-out");
        assert!(write_plan(&dir, identity(&head, &base), &out).is_err());
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn run_prints_nothing_for_bad_flags() {
        assert!(run(Path::new("."), &["--pr", "x"]).is_err());
    }
}
