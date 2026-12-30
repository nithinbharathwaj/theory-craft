# Contributing

Thanks for helping. Start with [docs/PLAN.md](docs/PLAN.md) to find a task, and read
[docs/standards/](docs/standards/) before you write code:

- [Rust](docs/standards/rust.md)
- [TypeScript](docs/standards/typescript.md)
- [Architecture](docs/standards/architecture.md)

## Set up

1. Install [rustup](https://rustup.rs). It reads `rust-toolchain.toml` and installs the pinned
   toolchain and the `wasm32-unknown-unknown` target on first use.
2. Install the check tools: `cargo install --locked cargo-deny typos-cli`.
3. For the web app, install Node 26 or later (`engines` in `apps/web/package.json`) and pnpm, then
   run `pnpm install` in `apps/web`. To run or typecheck the app, also run
   `cargo install --locked wasm-bindgen-cli --version 0.2.130` (the `wasm-bindgen` version in
   `Cargo.lock`), then `pnpm --dir apps/web engine` once to build the engine (`dev` and `build`
   rerun it).
4. To see class art, run `pnpm --dir apps/web art` once, before `pnpm dev` or `pnpm build`
   (restart a running dev server). It downloads the art from the pinned Path of Building commit
   into the gitignored `apps/web/public/art/`. It is a manual step: `pnpm build` does not run it.
   If an old checkout has an untracked `apps/web/public/mock/`, delete it: it is no longer
   gitignored and Vite would copy it into `dist`.
   The art is never committed (Art © Grinding Gear Games, not affiliated). Without it the app runs in [fallback mode](docs/design/ui/class-art.md#how-the-app-loads-it).
   To see the tree, gem and UI art, run `pnpm --dir apps/web assets:fetch` once in the same way. It
   downloads the asset package pinned by `apps/web/assets.lock.json`, checks its sha256 and unpacks it
   into the gitignored `apps/web/public/assets/` ([asset-package.md](docs/design/ui/asset-package.md)).
   When you change the package's code or bump the data pin, rebuild it with
   `cargo xtask pob fetch && cargo xtask assets` and put the printed sha256 in the lock; the `assets`
   workflow checks that CI builds the same bytes.
5. Install Docker only if you work on the harness or live crosscheck. Everything else runs without it.

## Claim a task

Open an issue titled with the task ID (for example `M0-07: comparator`) before you start, after
checking that none exists. Finished tasks are marked **Done** in [docs/PLAN.md](docs/PLAN.md).

## Recipes

[Architecture standards](docs/standards/architecture.md#recipes) has the steps to
[add a stage](docs/standards/architecture.md#add-a-stage),
[a mechanic family](docs/standards/architecture.md#add-a-mechanic-family),
[a parser handler group](docs/standards/architecture.md#add-a-parser-handler-group) or
[a UI screen](docs/standards/architecture.md#add-a-ui-screen).

## Add a fixture

An L4 fixture is a build that Path of Building calculates and our engine must match. Generating its
goldens needs Docker.

1. Write `tests/crosscheck/fixtures/L4/<id>.toml`. The format, and what PoB rejects, are in
   [crosscheck §4](docs/design/crosscheck.md#4-l4-scenario-fixture-fixturesl4idtoml).
2. Add the id to `tests/crosscheck/fixtures-inventory/fixtures.toml`, with `level = "L4"` and
   `status = "active"`.
3. For each mechanic the fixture names, add a case to `tests/crosscheck/meta/mechanics.toml`: the
   fixture and a control fixture whose PoB output differs.
4. For the gate and `tc diff` to score it, list it in a slice in
   `tests/crosscheck/fixtures-inventory/slices/`
   ([crosscheck §6](docs/design/crosscheck.md#6-applicability-and-slices-fixtures-inventoryslicesnametoml)).
5. Generate its goldens, update the baseline and check:

   ```sh
   cargo xtask pob fetch
   cargo xtask crosscheck regen --level L4
   cargo xtask trace aggregate
   TC_UPDATE_BASELINE=1 cargo test -p tc-cli --test l4_oracle
   cargo test -p xtask --test fixture_slices
   ```

Commit the generated files. They are protected paths, so the PR needs a maintainer's approval
(rule 4 below). A real build contributed as an L5 fixture needs its owner's consent; see
[crosscheck §13](docs/design/crosscheck.md#13-l5-publication-allowlist).

## Bump the PoB pin

`harness/pob.lock.toml` pins the PoB commit and test image that results must match. Pin only a PoB2
release commit (`Release x.y.z` on `master`), never a `dev` commit. A bump is its own PR;
[ADR-0003 §7](docs/adr/0003-crosscheck-differential-suite.md) says what it may change.

1. Set `commit` in `harness/pob.lock.toml`, and `tree_version` or `image` if upstream changed them.
2. Regenerate the data and goldens (needs Docker):

   ```sh
   cargo xtask pob fetch
   cargo xtask harness run dump_data && cargo xtask harness run dump_parser \
     && cargo xtask harness run gen_l1 L4
   cargo xtask data regen
   cargo xtask crosscheck regen --level L4
   ```

3. Regenerate the other pin-derived files. `harness/producers.toml` lists every generator and its
   outputs.
4. Update the L4 baseline (`TC_UPDATE_BASELINE=1 cargo test -p tc-cli --test l4_oracle`) and any
   test that hard-codes the old pin.
5. Publish a new asset package and update `apps/web/assets.lock.json`
   ([asset-package.md](docs/design/ui/asset-package.md)). The class art has its own pin,
   `apps/web/art.lock.json`.

## Quick checks while you work

Run these on what you touched. CI runs the full set on the PR.

```sh
cargo fmt
cargo clippy -p <crate> --all-targets -- -D warnings
cargo test -p <crate>
pnpm --dir apps/web typecheck
pnpm --dir apps/web lint
pnpm --dir apps/web test <file>
```

## Verify before you open a PR

Every command must pass:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo xtask deps-check
cargo xtask doc-examples
typos
cargo xtask trace aggregate --check
cargo xtask stages scan --check
cargo xtask parser-sections --check
cargo xtask codegen --check
```

`stages scan` and `parser-sections` read PoB at the pin, so run `cargo xtask pob fetch` first.

`cargo xtask codegen` writes `crates/core/src/stats/generated.rs` from
`crates/core/stats/outputs.toml`. `xtask` builds against `tc-core`, so it cannot run while
`tc-core` fails to compile. Change `outputs.toml` and run codegen before using a new generated
item in `tc-core`. If a committed `generated.rs` is broken, restore a good one, then rerun
codegen:

```sh
git checkout <good-commit> -- crates/core/src/stats/generated.rs
cargo xtask codegen
```
Two more checks read container output, so they need Docker:

```sh
cargo xtask harness run gen_numerics && cargo xtask numerics-scan --check
cargo xtask harness run dump_meta && cargo xtask headline-keys --check
```

When touching the gate (`crates/gate/`, `crates/judge/`, `crates/canon/`,
`tests/crosscheck/selftest/` or the gate workflows), also run its negative probes:

```sh
cargo test -p tc-gate --test gate_selftest
```

When touching `harness/` or the `xtask` harness code (`xtask/src/pob.rs`, `xtask/src/harness*`),
also run the Docker smoke tests:

```sh
cargo xtask pob fetch && cargo test -p xtask --test harness_docker -- --ignored
cargo test -p tc-core -- --ignored
```

When touching the live oracle (`harness/lua/oracle.lua`, `harness/lua/lib/golden_build.lua` or the
xtask live client), also rebuild every active L4 fixture live and compare it with the goldens:

```sh
cargo xtask crosscheck live
```

When touching tree pathing or ops (`crates/build/src/pathing.rs`, `crates/build/src/ops.rs` or
`harness/lua/lib/l6_ops.lua`), also compare seeded tree edits with PoB live (needs Docker; see
[docs/cli.md](docs/cli.md#cargo-xtask-crosscheck-pathing)):

```sh
cargo xtask crosscheck pathing
```

When touching `tc_core::model` or the data dump (`harness/lua/dump_data.lua`), also convert every
dumped mod to the model and back (the Docker suite above runs the same check at the pin):

```sh
cargo xtask harness run dump_data && cargo xtask model-roundtrip
```

When touching the data dump, the parser dump (`harness/lua/dump_parser.lua`), `gen_l1`,
`crates/datagen` or `crates/data`, also check that the committed `data/` is exactly what the
dumps and the L1 parse corpus generate (the `data-drift` check, ADR-0002 §3). After a pin bump,
`cargo xtask data regen` rewrites it:

```sh
cargo xtask harness run dump_data && cargo xtask harness run dump_parser \
  && cargo xtask harness run gen_l1 L4 && cargo xtask data check
```

When touching `tc_core::calc::pob_math` or the numerics runner, also score the numerics corpus
(Docker generates it; every case must pass):

```sh
cargo xtask harness run gen_numerics && cargo xtask crosscheck run --kind l0-numerics
cargo xtask crosscheck run --kind l0-helpers
cargo xtask crosscheck run --kind l0-numerics --target wasm32   # needs Node, any version with node:wasi
cargo xtask crosscheck run --kind l0-helpers --target wasm32
```

When touching the tree geometry (`crates/data/src/geometry.rs`, `crates/wasm/src/geometry.rs`) or
`harness/lua/gen_geometry.lua`, regenerate the connector oracle in `tests/crosscheck/golden/geometry/`
and its manifest:

```sh
cargo xtask harness run gen_geometry && cargo xtask geometry install && cargo xtask crosscheck manifest
```

When touching `crates/moddb`, `tc_core::calc` or the L0 ModDB runner, also replay the L0 ModDB
corpus (every record must pass):

```sh
cargo xtask harness run gen_l0 && cargo xtask harness run dump_data
cargo xtask crosscheck run --kind l0-moddb
cargo xtask crosscheck run --kind l0-moddb --target wasm32
```

When touching `crates/luapat` or the L0 luapat runner, also replay the luapat corpus (native only;
every record must pass), run the crate's tests on WASM, and fuzz the matcher (nightly Rust):

```sh
cargo xtask harness run gen_luapat && cargo xtask crosscheck run --kind l0-luapat
cargo test -p tc-luapat --target wasm32-unknown-unknown
cargo fuzz run luapat_find   # from fuzz/
```

When touching `crates/wasm` or anything it builds on, also run its tests in Node and check the
module's size budget (needs `wasm-bindgen-test-runner` at the `wasm-bindgen` version in
`Cargo.lock`, and Node):

```sh
cargo test -p tc-wasm --target wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown -p tc-wasm
module=target/wasm32-unknown-unknown/release/tc_wasm.wasm
test -s "$module" && size=$(set -o pipefail; gzip -c "$module" | wc -c) && test "$size" -le 3000000
```

When touching `.github/workflows/`, also lint the workflows (the `crosscheck-gate` trust rules and
SHA pinning are in `xtask/tests/workflow_lint.rs`):

```sh
cargo test -p xtask --test workflow_lint
docker run --rm -v "$PWD:/repo:ro" --workdir /repo rhysd/actionlint:1.7.12
docker run --rm --network none -v "$PWD:/repo:ro" --workdir /repo \
  ghcr.io/zizmorcore/zizmor:1.33.1@sha256:ecd3ffe6158de1322e05a044ed43749bee12b1dccb7e1a7859bc6ac4b2a1c516 \
  --offline .github/workflows
```

`.github/actionlint.yaml` silences only actionlint's unknown-key error for `cache-mode`, which
actionlint 1.7.12 predates. To retry a `crosscheck-gate` run, use **Re-run all jobs**: a partial
re-run mixes run attempts and is rejected.

Add the task's own acceptance command from [docs/PLAN.md](docs/PLAN.md). The `ci` workflow runs the same checks, plus
the WASM build and coverage floors ([ADR-0005](docs/adr/0005-repo-ci-quality-gates.md)).

## Rules

**Available:** `cargo xtask crosscheck regen --level L4` (goldens and traces: the `golden` and
`trace` containers, then `crosscheck install --level L4` and `crosscheck manifest`, each of which
also runs alone), the generators of `tests/crosscheck/meta/` (`trace aggregate`, `stages scan`,
`headline-keys` after `harness run dump_meta`, and `parser-sections`, each with `--check` to
compare without writing),
`crosscheck producers` (the producer manifest check) and
`crosscheck repro --runs N [--producer <name>…]` (the reproducibility check); see
[design note §5.4 and §10](docs/design/crosscheck.md). The `crosscheck-gate` workflow runs the
guard (`cargo xtask guard --base <sha> --head <sha> --repository <owner/name> --pr <n>`: protected
paths, PR size and pin-bump scope)
and publishes `crosscheck/gate`, which also fails when a floored crate loses more than 0.5 pp of
line coverage against BASE ([design note §14.2](docs/design/crosscheck.md)). A protected-path
change, or a pin bump's change outside its scope, fails the guard until a maintainer approves the
exact head SHA with `/crosscheck approve`
([docs/maintainers.md](docs/maintainers.md)). **Not yet available:** `--update-baseline` arrives
with a later PLAN task.

The L4 baseline, `tests/crosscheck/baseline/oracle/L4.tsv`, is regenerated with
`TC_UPDATE_BASELINE=1 cargo test -p tc-cli --test l4_oracle`. Do it when your change moves an L4
record, or adds or retires a fixture, and commit the result: the gate fails a PR whose baseline
is not its `proposed` run's records.

1. **One task, stage, handler group or screen per PR.** Start the title with the task ID, for
   example `M0-01: workspace skeleton`. Keep the PR under about 600 changed lines, excluding
   generated files. The guard warns above 600 and fails above 1,000.
2. **Write a short design note first** for a new stage, mechanic family, handler group or screen
   (see [architecture](docs/standards/architecture.md)).
3. **Implement behaviour, not translations.** This is a clean-room rule: do not translate PoB's Lua.
   Name the PoB location that defines the behaviour in a behaviour reference comment (format in
   [ADR-0001 §11](docs/adr/0001-pob-exact-results-clean-room-architecture.md)). Never copy PoB data
   into Rust literals; use `tc-data`.
4. **Locked paths change only with approval.** The CODEOWNERS paths in
   [ADR-0005 §3](docs/adr/0005-repo-ci-quality-gates.md) change only with a maintainer's
   inventory approval of the exact head SHA ([crosscheck §14.3](docs/design/crosscheck.md)); a new
   push invalidates it. Symlinks and submodules are not accepted anywhere. Never
   edit goldens by hand: they come only from `cargo xtask crosscheck regen`, and baselines change
   only through `TC_UPDATE_BASELINE=1 cargo test -p tc-cli --test l4_oracle`. Owning tasks legitimately add schemas,
   `landed.toml` entries and slices.
5. **Parity must not regress.** Your PR must show that the task's records pass and that no
   previously passing record fails ([ADR-0003](docs/adr/0003-crosscheck-differential-suite.md)).
   The gate does not replace review; every PR is reviewed.
6. **Surface problems as diagnostics.** Unparsed mods and unsupported mechanics produce
   diagnostics and count as non-pass. Never ignore them silently.

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org): `type(scope): summary`, for
example `feat(moddb): add MORE mod stacking`. Common types are `feat`, `fix`, `docs`, `test`,
`refactor`, `chore` and `ci`.
