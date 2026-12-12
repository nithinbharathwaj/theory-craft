//! `cargo xtask gate plan`: records the run identity, selects items and stages their inputs
//! (docs/design/crosscheck.md §14.2, job `plan`).
//!
//! BASE is `github.sha`, the commit whose code is running, so the identity's base must be the
//! checked-out commit, with no change against it after the build. The PR head is only ever read
//! as git objects.
//!
//! The selection is the protected inventory (§14.5): BASE's self-test corpus, and the L4
//! fixtures of each side whose eval kind BASE supports, for one run or both named runs (§9.6).
//! Each run's fixtures are staged under `inputs/<run>/l4/<id>/build.xml`, with the run's game
//! data under `inputs/<run>/data/`. The PR side's other files, its expected results among them,
//! go to `proposed.json`, outside the inputs the candidate sees.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use tc_judge::driver::identity::RunIdentity;
use tc_judge::driver::kinds::Kinds;
use tc_judge::driver::plan::{Plan, PlanItem, PlanSchema, RunName, StagedFile};
use tc_judge::driver::{check_rel_path, sha256_hex};
use tc_judge::inventory::{ItemRef, Selection, select};
use tc_judge::l4;

use super::corpus::{self, Corpus};
use super::side::{Files, Side};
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
    let (base, base_data) = Side::read(root, &identity.base_sha).context("reading BASE")?;
    let (pr, pr_data) = Side::read(root, &identity.head_sha).context("reading the PR head")?;
    let kinds = Kinds::builtin()?;
    let selection = select(&kinds, &base.run_inputs(), &pr.run_inputs());
    fs::create_dir(out).with_context(|| format!("creating {}", out.display()))?;
    let inputs = out.join("inputs");
    fs::create_dir(&inputs).context("creating the inputs directory")?;
    let (mut items, mut files) = if kinds.supports(corpus::KIND) {
        corpus.stage(&inputs)?
    } else {
        (Vec::new(), Vec::new())
    };
    let planned = l4_items(&selection);
    let sides = [
        (RunName::Regression, &base, &base_data),
        (RunName::Proposed, &pr, &pr_data),
    ];
    for (run, side, data) in sides {
        files.extend(stage_run(&inputs, run, side, data, &planned)?);
    }
    items.extend(planned.into_iter().map(|(item, _)| item));
    let proposed = pr.to_proposed()?;
    fs::write(out.join("proposed.json"), &proposed).context("writing proposed.json")?;
    let plan = Plan {
        schema: PlanSchema::V1,
        identity,
        items,
        files,
        proposed: Some(sha256_hex(&proposed)),
    };
    let bytes = serde_json::to_vec_pretty(&plan).context("serialising plan.json")?;
    Plan::parse(&bytes).context("the written plan does not validate")?;
    fs::write(out.join("plan.json"), &bytes).context("writing plan.json")?;
    Ok(sha256_hex(&bytes))
}

/// The word a run is written as in item ids and staged paths.
fn run_word(run: RunName) -> &'static str {
    match run {
        RunName::Regression => "regression",
        RunName::Proposed => "proposed",
    }
}

/// The L4 plan items of `selection`, each with its fixture, in run order and then item order:
/// item `<run>-<n>` reads `<run>/l4/<id>/build.xml` with the game data in `<run>/data`.
#[must_use]
pub fn l4_items(selection: &Selection) -> Vec<(PlanItem, ItemRef)> {
    let runs: [(RunName, &[ItemRef]); 2] = match selection {
        Selection::Once(items) => [(RunName::Regression, items), (RunName::Proposed, &[])],
        Selection::Twice {
            regression,
            proposed,
        } => [
            (RunName::Regression, regression),
            (RunName::Proposed, proposed),
        ],
    };
    runs.into_iter()
        .flat_map(|(run, refs)| {
            let word = run_word(run);
            refs.iter().enumerate().map(move |(n, item)| {
                let planned = PlanItem {
                    id: format!("{word}-{n}"),
                    run,
                    kind: l4::KIND.to_owned(),
                    input: format!("{word}/l4/{}/build.xml", item.id),
                    data: Some(format!("{word}/data")),
                };
                (planned, item.clone())
            })
        })
        .collect()
}

/// Stages the inputs of `run`'s items among `planned` under `inputs`: each fixture's
/// `build.xml` from `side`, and the game data `data` once, if the run has an item.
pub fn stage_run(
    inputs: &Path,
    run: RunName,
    side: &Side,
    data: &Files,
    planned: &[(PlanItem, ItemRef)],
) -> Result<Vec<StagedFile>> {
    let mut staged = Vec::new();
    let mut items = planned
        .iter()
        .filter(|(item, _)| item.run == run)
        .peekable();
    if items.peek().is_none() {
        return Ok(staged);
    }
    let word = run_word(run);
    for (path, bytes) in data {
        staged.push(stage_file(inputs, &format!("{word}/data/{path}"), bytes)?);
    }
    for (item, fixture) in items {
        staged.push(stage_file(
            inputs,
            &item.input,
            side.build_xml(&fixture.id)?,
        )?);
    }
    Ok(staged)
}

/// Writes `bytes` to `inputs/<path>`, a path the plan validates.
fn stage_file(inputs: &Path, path: &str, bytes: &[u8]) -> Result<StagedFile> {
    check_rel_path("staged path", path)?;
    let to = inputs.join(path);
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    fs::write(&to, bytes).with_context(|| format!("staging {path}"))?;
    Ok(StagedFile {
        path: path.to_owned(),
        sha256: sha256_hex(bytes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::corpus::tests::corpus_files;
    use crate::gate::side::tests::l4_files;
    use crate::git::tests::{Scratch, commit_files, git, repo, scratch};
    use tc_judge::driver::plan::StagedFile;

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

    /// Stages `run` of `selection` from the L4 side of [`l4_files`] at `commit`.
    fn stage(name: &str, selection: &Selection, run: RunName) -> (Scratch, Vec<StagedFile>) {
        let files = l4_files();
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        let (dir, sha) = repo(name, &files);
        let (side, data) = Side::read(dir.path(), &sha).unwrap();
        let out = scratch(&format!("{name}-out"));
        let staged = stage_run(out.path(), run, &side, &data, &l4_items(selection)).unwrap();
        (out, staged)
    }

    fn fixture(id: &str) -> ItemRef {
        ItemRef {
            level: tc_judge::records::Level::L4,
            id: id.parse().unwrap(),
        }
    }

    #[test]
    fn l4_items_numbers_each_run_and_names_its_input_and_data() {
        let twice = Selection::Twice {
            regression: vec![fixture("a"), fixture("b")],
            proposed: vec![fixture("a")],
        };
        let items: Vec<(String, RunName, String, Option<String>)> = l4_items(&twice)
            .into_iter()
            .map(|(i, _)| (i.id, i.run, i.input, i.data))
            .collect();
        let item = |id: &str, run, input: &str, data: &str| {
            (id.to_owned(), run, input.to_owned(), Some(data.to_owned()))
        };
        assert_eq!(
            items,
            [
                item(
                    "regression-0",
                    RunName::Regression,
                    "regression/l4/a/build.xml",
                    "regression/data"
                ),
                item(
                    "regression-1",
                    RunName::Regression,
                    "regression/l4/b/build.xml",
                    "regression/data"
                ),
                item(
                    "proposed-0",
                    RunName::Proposed,
                    "proposed/l4/a/build.xml",
                    "proposed/data"
                ),
            ]
        );
        let once = l4_items(&Selection::Once(vec![fixture("a")]));
        assert_eq!(once.len(), 1);
        assert_eq!(once[0].0.run, RunName::Regression);
    }

    #[test]
    fn stage_run_writes_the_inputs_and_game_data_but_no_golden() {
        let selection = Selection::Once(vec![fixture("a")]);
        let (out, staged) = stage("stage-run", &selection, RunName::Regression);
        let paths: Vec<&str> = staged.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "regression/data/manifest.json",
                "regression/data/x.1.json",
                "regression/l4/a/build.xml"
            ]
        );
        for file in &staged {
            let bytes = fs::read(out.path().join(&file.path)).unwrap();
            assert_eq!(sha256_hex(&bytes), file.sha256, "{}", file.path);
        }
        let (_, none) = stage("stage-run-none", &selection, RunName::Proposed);
        assert!(none.is_empty());
    }

    /// A plan for a repository whose `main` holds the corpus and the L4 inventory of
    /// [`l4_files`], and a PR head that changes `edits`.
    fn l4_plan(name: &str, edits: &[(&str, &str)]) -> (Scratch, Plan, Scratch) {
        let mut files = corpus_files();
        files.extend(l4_files());
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        let (dir, base) = repo(name, &files);
        git(dir.path(), &["checkout", "-q", "-b", "pr"]);
        let head = commit_files(dir.path(), edits);
        git(dir.path(), &["checkout", "-q", "main"]);
        let out = scratch(&format!("{name}-out"));
        let gate = out.path().join("gate");
        write_plan(dir.path(), identity(&head, &base), &gate).unwrap();
        let plan = Plan::parse(&fs::read(gate.join("plan.json")).unwrap()).unwrap();
        (dir, plan, out)
    }

    fn l4(plan: &Plan) -> Vec<(&str, RunName, &str, Option<&str>)> {
        plan.items
            .iter()
            .filter(|item| item.kind == l4::KIND)
            .map(|i| (i.id.as_str(), i.run, i.input.as_str(), i.data.as_deref()))
            .collect()
    }

    #[test]
    fn write_plan_unchanged_inventory_plans_one_run_with_base_inputs_and_no_goldens() {
        let (_dir, plan, out) = l4_plan("plan-l4-once", &[("a.txt", "b")]);
        let out = out.path().join("gate");
        let input = "regression/l4/a/build.xml";
        assert_eq!(
            l4(&plan),
            [(
                "regression-0",
                RunName::Regression,
                input,
                Some("regression/data")
            )]
        );
        assert_eq!(
            fs::read(out.join("inputs").join(input)).unwrap(),
            b"<PathOfBuilding2/>"
        );
        let staged: Vec<&str> = plan.files.iter().map(|f| f.path.as_str()).collect();
        for path in ["regression/data/manifest.json", "regression/data/x.1.json"] {
            assert!(staged.contains(&path), "{path}");
        }
        assert!(
            staged
                .iter()
                .all(|p| !p.contains("golden.json") && !p.contains("mods.json"))
        );
        let proposed = fs::read(out.join("proposed.json")).unwrap();
        assert_eq!(plan.proposed, Some(sha256_hex(&proposed)));
        assert!(
            String::from_utf8(proposed)
                .unwrap()
                .contains("golden-mods.v1")
        );
    }

    #[test]
    fn write_plan_changed_input_plans_both_runs_each_from_its_side() {
        let edit = [(
            "tests/crosscheck/golden/L4/a/build.xml",
            "<PathOfBuilding2 />",
        )];
        let (_dir, plan, out) = l4_plan("plan-l4-twice", &edit);
        let out = out.path().join("gate");
        assert_eq!(
            l4(&plan),
            [
                (
                    "regression-0",
                    RunName::Regression,
                    "regression/l4/a/build.xml",
                    Some("regression/data")
                ),
                (
                    "proposed-0",
                    RunName::Proposed,
                    "proposed/l4/a/build.xml",
                    Some("proposed/data")
                ),
            ]
        );
        let read = |path: &str| fs::read(out.join("inputs").join(path)).unwrap();
        assert_eq!(read("regression/l4/a/build.xml"), b"<PathOfBuilding2/>");
        assert_eq!(read("proposed/l4/a/build.xml"), b"<PathOfBuilding2 />");
        assert_eq!(read("proposed/data/x.1.json"), b"[1]");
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
