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

## GitHub Pages

The `pages` workflow deploys the web app (PLAN M1-27). Its `if:` conditions don't protect
anything, since a branch can edit its own copy of the workflow. The `github-pages` environment's
branch policy is what keeps other branches from deploying. Merging the workflow before the
policy exists would create the environment with no policy. So do steps 1 to 3 **before merging
the workflow**:

1. Settings → Pages → Build and deployment → **Source: GitHub Actions**.
2. Settings → Environments → `github-pages` (create it with this exact name if Pages did not) →
   Deployment branches and tags: **Selected branches and tags**, with the single rule `main` of
   type branch. Add no secrets and no reviewers.
3. Check the policy. This command:

   ```sh
   gh api repos/nithinbharathwaj/theory-craft/environments/github-pages \
     --jq .deployment_branch_policy
   ```

   must print exactly:

   ```
   {"protected_branches":false,"custom_branch_policies":true}
   ```

   and this command:

   ```sh
   gh api repos/nithinbharathwaj/theory-craft/environments/github-pages/deployment-branch-policies \
     --jq '.branch_policies[]|{name,type}'
   ```

   must print exactly one line:

   ```
   {"name":"main","type":"branch"}
   ```

The actions the workflow uses are GitHub-owned (`actions/configure-pages`,
`actions/upload-pages-artifact`, `actions/deploy-pages`), so the Actions allowlist already covers
them.

## Deployment

Every push to `main`, or a manual run (Actions → pages → Run workflow, on `main`), runs three
jobs:

- `build` (`contents: read`) builds the class art with `pnpm --dir apps/web art`, builds
  `apps/web` under the base path `/theory-craft/` and copies `index.html` to `404.html`, so a deep
  link boots the app at its route. It fails before the upload if the site has no
  `art/pob-<sha8>/manifest.json`: the deployed site never ships without its class art.
- `deploy` (`pages: write`, `id-token: write`, environment `github-pages`, `main` only) publishes
  the build.
- `smoke` (`contents: read`) runs `pnpm --dir apps/web e2e:deployed` against the URL `deploy`
  reports. It checks that the site serves this commit, that a custom-modifier fixture matches its
  golden, and that an unsupported line shows a diagnostic.
  Before importing it waits for "Engine ready", up to the app's engine load budget
  (`DEFAULT_LOAD_TIMEOUT_MS` in `apps/web/src/engine/client.ts`). A failing run uploads a
  `smoke-results` artifact with the page snapshot and a Playwright trace.

Runs queue one at a time and are never cancelled midway. The workflow lint pins its triggers, its
jobs and their permissions, the art build and check before the upload, and the smoke test.

No Pages job uses a cache (`cache-mode: none`, no cache actions). `build` fetches the class art
fresh from Path of Building at the pin on every run and builds without a Rust cache, so a
poisoned cache entry can never reach the deployed site. This is slower than the CI `web-art` job,
which caches the fetched art.

Pages serves every file with a ten-minute cache lifetime, which a repository cannot change. The
engine data lives under `data/pob-<sha8>/`, and every file the manifest lists has its content
hash in its name, so the app reads those from the HTTP cache. `manifest.json` is the one name
whose content can change, so the app revalidates it on every load and checks it against the
SHA-256 the app was built with. A file whose cached copy fails, or whose content fails its hash, is
fetched once more past the cache; after that the app reports that the engine couldn't start.

If `smoke` fails, the broken build is already live. Recover in one of two ways:

- **Revert on `main`.** Revert the offending merge through a PR. Merging it deploys the reverted
  tree.
- **Redeploy a known-good commit.** Actions → pages, open the run of the last commit whose
  `smoke` passed, then **Re-run all jobs**. A re-run builds and deploys that run's own commit from
  `main`, so the branch policy allows it. Run workflow always builds the branch tip, so it only
  helps once `main` is good again.

Check that the recovering run's `smoke` job passes.

To smoke-test a local build the same way:

```sh
cd apps/web
TC_BASE_PATH=/theory-craft/ pnpm build
TC_BASE_PATH=/theory-craft/ pnpm preview --host 127.0.0.1 --port 4317 &
TC_DEPLOYED_URL=http://127.0.0.1:4317/theory-craft/ TC_EXPECT_COMMIT=$(git rev-parse HEAD) \
  pnpm e2e:deployed
```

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
- A pin bump that changes paths outside its scope (engine code, tests) needs an inventory
  approval too; the guard then lists those paths as warnings. Review them as engine changes
  ([crosscheck §9.6](design/crosscheck.md)).
- After approving, re-run **all jobs** of the PR's latest `crosscheck-gate` run.

## A second maintainer

1. Give the account the `maintain` role.
2. Add the account to every line of `.github/CODEOWNERS`, and update the owner the guard's
   CODEOWNERS test expects.
3. Turn on **Require review from Code Owners** in branch protection.
