# ADR-0005: Repository layout, licensing, CI trust model and quality gates

- Status: Proposed
- Date: 2026-12-09 (revised after two external review rounds)

## Context

- `theory-craft` is a public repo at `github.com/nithinbharathwaj/theory-craft`.
- Contributions arrive as many small, independent PRs. Every PR is reviewed before merge.
- The engine reproduces PoB2's results with its own architecture (ADR-0001). It is developed with
  reference to MIT-licensed PoB2 code, and it consumes PoB2's data.
- Today there is **one maintainer account**.

## Decision

### 1. Layout and dependency rules

The workspace builds with Cargo and pnpm. Rust packages are `publish = false` and use the `tc-`
prefix.

```
theory-craft/
├─ Cargo.toml  rust-toolchain.toml (1.100.1 + wasm32-unknown-unknown)  deny.toml  clippy.toml  .gitignore
├─ crates/
│  ├─ core/        tc-core       domain model (StatId, ModName, Modifier, Tag, OutStat), canon codec, ModSource trait, RequestBudget, pure calc blocks (pob_math, Scaler, ConversionMatrix, pools)
│  ├─ moddb/       tc-moddb      ModDb with PoB-exact semantics, actor links; calc adapters (calc_val, calc_mod)
│  ├─ luapat/      tc-luapat     Lua 5.1 pattern matcher behind PatternMatcher (budgeted)
│  ├─ data/        tc-data       typed game data from bytes; OracleModSource
│  ├─ modparser/   tc-modparser  rule engine over PoB parser tables; handler groups + combinators; RustModParser
│  ├─ build/       tc-build      build code ⇄ XML ⇄ Build model; publication allowlist; ops
│  ├─ item/        tc-item       item text → Item → mods (via ModSource)
│  ├─ engine/      tc-engine     explicit schedule, stages, state stores, StatStore, projection, checkpoints
│  ├─ wasm/  cli/  crosscheck/   composition roots
│  └─ datagen/     tc-datagen    raw dump → data/, assets package
├─ xtask/          pob fetch, harness run, data regen, crosscheck, codegen, guard, deps-check
├─ harness/        pob.lock.toml, scripts.toml, lua/
├─ data/pob-<sha8>/            generated, committed
├─ tests/crosscheck/           see docs/design/crosscheck.md §1
├─ apps/web/  (M1)   apps/desktop/ (M6)
└─ docs/  adr/  design/ (incl. notes/, ui/)  standards/  PLAN.md
```

Crate boundaries and extension recipes are in `docs/standards/architecture.md`.

The dependency rule is that `tc-engine` and `tc-item` must not depend on `tc-modparser`. Two
checks enforce it:

- `deny.toml` `[bans] deny = [{ name = "tc-modparser", wrappers = ["tc-wasm", "tc-cli", "tc-crosscheck"] }]`;
- `cargo xtask deps-check`, which runs `cargo tree` on `tc-engine` and `tc-item`.

### 2. Licensing and notices

- The repo is MIT: `Copyright (c) 2026 theory-craft contributors`.
- `NOTICE` contains four things:
  - PoB Community's MIT notice (`Copyright (c) 2016 David Gowor`), because the engine reproduces
    PoB's behaviour with reference to its source, and consumes its data and parser tables;
  - a statement that `data/` is derived from Grinding Gear Games' data via PoB, and is not covered
    by our licence;
  - "not affiliated with or endorsed by GGG";
  - the font licences.
- Game images are never in this repo. They live in the separate asset package with its own
  `NOTICE-ASSETS.md` (ADR-0004 §5).
- The app is free, with nothing behind a paywall. It shows one unobtrusive "Support the project"
  link. **No ads, ever.** There are no accounts and no in-app payments.
- Code that implements PoB-defined behaviour carries a behaviour reference comment
  (ADR-0001 §11).
- `cargo-deny` allows only permissive licences, plus OFL for fonts.

### 3. CI trust model and gates

This summarises `docs/design/crosscheck.md` §14.

**`ci`** (`pull_request`; `permissions: contents: read`; no secrets). Ordinary checks on PR code:

| Step | Gate |
|---|---|
| rust | `cargo fmt --check`; `clippy -D warnings`; `cargo test --workspace`; `cargo deny check`; `cargo xtask deps-check`; `cargo xtask doc-examples`; `typos` |
| wasm | release build of `tc-wasm`; size budget (gzip under 3 MB, excluding data); `wasm-bindgen-test` |
| coverage | `cargo llvm-cov`. Floors: **90%** for core, moddb, luapat, crosscheck and build; **85%** for modparser and item, with **90%** for the `modparser` driver and scan; engine is reported, not floored. No floored crate may drop more than 0.5 pp |
| web (from M1) | `pnpm -r typecheck lint test`; Playwright e2e and axe; screenshots in **fallback** mode from M1, and in **asset** mode once M4-03 lands |

**`crosscheck-gate`** (`pull_request_target`; definition from the default branch), summarised from
`docs/design/crosscheck.md` §14:

- `plan` (BASE code, no permissions) records the run identity, runs the guard (protected paths,
  approvals, PR size, `pob-bump` scope), and selects items and modes from the protected inventory.
  If it fails, `plan-failed` publishes a fixed `failure` status.
- `build-candidate` (PR code, no permissions) builds a static `tc` binary with expected-result paths
  deleted first. It never sees the plan, inputs or driver.
- `collect` (BASE code, no permissions) runs the binary in a sandbox container with only the
  prescribed inputs, over a bounded framed channel, and uploads results.
- `coverage-base` (BASE code) and `coverage-candidate` (PR code), both without permissions, measure
  line coverage for the 0.5 pp drop rule.
- `evaluate` (BASE code) checks the results against the exact plan, rejects stale head or base,
  recomputes records with the BASE comparator, applies the `regression` and `proposed` runs and the
  coverage drop rule, and publishes `crosscheck/gate` for the exact head SHA.
- PR-code jobs run in an author environment (`gate-external` needs a maintainer's approval), no
  job uses the cache, and artifacts pass only by id.

**`crosscheck-approve`** (`issue_comment`; BASE code) turns a maintainer's
`/crosscheck approve …` comment into an approval status on the exact head SHA. **`gate-selftest`**
(BASE code; nightly and on gate changes) runs the negative probes and passes only if each is
rejected.

**Required checks:** `ci` and `crosscheck/gate`. **Bootstrap:** the gate and `gate-selftest` are
merged and green **before** branch protection requires the gate (PLAN M0-19, M0-17).

**Residual limit.** The candidate engine is PR code and can fabricate values inside its sandbox. The
gate protects the judge, the selection, the expected values, result collection and result identity;
**code review of every PR remains mandatory**.

**PR size.** The guard warns above 600 changed lines and fails above 1,000, excluding generated
paths (`data/**`, `tests/crosscheck/golden/**`, `tests/crosscheck/baseline/**`, the generated
`tests/crosscheck/meta/` files `writers.toml`, `dispatch.toml`, `stages.static.toml`,
`headline_keys.toml` and `parser_sections.toml`, the generated code
`crates/core/src/stats/generated.rs`, `*.snap`, images under `__screenshots__/`, lockfiles).

**Nightly:**

- `data-drift`;
- `crosscheck-live`, which covers repro, L6 and drift against PoB `dev`. It uses a credential-free
  oracle job and a BASE-code reporting job;
- `bench`;
- `fuzz` (`build`, `item`, `luapat`, 10 minutes each).

**CODEOWNERS**, one pattern per line (GitHub CODEOWNERS has no brace alternation). The code that
dispatches, runs or publishes the judge is protected like the judge itself, and so is every source
the gate and the guard reach through module paths, the library root of every crate built into
`xtask` (each forbids unsafe code), and what builds them: every `Cargo.toml` and `build.rs`,
`.cargo/` and `rust-toolchain.toml`. A guard test derives the closure and the crate graph.
`Cargo.lock` stays unprotected, so Dependabot can update it:

```
/.github/                                          @nithinbharathwaj
/xtask/src/guard/                                  @nithinbharathwaj
/xtask/src/gate/                                   @nithinbharathwaj
/xtask/src/main.rs                                 @nithinbharathwaj
/xtask/src/lib.rs                                  @nithinbharathwaj
/xtask/src/git.rs                                  @nithinbharathwaj
/xtask/src/flags.rs                                @nithinbharathwaj
/xtask/src/process.rs                              @nithinbharathwaj
/xtask/src/coverage_check.rs                       @nithinbharathwaj
/xtask/src/bin/                                    @nithinbharathwaj
/crates/crosscheck/src/lib.rs                      @nithinbharathwaj
/crates/crosscheck/src/compare.rs                  @nithinbharathwaj
/crates/crosscheck/src/tolerance.rs                @nithinbharathwaj
/crates/crosscheck/src/baseline.rs                 @nithinbharathwaj
/crates/crosscheck/src/inventory.rs                @nithinbharathwaj
/crates/crosscheck/src/records.rs                  @nithinbharathwaj
/crates/crosscheck/src/driver/                     @nithinbharathwaj
/crates/cli/src/eval.rs                            @nithinbharathwaj
/crates/core/src/canon/                            @nithinbharathwaj
/crates/core/src/lib.rs                            @nithinbharathwaj
/crates/core/src/error.rs                          @nithinbharathwaj
/crates/core/src/budget.rs                         @nithinbharathwaj
/crates/core/src/budget/                           @nithinbharathwaj
/crates/core/src/model/                            @nithinbharathwaj
/crates/core/src/stats/                            @nithinbharathwaj
/crates/data/src/lib.rs                            @nithinbharathwaj
/crates/data/src/error.rs                          @nithinbharathwaj
/crates/data/src/manifest.rs                       @nithinbharathwaj
/crates/datagen/src/lib.rs                         @nithinbharathwaj
/crates/moddb/src/lib.rs                           @nithinbharathwaj
/crates/modparser/src/lib.rs                       @nithinbharathwaj
/tests/crosscheck/schema/                          @nithinbharathwaj
/tests/crosscheck/meta/                            @nithinbharathwaj
/tests/crosscheck/fixtures-inventory/              @nithinbharathwaj
/tests/crosscheck/golden/                          @nithinbharathwaj
/tests/crosscheck/selftest/                        @nithinbharathwaj
/tests/crosscheck/tolerance.toml                   @nithinbharathwaj
/tests/crosscheck/known-divergences.toml           @nithinbharathwaj
/tests/crosscheck/numerics-exceptions.toml         @nithinbharathwaj
/harness/pob.lock.toml                             @nithinbharathwaj
/harness/scripts.toml                              @nithinbharathwaj
/harness/producers.toml                            @nithinbharathwaj
/docs/standards/                                   @nithinbharathwaj
**/Cargo.toml                                      @nithinbharathwaj
**/build.rs                                        @nithinbharathwaj
/.cargo/                                           @nithinbharathwaj
/rust-toolchain.toml                               @nithinbharathwaj
```

**Branch protection, today.** With one maintainer account, a required code-owner review cannot be
satisfied by anyone other than that maintainer. The enforceable control is the guard in the gate: a
PR touching any path above fails unless its exact head SHA carries an inventory approval status set
for a `maintain` or `admin` account. "Require branches to be up to date" is on, so base updates
re-run the gate. "Require review from Code Owners" is switched on when a second maintainer joins.

### 4. Test pyramid per crate

| Crate | Unit | Oracle | Property | Crosscheck | Other |
|---|---|---|---|---|---|
| core | yes | L0 numerics, helpers, `Scaler` | `round` monotone; flag-op algebra | L0 | bench `Scaler` |
| moddb | yes | L0 `l0-moddb.v1` plus targeted | sum order-independence **only from bounded generators** (values `k/2^10` with `|k| ≤ 2^30`, at most 64 terms, so every partial sum in every order is exact); adversarial FP sequences compared with PoB's traversal order at L0 | L0 | criterion |
| luapat | yes | L0 luapat | never panics; step budget and depth limit honoured | L0 | fuzz |
| modparser | yes | L1 plus synthetic (cold path) | no panic on arbitrary UTF-8; cache-equivalence (cached equals cold) | L1 | bench scan |
| build | yes | | code ⇄ XML round-trip; local limits (native and WASM) | | fuzz |
| item | yes | L3 | | L3 | fuzz |
| engine | stage tests (constructed and injected `StageCtx`); schedule review tests | | determinism; aggregate request-budget exhaustion (native and WASM) | L2, L4–L6 | criterion `calculate` |
| wasm | | | | native≡WASM on **every slice fixture of the milestone**; a named smoke subset in addition | wasm-bindgen-test |
| web | Vitest | | | | Playwright, screenshots (fallback from M1, asset from M4), axe |

### 5. Engineering standards

- `docs/standards/rust.md`, `typescript.md` and `architecture.md` are the review baseline for every
  PR.
- A new stage, mechanic family, parser handler group or UI screen needs a reviewed design note
  first (`docs/standards/architecture.md`).

## Consequences

- PRs cannot weaken the gate that judges them or choose what it runs. Policy changes are a two-step
  process: merge, then they apply.
- The gate does not replace code review: candidate code can still fabricate values.
- Contributors can build and test everything except live mode without Docker or Lua.

## Rejected alternatives

- **Running the guard and comparator from the PR's own revision.** The PR controls its own judge.
- **Scoring actuals produced by a PR-controlled job (`workflow_run` over a `pull_request` job).** It
  proves the values match, not which fixtures ran in which mode for which commit.
- **Vendoring PoB as a submodule.** It is 350 MB of images. A sparse partial clone is used instead.
- **Fewer, larger crates.** They give weaker boundaries, more merge conflicts and slower builds.
