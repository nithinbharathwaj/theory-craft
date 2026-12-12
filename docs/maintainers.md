# Maintainers

How the repository's protections fit together, and how a maintainer approves a PR the gate
blocks. Background: [ADR-0005 §3](adr/0005-repo-ci-quality-gates.md) and
[crosscheck §14](design/crosscheck.md).

## Bootstrap order

Each step must be merged and green before the next:

1. `crosscheck-gate` (PLAN M0-03). It runs on every PR but is not yet required.
2. `crosscheck-approve` and `.github/CODEOWNERS` (M0-21). From here on, a PR that touches a
   protected path fails the gate's guard until its head carries an inventory approval.
3. The positive self-test corpus and `gate-selftest` (M0-19). Ready: the gate passes healthy PRs
   on the corpus. Run `gate-selftest` on demand (Actions → gate-selftest → Run workflow) and
   confirm it is green before step 4. A failed run on `main` opens a "gate-selftest failed"
   issue, or comments on the open one; fix it before relying on the gate.
4. Branch protection (M0-17), below. `gate-selftest` must be green first.

## One-time settings for the L4 gate and scoreboard (M1-21)

- **First L4 gate run.** The first PR whose gate run selects `l4-oracle` lists the L4 baseline as
  scope changes. It needs an inventory approval before it can pass.
- **`scoreboard` environment.** Create it (Settings → Environments) with deployment branches
  limited to `main`. The `crosscheck-scoreboard` `append` job runs in it.
- **`scoreboard` branch.** Create an orphan branch `scoreboard`, and give it a ruleset that blocks
  force-push and deletion. The nightly `append` job writes `history.jsonl` there.
- **Merge order.** The M1-21 stack (#227–#232) merges in order, a through f, each green first.

## Branch protection on `main`

- Require the status checks `ci` and `crosscheck/gate`.
- Turn on **Require branches to be up to date before merging**, so a base update re-runs the gate.
- Do not require code-owner review while there is one maintainer; the guard enforces the
  protected paths instead.

## Approving

Approvals are commit statuses on the PR's exact head SHA. Comment on the PR, as one line:

```
/crosscheck approve inventory <head-sha>
/crosscheck approve regression <head-sha> <set-hash>
```

- `<head-sha>` is the full 40-character head SHA; the gate report shows it. `<set-hash>` is the
  regression-set hash from the same report.
- Only an account with the `maintain` or `admin` role can approve. Other comments are ignored.
- An approval of any SHA other than the current head fails, and a new push needs a new approval.
- Editing the comment voids the approval, even an edit that changes nothing. Post a new comment
  instead.
- An inventory approval never approves a regression. A regression approval stays valid after a
  base update only while the gate reports the same set hash.
- After approving, re-run **all jobs** of the PR's latest `crosscheck-gate` run.

## A second maintainer

1. Give the account the `maintain` role.
2. Add the account to every line of `.github/CODEOWNERS`, and update the owner the guard's
   CODEOWNERS test expects.
3. Turn on **Require review from Code Owners** in branch protection.
