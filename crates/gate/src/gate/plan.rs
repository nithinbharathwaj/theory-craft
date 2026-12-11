//! `cargo xtask gate plan`: records the run identity, selects items and stages their inputs
//! (docs/design/crosscheck.md §14.2, job `plan`).
//!
//! BASE is `github.sha`, the commit whose code is running, so the identity's base must be the
//! checked-out commit, with no change against it after the build. The PR head is only ever read
//! as git objects.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use tc_judge::driver::identity::RunIdentity;
use tc_judge::driver::kinds::Kinds;
use tc_judge::driver::plan::{Plan, PlanSchema};
use tc_judge::driver::sha256_hex;

use super::corpus::{self, Corpus};
use super::{LEGACY_TOOLCHAIN, has_legacy_toolchain};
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
/// inputs directory `inputs/` into the fresh directory `out`. The selection is the protected
/// inventory: the self-test corpus of `root`, BASE's, while BASE supports its kind. Returns the
/// plan's sha256.
pub fn write_plan(root: &Path, identity: RunIdentity, out: &Path) -> Result<String> {
    identity.validate()?;
    let running = git::commit(root, "HEAD")?;
    ensure!(
        running == identity.base_sha,
        "base {} is not the checked-out commit {running}",
        identity.base_sha
    );
    ensure!(
        git::is_clean(root)?,
        "the checkout has changes against base {running}"
    );
    ensure!(
        !has_legacy_toolchain(root),
        "the checkout holds a {LEGACY_TOOLCHAIN} file, which could pick the toolchain"
    );
    let head = git::commit(root, &identity.head_sha)
        .with_context(|| format!("PR head {} is not fetched", identity.head_sha))?;
    ensure!(head == identity.head_sha, "PR head resolves to {head}");
    let corpus = Corpus::load(root)?;
    fs::create_dir(out).with_context(|| format!("creating {}", out.display()))?;
    let inputs = out.join("inputs");
    fs::create_dir(&inputs).context("creating the inputs directory")?;
    let (items, files) = if Kinds::builtin()?.supports(corpus::KIND) {
        corpus.stage(&inputs)?
    } else {
        (Vec::new(), Vec::new())
    };
    let plan = Plan {
        schema: PlanSchema::V1,
        identity,
        items,
        files,
    };
    let bytes = serde_json::to_vec_pretty(&plan).context("serialising plan.json")?;
    Plan::parse(&bytes).context("the written plan does not validate")?;
    fs::write(out.join("plan.json"), &bytes).context("writing plan.json")?;
    Ok(sha256_hex(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::corpus::tests::corpus_files;
    use crate::git::tests::{Scratch, commit_files, git, repo, scratch};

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

    /// A repository whose `main`, holding the self-test corpus, is checked out, plus a fetched PR
    /// head commit.
    fn pr_repo(name: &str) -> (Scratch, String, String) {
        let files = corpus_files();
        let mut files: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        files.push(("a.txt", "a"));
        let (dir, base) = repo(name, &files);
        git(dir.path(), &["checkout", "-q", "-b", "pr"]);
        let head = commit_files(dir.path(), &[("a.txt", "b")]);
        git(dir.path(), &["checkout", "-q", "main"]);
        (dir, base, head)
    }

    #[test]
    fn write_plan_records_the_identity_and_selects_the_base_self_test_corpus() {
        let (dir, base, _) = pr_repo("plan-ok");
        git(dir.path(), &["checkout", "-q", "pr"]);
        let pr_input = dir.path().join(corpus::DIR).join("inputs/single.json");
        fs::write(&pr_input, "{\"terms\":[9]}\n").unwrap();
        git(dir.path(), &["commit", "-qam", "pr"]);
        let head = git(dir.path(), &["rev-parse", "HEAD"]);
        git(dir.path(), &["checkout", "-q", "main"]);
        let scratch = scratch("plan-ok-out");
        let out = scratch.path().join("gate");
        let sha = write_plan(dir.path(), identity(&head, &base), &out).unwrap();
        let bytes = fs::read(out.join("plan.json")).unwrap();
        assert_eq!(sha, sha256_hex(&bytes));
        let plan = Plan::parse(&bytes).unwrap();
        assert_eq!(plan.identity, identity(&head, &base));
        let (items, files) = Corpus::load(dir.path())
            .unwrap()
            .stage(scratch.path())
            .unwrap();
        assert_eq!((plan.items, plan.files), (items, files));
        let staged = fs::read(out.join("inputs/selftest/single.json")).unwrap();
        assert_eq!(staged, b"{\"terms\":[2.5]}\n");
    }

    #[test]
    fn write_plan_rejects_a_base_that_is_not_the_running_code() {
        let (dir, base, head) = pr_repo("plan-base");
        let dir = dir.path();
        let scratch = scratch("plan-base-out");
        let out = scratch.path().join("gate");
        let err = write_plan(dir, identity(&head, &head), &out).unwrap_err();
        assert!(
            err.to_string().contains("is not the checked-out commit"),
            "{err}"
        );
        assert!(!out.exists());
        let missing = "0".repeat(40);
        let err = write_plan(dir, identity(&missing, &base), &out).unwrap_err();
        assert!(err.to_string().contains("is not fetched"), "{err}");
        let err = write_plan(dir, identity("HEAD", &base), &out).unwrap_err();
        assert!(err.to_string().contains("head_sha"), "{err}");
    }

    #[test]
    fn write_plan_rejects_a_checkout_with_changes_against_base() {
        let (dir, base, head) = pr_repo("plan-dirty");
        let dir = dir.path();
        let scratch = scratch("plan-dirty-out");
        let out = scratch.path().join("gate");
        fs::write(dir.join("a.txt"), "changed").unwrap();
        let err = write_plan(dir, identity(&head, &base), &out).unwrap_err();
        assert!(
            err.to_string().contains("has changes against base"),
            "{err}"
        );
        assert!(!out.exists());
    }

    #[test]
    fn write_plan_rejects_a_base_with_a_legacy_toolchain_file() {
        let (dir, _, head) = pr_repo("plan-toolchain");
        let dir = dir.path();
        let base = commit_files(dir, &[(LEGACY_TOOLCHAIN, "[toolchain]\npath = \"/x\"\n")]);
        let scratch = scratch("plan-toolchain-out");
        let out = scratch.path().join("gate");
        let err = write_plan(dir, identity(&head, &base), &out).unwrap_err();
        assert!(err.to_string().contains("rust-toolchain file"), "{err}");
        assert!(!out.exists());
    }

    #[test]
    fn write_plan_refuses_an_existing_output_directory() {
        let (dir, base, head) = pr_repo("plan-exists");
        let out = scratch("plan-exists-out");
        assert!(write_plan(dir.path(), identity(&head, &base), out.path()).is_err());
    }

    #[test]
    fn run_prints_nothing_for_bad_flags() {
        assert!(run(Path::new("."), &["--pr", "x"]).is_err());
    }
}
