# theory-craft: roadmap

theory-craft is a free, source-available build planner for Path of Exile 2. A single Rust calculation engine
runs in the browser (as WASM in a Web Worker) and later on the desktop (Tauri). The engine has its
own clean architecture and produces **the same results as Path of Building PoE2 (PoB2)**. The
**crosscheck** suite enforces this.

- Upstream pin: PoB2 `868135ae474ee4014a32e3bd6a4a1d7a6e1ad4e9` (2026-12-12), PoE2 1.0, passive tree `1_0`.
  Next pin: release 0.28.1 `60e8e7c4b` ([pin bump group](#pb-pin-bump-to-pob-0281)).
- Harness image: `ghcr.io/pathofbuildingcommunity/pathofbuilding-tests@sha256:171dc3da…5daf`.
- Toolchain: Rust 1.100.1 with `wasm32-unknown-unknown`.

Decisions live in [`docs/adr/`](adr/README.md), and coding and extension rules in
[`docs/standards/`](standards/).

## What changed from the original plan, and why

| Original | Now | Why |
|---|---|---|
| M0 skeleton included Tauri, Engine stubs and a web worker | M0 is foundations: repo, trusted CI, a hardened harness, crosscheck plumbing, numerics, build codes | The risk is correctness and gate integrity |
| M1 was data and the tree UI | M1 is a **vertical slice**: domain model, explicit schedule, attributes, pools and resists equal to PoB, native and WASM, plus a deployed, themed page | It proves every layer end to end |
| (first revision) a dependency-derived stage graph from M1 | An explicit, reviewed schedule until M6; derived scheduling and incremental recalculation only with full effect declarations and an equivalence test | Output declarations do not capture state mutations |
| The engine was a port of PoB modules | **Clean-room architecture with PoB-exact results** (ADR-0001) | Maintainability and extensibility; parity is enforced by crosscheck and checkpoints |
| Compare breakdowns; tolerance 1e-4 | Exact L0 primitives; outputs on pinned slices: bit-equal or at most 4 ULPs, discrete values exact, required present and absent keys | Breakdowns are display strings, and epsilons hide real differences |
| Build codes as golden inputs | PoB-written XML from scenarios built through PoB's API | Readable, and free of personal data |
| A few hundred real build codes | Consenting contributors, an allowlist sanitiser, exact-text approval | Privacy |
| Patch day is new data only | New data, plus behaviour changes found through traces and checkpoints | PoB changes code too |
| Tauri early | Tauri in M6 | No correctness value before then |
| Pin any PoB commit; M6 before M7 | Pin only PoB release commits; the 0.28.1 bump (PB), then launch (M7), then M6 | The old pin predates 1.0 balance, so launch needs 0.28.1. The optimiser and desktop add nothing to launch |

## Conventions

- **Task ID** is `M<milestone>-<nn>`.
- **Deps** come in two kinds:
  - **impl**: what must exist before coding can start;
  - **gate**: what must exist for the acceptance test to be runnable and passable, such as fixtures,
    slices or oracle data.
- **Size**:
  - S is up to about 200 changed lines;
  - M is up to about 600.
  
  Generated files are excluded (ADR-0005). Any task that grows beyond M is split before starting.
- **∥** marks tasks that can run in parallel once their implementation dependencies are met.
- **Slices.** Every parity acceptance test names a pinned slice,
  `tests/crosscheck/fixtures-inventory/slices/<task-id>.toml`, which lists the fixtures, actors,
  applicable keys and modes (design note §6). Slices are created by fixture tasks, and changing them
  needs an inventory approval bound to the head SHA (design note §14.3).
- **Verification** for every Rust task:
  - the command block in [CONTRIBUTING.md](../CONTRIBUTING.md#verify-before-you-open-a-pr);
  - plus the task's own command.
- **Crosscheck proof.** The protected gate selects, runs and scores the records. The task's slice
  records must be `PASS` in the `proposed` run, with no regressions in the `regression` run.
- **Normative examples.** A task that owns an example in `docs/design/crosscheck.md` adds its schema
  and lists itself in `tests/crosscheck/schema/landed.toml`; `cargo xtask doc-examples` (from M0-01)
  then fails if the schema is missing or the example is invalid. M3-22 makes the check strict.
- **Producers.** A task that adds a producer (container script or host command) registers it in
  `harness/producers.toml`, takes M0-11 as a dependency, and passes `repro` for its outputs.
- **Protected inventory.** A task's records join the required gate only when its eval kind is in
  BASE's `kinds.toml` and its producer passed `repro` (design note §14.5). Until then the task proves
  them with `cargo xtask crosscheck run --kind <k>` in `ci`.
- **Budgets.** Engine-side code charges the request budget before every input-dependent loop and
  reserves before every input-dependent allocation growth (ADR-0001 §6).
- **Design notes.** A task that adds a stage, mechanic family, parser handler group or UI screen
  begins with a design note (`docs/standards/architecture.md`).
- **Behaviour references.** Stage and handler tasks name the PoB location that defines the
  behaviour. The task implements that behaviour; it does not translate the code.

---

## M0: Foundations

**Goal.** The protected crosscheck gate, the pinned and hardened harness, the crosscheck plumbing
(canon, comparator, two-run ratchet, trace), numerics conformance and safe build-code handling are
all in place.

**Exit criteria:**

1. `crosscheck-gate` passes on healthy PRs with the positive self-test corpus, `gate-selftest`
   rejects every negative probe (5-ULP, malformed artefact, stale identity, comparator swap with the
   guard satisfied), and approvals are bound to head SHAs. **Then** branch protection requires `ci`
   and `crosscheck/gate`.
2. `cargo xtask harness run hello` (batch) and a live `hello` round trip both work under the full
   hardening flags, and the framed reader rejects oversized and out-of-prefix output. `selftest`
   reports 1035/1035.
3. The final reproducibility gate (M0-18) passes for **every** producer in `harness/producers.toml`,
   container and host producers alike: 3 fresh containers, 2 checkout paths, byte-identical.
   **Met** (M0-18, 2026-12-10): `repro --runs 3` over all 17 producers was byte-identical across
   three checkout copies at different paths; `.github/workflows/repro.yml` repeats it nightly.
4. The canon round-trip collision suite passes in both directions, Lua → Rust → Lua.
5. Numerics conformance reports every inventoried function and operator with typed result tuples.
   The default tolerance in ADR-0003 §4 is confirmed, or amended with measured data.
6. Line coverage is at least 90% for `tc-crosscheck` and `tc-build`. `tc-build`'s local limit tests
   pass on native and WASM.
7. Every normative example owned by an M0 task validates, and each M0 owner is in
   `schema/landed.toml`.

### M0-01 · Repo skeleton, licence, toolchain, shared checks · **Done** (#1, #2)

- **Deps:** impl none; gate none. **Size:** M.
- **Scope:**
  - `Cargo.toml` (workspace, edition 2024, `[workspace.lints]` per `docs/standards/rust.md`);
  - `rust-toolchain.toml`;
  - a stub for every crate listed in ADR-0005, plus `xtask`;
  - `LICENSE`, `NOTICE`, `README.md` (description, GGG credit, disclaimer, short credits) and
    `CONTRIBUTING.md` (the contributor rules below);
  - `.gitignore` (`.private/`, `.claude/`, `CLAUDE.md`, `target/`, `.cache/`, `node_modules/`);
  - `.gitattributes` (`linguist-generated` for generated paths);
  - `deny.toml` (licences, and the `tc-modparser` ban with wrappers);
  - `clippy.toml`, `typos.toml`, `.editorconfig`;
  - **`cargo xtask deps-check`** (the `cargo tree` assertions of ADR-0005 §1);
  - **`cargo xtask doc-examples`**, the normative-example validator (design note preamble), with an
    empty `tests/crosscheck/schema/landed.toml`.
- **Acceptance:**
  - build, clippy, test, deny and deps-check pass; a planted `tc-engine → tc-modparser` edge fails
    deps-check;
  - `doc-examples` fails for a listed owner whose schema is missing or whose example is invalid, and
    skips unlisted owners;
  - `cargo build -p tc-core --target wasm32-unknown-unknown` succeeds.
- **Delivery:** two PRs to stay within size M: (1) the skeleton, configuration and `deps-check`;
  (2) `doc-examples`. `CONTRIBUTING.md` lands in a separate docs PR.

### M0-02 · `ci` workflow ∥ · **Done** (#4)

- **Deps:** impl M0-01. **Size:** S.
- **Scope:** `.github/workflows/ci.yml` (`pull_request`; `permissions: contents: read`; no secrets):
  rust, wasm-check and coverage jobs.
- **Acceptance:** it runs on a test PR, and a write attempt with the job token in a dry-run step
  fails.

### M0-03 · `crosscheck-gate` workflow and isolated candidate execution · **Done** (#9–#12, #19–#25, #207, #208, #210, #212, #213)

- **Deps:** impl M0-02. **Size:** M.
- **Scope** (design note §14.2):
  - `.github/workflows/crosscheck-gate.yml` (`pull_request_target`) with jobs `plan` (BASE code),
    `build-candidate` (PR code, `permissions: {}`, expected-result paths deleted before building, a
    static `tc` binary uploaded as `candidate-bin`, `untrusted-` cache namespace), `collect` (BASE
    code, `permissions: {}`, candidate run in the sandbox container with only prescribed inputs) and
    `evaluate` (BASE code; status `crosscheck/gate`, sticky comment);
  - `crates/crosscheck/src/driver/`: run identity, `plan.json` and `results.json` schemas, eval
    protocol v1 framing (length-prefixed, per-item and per-run timeouts, byte caps, `ERROR`
    records), the sandbox argv, exact-plan and stale head/base verification, `kinds.toml`;
  - `xtask guard`: protected paths, PR size, `pob-bump` scope (approval checks are M0-21).
  - the coverage drop rule (ADR-0005 §3): no floored crate drops more than 0.5 pp, computed
    against BASE coverage in the trusted gate.
- **Acceptance:**
  - driver unit tests: oversized, truncated and malformed frames, a hung candidate, and a crashing
    candidate each yield `ERROR` records; the sandbox argv snapshot has no network, no writable
    mount and no `-e`;
  - `evaluate` tests: results for a different plan hash, missing, extra and duplicate items, and a
    moved head or base are rejected;
  - a workflow lint test: `build-candidate` and `collect` have no permissions and no secrets,
    `build-candidate` downloads nothing, and no job with permissions checks out PR code.
  - a PR that lowers a floored crate's line coverage by more than 0.5 pp against BASE fails the
    gate.
- **Delivery:** three parts.
  - (a) the driver library in `crates/crosscheck/src/driver/`, as four stacked PRs: identity and
    kinds; plan, results and staging; protocol, sandbox and log; session.
  - (b) `tc eval --protocol 1`, the `xtask gate plan | collect | evaluate` subcommands, the report
    writer (every candidate reason rendered in a code span) and `xtask guard`.
  - (c) the workflow, the workflow lint, the coverage drop rule and the doc updates. Part c also
    owns two obligations:
    - `evaluate` compares `candidate_sha256` with the digest of the `candidate-bin` artifact;
    - every artifact is downloaded by artifact id taken from job outputs, never by name.

### M0-04 · PoB pin, sparse fetch, hardened runner ∥ · **Done** (#16, #17, #18)

- **Deps:** impl M0-01. **Size:** M.
- **Scope:**
  - `harness/pob.lock.toml` and `harness/scripts.toml` (allowlist with argument schemas and
    `kind = batch|live`);
  - `xtask pob fetch` (partial, sparse clone; verifies the commit);
  - `xtask harness run`: argv vectors only; the **batch** and **live** (`-i`) shapes of design note
    §2; minimal read-only mounts; the hardening flags; host timeouts; the world-readable mount check;
  - `harness/lua/boot.lua`, `hello.lua`, and `hello` support in `oracle.lua`'s request loop;
  - `xtask harness selftest` (busted).
- **Acceptance:**
  - batch `hello` prints JSON, a live `hello` request gets its response, and `selftest` reports
    1035/1035, all under the hardening flags (output-rejection smoke tests are in M0-20);
  - unit tests reject a script that is not on the allowlist, and invalid IDs, paths and integers;
  - argv snapshot tests for both shapes confirm there is no `sh -c`.
  - Owns example `pin`.

### M0-05 · Canonical encoder (`canon.lua`) · **Done** (#33, #34)

- **Deps:** impl M0-04. **Size:** M.
- **Scope:** `harness/lua/lib/canon.lua` and `harness/lua/test_canon.lua`, implementing design note
  §3: typed keys and escapes, markers (`-0`, `inf`, `nan`, `empty`, `fn`), nested and flattened
  forms, sorted keys, fail-closed key types, and the full-canonical mod-list sort.
- **Acceptance:** the in-container self-test passes, covering:
  - every leaf kind;
  - every escape;
  - integer versus string keys;
  - unsupported keys raising errors;
  - hash tables built in different insertion orders giving identical bytes.

### M0-06 · Canon codec (`tc_core::canon`) and round-trip collision suite ∥ · **Done** (#13, #14, #15, #39)

- **Deps:** impl M0-01; gate M0-05. **Size:** M. The codec is written from crosscheck.md §3, not
  from `canon.lua`; only the cross-language round trips need M0-05.
- **Scope:** `crates/core/src/canon/`: `CanonValue` (crosscheck.md §3.3), `decode(&[u8])` (with
  `serde_json`'s `float_roundtrip` enabled here), `encode` with an exact `%.17g` emulation, key
  escapes, markers, and the flattened typed paths (crosscheck.md §3.4). Pure and WASM-safe;
  `tc-core` gains `serde` and `serde_json` and still depends on no `tc-` crate. `tc-crosscheck`, `tc-data`,
  `tc-datagen` and the engine projection use it (design note 0001 §8).
- **Acceptance:**
  - Rust-only, runnable at merge: golden byte vectors written from crosscheck.md §3 for every leaf
    kind, marker, escape and key type; `%.17g` golden strings for `0.1`, `1/3`, `1e21`, `1e-7`,
    subnormals, ±2^53 and `f64::MAX`; a hard correctly-rounded parse case; decode → encode is the
    identity on every vector; the codec builds for wasm32;
  - gate (M0-05): Lua → Rust → Lua and Rust → Lua → Rust round-trips are byte-identical for `"1"`
    vs `1`, `"#1"`, `"a/b"`, `"~"`, `"$f"`, nested `{}`, mixed tables, `-0`, ±2^53, and for the
    golden vectors above. A difference is fixed in whichever side departs from crosscheck.md §3.

### M0-07 · Comparator, presence rules and tolerance · **Done** (#41, #42, #43)

- **Deps:** impl M0-06. **Size:** M.
- **Scope:** `crates/crosscheck/src/{compare,tolerance}.rs`, and
  `schema/{tolerance,slice}.v1.json`. The rules are in design note §9:
  - the two tiers;
  - the release-gate rule: bit-equal, or ≤ N ULPs with zero-ness and sign agreeing, or a per-key
    `rel` override; **no `abs`**;
  - NaN and infinities; exact discrete values;
  - required-present (`MISSING`), required-absent (`PRESENT`), and extra paths under applicable
    collections;
  - advisory comparison outside the applicable set;
  - override inheritance, precedence and configuration errors (including `rel` in `[default]` and
    unknown fields).
- **Acceptance:** at least 60 table-driven cases, covering zero crossings, ±0, 4 versus 5 ULPs,
  `rel` overrides at the boundary, present-zero versus missing, a required-absent key that appears, a
  required-absent table prefix, an extra path under a closed versus an open prefix, and glob
  specificity ties raising errors. Owns examples `slice` and `tolerance` (adds itself to
  `landed.toml`).

### M0-08 · Records, inventory, two-run ratchet · **Done** (#61–#65)

- **Deps:** impl M0-07. **Size:** M.
- **Scope:** `crates/crosscheck/src/{records,inventory,baseline}.rs`:
  - keyed records and the TSV baseline;
  - inventory items with input sha256;
  - the `regression` and `proposed` runs (design note §9.6): run selection from BASE and PR
    inventories, the regression rule, the baseline-equality rule;
  - same-id input changes; independent inventory and regression approvals (inputs to M0-21);
  - the `ERROR` status;
  - the pin-bump report grouping.
- **Acceptance:** unit tests for each regression class, an approved inventory change (listed, never
  counted as improvement), a same-id input change (both records reported), an inventory approval
  that does **not** approve a regression, the regression-set hash, a stale committed baseline, and the single-run shortcut when
  nothing changed.

### M0-09 · Report, to-do list, attribution, scoreboard · **Done** (#89–#94)

- **Deps:** impl M0-08. **Size:** M.
- **Scope:** `crates/crosscheck/src/{report,todo,attribution,score}.rs`:
  - attribution by **instance matching** per fixture through `checkpoint_map.toml`: first diverging
    `reliable` instance; candidate stages for `coupled` rows and unmapped keys;
  - report JSON and markdown (BASE SHA and comparator hash in the header);
  - `todo.jsonl`; `score.json`.
- **Acceptance:** insta snapshots from synthetic records and capture instances; the first diverging
  instance is named correctly in three scenarios, including a repeated pass (occurrence 2); a
  `coupled` row reports candidate stages.

### M0-10 · Golden writer and scenario builder · **Done** (#44–#50)

- **Deps:** impl M0-05, M0-20. **Size:** M.
- **Scope:**
  - `harness/lua/golden.lua` and `scenario.lua`, writing through `lib/emit.lua`;
  - dynamic collections (`SkillDPS` and similar) kept in PoB's insertion order, with missing fields
    absent;
  - `schema/{fixture-l4,golden-build,golden-mods}.v1.json`;
  - `xtask` fixture TOML → JSON conversion with validation;
  - `cargo xtask crosscheck regen --level L4`;
  - `golden/MANIFEST.json`; `fixtures-inventory/fixtures.toml`;
  - the `golden` (container) and `golden-manifest` (host) entries in `harness/producers.toml`.
  
  Reproducibility of these outputs is first proven in M0-11.
- **Acceptance:** `empty-warrior-l1` and `empty-sorceress-l90` produce `build.xml`, `golden.json`
  and a layered `mods.json`, all valid against their schemas. Owns examples `fixture-l4` and
  `golden-build`.
- **Follow-ups** (not part of this task):
  - `golden.lua` could not encode `/ReqStrItem`, `/ReqDexItem` and `/ReqIntItem`. Since M2-32 the
    golden writer and the trace project each to an identity, its source kind plus the item slot or
    gem id (crosscheck §5.1). No task owns the stage that writes them, the attribute-requirement
    block of `calcs.perform` (`CalcPerform.lua:2094–2196` at `868135ae`).

### M0-11 · Reproducibility checker and producer manifest · **Done** (#75–#77)

- **Deps:** impl M0-20; gate M0-10. **Size:** M.
- **Scope:** `harness/producers.toml` (schema and checker: every artefact-writing batch script and
  host `xtask` producer is listed); `harness/lua/selftest_producer.lua` with a deterministic and a
  planted-nondeterministic mode; `cargo xtask crosscheck repro --runs N [--producer …]` with fresh
  containers, different checkout paths and host producers re-run per run; `unstable.json` on any
  difference.
- **Acceptance:**
  - the deterministic synthetic producer passes with N = 3, and the planted one is detected with its
    path and values;
  - an unlisted artefact-writing script or host command fails the manifest check;
  - **first real proof:** `repro --runs 3 --producer golden --producer golden-regen --producer
    golden-manifest` passes.

### M0-12 · Runtime trace and call capture points (Lua) · **Done** (#86–#88)

- **Deps:** impl M0-10; gate M0-11. **Size:** M.
- **Scope:** `harness/lua/lib/trace.lua` (design note §7.1–7.2):
  - output proxies, including nested tables;
  - write records with writer, line, call and instance;
  - entry-point wrappers through the `calcs` table, with actor, skill and pass;
  - `call` capture points (entry and exit) producing **instances** keyed by
    `(point, actor, skill, hand, pass, occurrence)`;
  - the traced-equals-untraced validity check, and the completeness check;
  - `schema/trace.v1.json`; the `trace` entry in `producers.toml`.
- **Acceptance:**
  - the traces for both empty fixtures are valid and complete, and their outputs equal the untraced
    goldens byte for byte;
  - a planted write via an alias is still recorded;
  - `repro --producer trace` passes. Owns example `trace`.

### M0-13 · Capture points, writer map, dispatch contract, metadata · **Done** (#120–#126)

- **Deps:** impl M0-12; gate M0-11. **Size:** M.
- **Scope:**
  - `meta/capture_points.toml` (schema `capture-points.v1`; `call` points for `initEnv`, `perform`,
    `defence`, `buildDefenceEstimations`, `triggers`, `offence`);
  - `xtask trace aggregate`, which writes `meta/writers.toml` (all writers) and `meta/dispatch.toml`;
  - `xtask stages scan`, which writes `meta/stages.static.toml` (and re-checks for
    `pairs`/`rawget` over `output`);
  - `dump_meta.lua`, which writes `meta/headline_keys.toml`; `xtask parser-sections`;
  - a `--check` freshness mode;
  - `crosscheck install` copies each fixture's `trace.json` next to its `golden.json` and into
    `MANIFEST.json`, refusing a trace whose traced `golden.json` differs (design note §7.2);
  - host-producer entries in `producers.toml` for `writers.toml`, `dispatch.toml`,
    `stages.static.toml` and `headline_keys.toml`.
- **Acceptance:** `repro` passes for these producers; `dispatch.toml` lists the observed call order
  for the empty fixtures; `--check` exits non-zero on drift; the scan reports zero `pairs`/`rawget` over `output`. Owns examples
  `capture-points` and `dispatch`.

### M0-14 · Numerics A: inventory and corpus (Lua) · **Done** (#66–#73)

- **Deps:** impl M0-05, M0-20; gate M0-11. **Size:** M.
- **Scope:**
  - `xtask numerics-scan`. It resolves local aliases (`local m_floor = math.floor` and similar, and
    `bit.*` aliases) across `Modules/Calc*.lua`, the ModStore, ModDB and ModList classes,
    `Modules/Common.lua` and `Data/Global.lua` (the `AND64`/`OR64` family). It fails if the corpus
    misses an inventoried function or operator.
  - `harness/lua/gen_numerics.lua`: at least 10,000 seeded cases per function or operator, with
    **typed argument and result tuples** (design note §8.1: `modf` returns two values; `tonumber`
    takes strings and may return `nil`). The edge cases include ±0, subnormals, ±inf, NaN, `.5`
    boundaries and 2^53.
  - the `gen_numerics` entry in `producers.toml`.
- **Acceptance:** the inventory is checked in at `meta/numerics_inventory.toml`;
  `repro --producer gen_numerics` passes. Owns example `numerics`.
- **Note:** three runs of the generator were byte-identical; `repro --producer gen_numerics` itself
  is proven in M0-11, once the checker exists.

### M0-15 · Numerics B: Lua primitives in Rust and conformance · **Done** (#108–#115)

- **Deps:** impl M0-14, M0-06. **Size:** M.
- **Scope:**
  - `crates/core/src/calc/pob_math/lua.rs`: `floor`, `ceil`, `modf`, `abs`, `min`/`max` with Lua's
    NaN behaviour, `sqrt`, `pow` and `^`, `math.log`, Lua `%`, `tonumber` (string and number
    inputs, `None` for non-numeric), `bit.*`, the 53-bit flag operations, `tostring` and the
    inventoried `string.format` conversions. Trig and `math.rad` are out: the numerics inventory
    at the pinned PoB commit has no call to them;
  - the L0 numerics runner over typed tuples. It scores each `fn` separately and reports a `fn`
    it has no implementation for as **unimplemented**, not as failed; it prints the scores of the
    M1-04 helper files too (design note §8.1);
  - `numerics-exceptions.toml` (empty, or with measured entries).
- **Acceptance:**
  - finite and zero cases are bit-exact, apart from approved exceptions that carry measured ULP
    bounds; result counts and `nil` results match;
  - the infinite and NaN classes match;
  - this holds on native **and** on wasm32;
  - the eval kind `l0-numerics` is added to the driver's `kinds.toml`, so the records join the
    protected inventory once this task is merged (design note §14.5). The helper `fn`s stay out of
    it: their eval kind is `l0-helpers` (M1-05);
  - the runner prints per-`fn` scores, helpers included, and reports unimplemented `fn`s as such;
  - the tolerance note (confirmation or amendment) is attached to ADR-0003 §4.

### M0-16 · `tc-build`: hardened codes and XML ∥ · **Done** (#5, #6, #8)

- **Deps:** impl M0-01. **Size:** M.
- **Scope:** `crates/build/src/{code,xml,limits}.rs` and a fuzz target:
  - base64url;
  - **streaming** inflate that enforces the output cap (16 MB) while inflating;
  - a 2 MB input cap;
  - an XML reader that accepts and keeps exactly what PoB2's reader (`runtime/lua/xml.lua`)
    does, so it never interprets DTDs or external entities;
  - caps on depth (64), elements (200,000), field size (64 KB), text size (1 MB) and tree memory
    (32 MB);
  - a typed `BuildError`. (Request-wide budget threading is M1-28.)
- **Acceptance:**
  - proptest round-trip;
  - a decompression bomb, a deep-nesting bomb, an entity bomb and oversized fields are each
    rejected **before** memory exceeds the cap (allocation-counting test), on native and on WASM;
  - malformed input never panics.
- **Note:** cargo-fuzz targets need nightly; they land with the nightly `fuzz` job (ADR-0005 §3);
  seeded never-panic proptests cover this until then.
- **Known divergence:** invalid UTF-8 in a kept attribute value or text node is rejected
  (`InvalidUtf8`), where PoB2 keeps the raw bytes. PoB2 always writes UTF-8, so real builds never
  contain it; invalid bytes in parts PoB2 discards are accepted.
- **Follow-ups** (not part of this task):
  - A committed XML differential eval kind (PoB `ParseXML` vs `tc_build::parse`) joins the
    crosscheck suite once M0-19 lands kinds.toml.

### M0-17 · Branch protection and project setup (maintainer) · **Done**

- **Deps:** impl M0-19, M0-21. **Size:** S.
- **Scope:**
  - **after** M0-19 and M0-21 are green: branch protection requiring `ci` and `crosscheck/gate`,
    with "require branches to be up to date";
  - labels;
  - GitHub Pages enabled;
  - a discussion opened with the PoB Community team.
- **Acceptance:** the settings match `docs/maintainers.md`.
- **Status:** Pages is enabled, and `ci` and `crosscheck/gate` (strict, up to date) are required on the `main` ruleset (2026-12-13). Labels and the PoB Community discussion remain.

### M0-18 · M0 reproducibility gate · **Done** (#134)

- **Deps:** impl M0-11; gate M0-12, M0-13, M0-14 (every M0 producer). **Size:** S.
- **Scope:** run `repro --runs 3` over **all** producers in `producers.toml` at once, container and
  host producers alike, in CI (nightly and on harness changes), and record the result in the M0 exit
  checklist.
- **Acceptance:** all M0 producers are byte-identical across 3 fresh containers and 2 checkout
  paths; the job fails if `producers.toml` lists a producer whose outputs are missing.
- **Note:** no nondeterminism was found. Each run copies the checkout to its own `run-<n>` path, so
  3 runs cover 3 checkout paths. A listed output that is missing, or a directory with no files,
  now fails the run.

### M0-19 · Gate bootstrap: positive corpus and `gate-selftest` probes · **Done** (#217–#224)

- **Deps:** impl M0-03, M0-08, M0-21. **Size:** M.
- **Scope:**
  - `tests/crosscheck/selftest/` (LOCKED): a **positive** synthetic corpus, and `tc eval --protocol 1`
    kind `selftest`, which answers it correctly. The positive corpus is the only protected inventory
    until real eval kinds land (design note §14.5), so the required gate passes on healthy PRs;
  - `.github/workflows/gate-selftest.yml` (BASE code; nightly, on gate changes on `main`, on demand)
    driving the real `plan`/`collect`/`evaluate` code over the negative probes of §14.4: 5-ULP
    candidate, malformed artefacts, stale head and base, and the comparator-swap PR head with a valid
    approval on its synthetic SHA so it reaches evaluation. Each probe's expected outcome is
    "rejected"; the job passes only if all are.
- **Acceptance:**
  - a healthy test PR gets `crosscheck/gate` = success;
  - `gate-selftest` is green, and turning any probe's expected outcome around makes it red;
  - the comparator-swap probe's report shows the BASE comparator hash.
- **What this proves:** that a comparator change reaches evaluation only through the guard and an
  approval, that `evaluate` judges only from a checkout at BASE, and that mixed-up, replayed, stale
  or malformed results are rejected. That the running build is BASE's own is held by the workflow
  lint. It is **not** tamper-proofing: the candidate is PR code and can still
  fabricate answers inside its sandbox. That residual limit is covered by mandatory code review
  (design note §14.6).

### M0-20 · Framed output stream · **Done** (#35, #36, #37, #38)

- **Deps:** impl M0-04. **Size:** S.
- **Scope:** `harness/lua/lib/emit.lua` (framed records to stdout) and the host reader in
  `xtask harness run`: byte caps per run and per file, path validation against the script's declared
  output prefixes, sha256 verification, files written by the host as the invoking user; stderr cap.
- **Acceptance:** an oversized file, an oversized run, a `../` path, an absolute path and a sha256
  mismatch are each rejected; a normal run reproduces the files exactly.

### M0-21 · Approvals bound to commits, CODEOWNERS · **Done** (#214, #215)

- **Deps:** impl M0-03, M0-08. **Size:** M.
- **Scope** (design note §14.3):
  - `.github/workflows/crosscheck-approve.yml` (`issue_comment`, BASE code): parses
    `/crosscheck approve inventory <sha>` and `/crosscheck approve regression <sha> <set-hash>`,
    checks `maintain`/`admin` permission and that `<sha>` is the current head, and sets the
    approval status on that SHA (base SHA and set hash in its description);
  - the guard and `evaluate` read approval statuses for the exact head SHA; a regression approval
    is valid only for the same regression-set hash;
  - `.github/CODEOWNERS` (one pattern per path, ADR-0005 §3);
  - `docs/maintainers.md`: bootstrap order, branch protection ("require branches to be up to date"),
    the approval commands, the second-maintainer switch.
- **Acceptance:** tests for an approval on an older SHA (rejected), by a non-maintainer (ignored), a
  new push (invalidates), a base update with an unchanged regression set (still valid) and with a
  changed set (invalid), and an inventory approval presented for a regression (rejected).

### M0-22 · Nightly fuzz job · **Done** (#138)

- **Deps:** impl M0-02, M0-16. **Size:** S.
- **Scope:**
  - a nightly `fuzz` workflow (ADR-0005 §3); the nightly toolchain is used only by that job;
  - cargo-fuzz targets for `tc-build` code and XML decoding, 10 minutes per target;
  - crashes are filed as issues.
- **Acceptance:** the job runs nightly for 10 minutes per target, and a planted panic in a target
  produces an issue.

**Parallelism:** after M0-01, four chains can run in parallel:

- M0-02 → M0-03 → M0-21 → M0-19 → M0-17 (gate);
- M0-04 → M0-20; M0-05 (gates M0-06); M0-06 → M0-07 → M0-08 → M0-09; M0-06 can start right after
  M0-01 (crosscheck);
- M0-20 → M0-11; M0-10 → M0-12 → M0-13; then M0-18 (harness);
- M0-14 → M0-15 (numerics).

M0-16 is independent.

---

## M1: Vertical slice "character basics"

**Goal.** The slice delivers four things:

- a typed domain model, explicit state stores and an explicit, reviewed schedule;
- ModDB with exact semantics, including cross-actor routing;
- the attribute, pool, resistance and base-defence stages, equal to PoB on the M1 slices, native
  and WASM;
- a themed page on GitHub Pages that calculates imported builds whose lines are covered by the
  bundled oracle parse table.

**Exit criteria:**

1. Every slice in `fixtures-inventory/slices/M1-*.toml` is 100% PASS in `oracle` mode, on native,
   and **every M1 slice fixture** is equal on native and WASM. A named smoke subset of 5 fixtures
   also runs on every web build.
2. The `SetupModDb` checkpoint instances are emitted and schedule-tested, and the setup-mods
   records PASS for all M1 fixtures, which verifies the setup state (design note 0003 §6).
3. L0 numerics and L0 helpers are at 100%; L0 ModDB is at 100% on the slice `L0-M1` (by record id;
   `globalLimit` and the M2-06 tags are excluded until M2).
4. The projection round-trips real oracle outputs, including a multi-entry `SkillDPS`, missing
   versus zero fields and nested tables.
5. Request-budget exhaustion tests pass in aggregate on native and WASM (M1-28).
6. The deployed Pages site calculates a custom-mod fixture from the deployed bundle and matches its
   golden. An unsupported line shows a diagnostic, and the UI states its limited import support.
7. The design system is merged, and its contrast check passes. M1 visual regression runs in
   **fallback mode**; the asset-mode gate turns on in M4.
8. `repro` passes for every producer in `producers.toml`.

### M1-01 · Data dump v0 (Lua) · **Done** (#40)

- **Deps:** impl M0-05, M0-20; gate M0-11. **Size:** M.
- **Scope:** `harness/lua/dump_data.lua` (registered in `producers.toml`): constants, enums, tree `0_5` nodes (stats, PoB-parsed
  mods, connections, geometry and PoB-computed x/y), classes and `highPrecisionMods`.
- **Acceptance:**
  - `repro` is stable;
  - the node count is 4,914;
  - every class is present.

### M1-02 · Domain model and `ModSource` trait ∥ · **Done** (#26–#32, #58–#60)

- **Deps:** impl M0-01, M0-06; gate M1-01. **Size:** M per PR; split as design note 0001 §7 records.
- **Scope:** `crates/core/src/model/{modifier,mod_name,tag,flags,source,value}.rs`,
  `crates/core/src/modsource.rs` and the `RequestBudget` seam (ADR-0001 §2 and §8; design note
  0001). Conversions to and from `tc_core::canon::CanonValue`; internal types never derive serde.
  Typed tag payloads for the 7 M1 kinds only; the other 20 decode as `Unknown` (`Deferred`).
- **Acceptance:**
  - every mod in the M1-01 dump converts to the internal model and back to canon byte-identically,
    with no `UnexpectedShape` fallback for a typed kind (`xtask model-roundtrip`);
  - `Unknown` tags (`UnrecognisedType`, `Deferred`, `UnexpectedShape`) round-trip byte-identically;
  - the flag constants equal the dump's `ModFlag` and `KeywordFlag` tables, both ways.

### M1-03 · Stat ids, `OutStat`, collections and projection codegen · **Done** (#141–#146)

- **Deps:** impl M1-02, M0-13; gate M1-16. **Size:** M.
- **Scope:**
  - `crates/core/stats/outputs.toml`: scalar families with PoB name templates, and **typed
    collections** (`SkillDPS` first) with element identity, ordering rule (PoB insertion order),
    optional fields and nested shapes;
  - `xtask codegen`, which generates `StatId`, `VarId`, `OutStat`, the collection types and the
    projection table (all `@generated`);
  - interning for runtime names;
  - resolve `OutputName` (tag stat names) to `OutStat` (design note 0001 §8, Q3).
  - **GetStat mirror.** `StageCtx::set_stat` mirrors each value into the `World`'s outputs under
    the family's name (design note 0002 §8). Replace that placeholder key with the typed stat's
    PoB name before any stage whose keys depend on a stat-reading tag, such as ManaRegen's
    `PerStat` on `Mana` (`CalcSetup.lua:984`).
- **Acceptance:**
  - every applicable key in the M1 slices is producible;
  - every collection and table prefix is declared `closed` or open;
  - **forward projection tests** against real oracle outputs: entries are built from the fixture's
    independently declared identities (`expect_collection`, not from the golden), projected, and
    compared with the golden path by path, index by index, including the identifying fields; the
    fixtures include a two-skill build (≥ 2 `SkillDPS` entries), an optional field that is
    missing in one entry and set in another (at the pin the optional fields are strings and
    `dps`/`count` are always set, so no field is missing in one entry and zero in another),
    empty `SkillDPS` and `OffHand` tables, and nested `MainHand` tables; a planted index swap is
    detected;
  - `codegen --check` exits clean.

### M1-04 · L0 helpers corpus and runner · **Done** (#74, #117)

- **Deps:** impl M0-14. **Size:** S.
- **Scope:** add the `Common.lua` helpers (`round`, `floor`, `roundSymmetric`, `floorSymmetric`,
  `floor_b`) to the numerics generator (hex form), plus the L0 runner wiring.
- **Acceptance:** the corpus is deterministic, and the runner prints the helper scores.

### M1-05 · `pob_math` helpers · **Done** (#117)

- **Deps:** impl M1-04, M0-15. **Size:** S.
- **Scope:** `crates/core/src/calc/pob_math/helpers.rs`.
- **Acceptance:** L0 helpers are at 100% on native and on WASM; eval kind `l0-helpers` added to
  `kinds.toml`.

### M1-06 · L0 ModDB state and operations corpus ∥ · **Done** (#51–#57)

- **Deps:** impl M0-05, M0-20; gate M0-11. **Size:** M.
- **Scope:**
  - `schema/l0-moddb.v1.json`, including **actors with named links** (`enemy`, `parent`, `minion`)
    and `actor_lookup` on queries (design note §8.2);
  - `gen_l0.lua`: named actors and links, parent DBs, ordered layers, full `QueryCfg`, mutations,
    and intermediate results; queries include `CalcVal`/`CalcMod`;
  - targeted fixtures: precedence, replace, parent lookup, limits, **cross-actor routing**
    (`ActorCondition` on `enemy` and `parent`, missing links, aliased links), `globalLimit` (tagged
    for M2), and adversarial FP sequences;
  - the slice `L0-M1` listing the M1 record ids; the `gen_l0` entry in `producers.toml`.
- **Acceptance:** at least 3,000 generated cases plus the targeted set; `repro --producer gen_l0`
  passes; every record is in `L0-M1` or tagged for M2. Owns example `moddb`.

### M1-07 · ModDb A: storage and untagged queries · **Done** (#78–#85)

- **Deps:** impl M1-02; gate M1-06. **Size:** M.
- **Scope:** `crates/moddb`: storage, parent chain, mutations and every query, untagged, with the
  traversal order documented in one place; the per-entry `converted` state that `ConvertMod` reads
  (PoB `ModDB.lua:92`, `:100`), written at the capture boundary. A numeral string mod value is
  coerced with `Numeral` semantics wherever PoB does arithmetic on it (design note 0001 §8).
- **Acceptance:**
  - the untagged records of `L0-M1` are at 100%;
  - the order-independence property test uses **bounded generators** (values `k/2^10`,
    `|k| ≤ 2^30`, at most 64 terms) so that every partial sum in every order is exact;
  - a criterion bench exists.

### M1-08 · ModDb B: tag evaluation (M1 tags) · **Done** (#95–#97)

- **Deps:** impl M1-07; gate M1-06. **Size:** M.
- **Scope:** Condition, ActorCondition, Multiplier (limit, limitTotal, div, base, actor),
  MultiplierThreshold, PerStat, PercentStat and StatThreshold, with actor routing through explicit
  links as PoB's `getActor` does. An unknown tag produces a diagnostic. A `Numeral` tag field or
  mod value is coerced with `Numeral` semantics wherever PoB does arithmetic on it (design note
  0001 §8).
- **Acceptance:** `L0-M1` is at 100% **except** the `CalcVal`/`CalcMod` records, which are gated in
  M1-09; this includes the cross-actor targeted fixtures.

### M1-09 · `Scaler` (core) and ModDB calc adapters (moddb) · **Done** (#135)

- **Deps:** impl M1-07, M1-05; gate M1-06. **Size:** S.
- **Scope:** pure `crates/core/src/calc/scaler.rs`, holding the order-sensitive rule (ADR-0001 §4)
  and taking ordered inputs; `crates/moddb/src/calc.rs` with the ModDB-backed `calc_val`/`calc_mod`
  adapters. `tc-core` gains no dependency.
- **Acceptance:** the L0 `CalcVal`/`CalcMod` records in `L0-M1` are at 100%, so all of `L0-M1`
  passes; eval kind `l0-moddb` added to `kinds.toml`; deps-check confirms `tc-core` depends on no
  `tc-` crate; a bench exists.

### M1-10 · Data pipeline v0 · **Done** (#103–#107)

- **Deps:** impl M1-01, M1-02. **Size:** M.
- **Scope:** `crates/datagen` and `crates/data`; `data/pob-0ed218c5/` with content-addressed file
  names and a manifest; `cargo xtask data regen`; the `data-drift` job.
- **Acceptance:**
  - loading from bytes takes under 200 ms natively;
  - counts equal the manifest;
  - datagen converts every mod through `tc_core` `Modifier` ⇄ `CanonValue` and fails on any byte
    difference (design note 0001 §6);
  - `data-drift` is green.

### M1-11 · Build model v0 ∥ · **Done** (#118–#119)

- **Deps:** impl M0-16; gate M1-16. **Size:** S.
- **Scope:** `crates/build/src/model.rs`. An unsupported tree version gives an error diagnostic.
- **Acceptance:** every M1 `build.xml` parses, with field assertions on 3 of them.

### M1-12 · L1/L2 generators v0 (Lua) · **Done** (#116)

- **Deps:** impl M0-10, M1-01; gate M1-16, M0-11. **Size:** S.
- **Scope:** `gen_l1.lua` (node stat lines of PoB's latest tree, which must equal the lock's `tree_version`, plus M1 fixture custom mods, with
  `special_pattern` and form) and `gen_l2.lua`.
- **Acceptance:** deterministic under `repro`.

### M1-13 · Oracle parse table bundle and `OracleModSource` · **Done** (#136–#137)

- **Deps:** impl M1-10, M1-12; gate M1-16. **Size:** M.
- **Scope:**
  - datagen emits `data/…/oracle/parse.<hash>.jsonl` (exact line → `ParseResult`, including
    `extra`);
  - `tc-data::OracleModSource`;
  - wiring in the `tc-cli` and `tc-crosscheck` roots (WASM in M1-23);
  - an unsupported line produces a diagnostic.
- **Acceptance:**
  - every M1 line resolves;
  - an unknown line gives a diagnostic;
  - deps-check passes.

### M1-14 · Engine core: state stores and explicit schedule · **Done** (#127–#133)

- **Deps:** impl M1-03, M1-07. **Size:** M.
- **Scope:** starts with a design note. `crates/engine/src/`:
  - state stores: `ModDb` per actor instance, conditions, multipliers, `SkillState`, `StatStore`;
    `ActorRef` with explicit `enemy`/`parent`/`minion` links;
  - the `Stage` trait (`id`, `writes`, `run`) with undeclared writes rejected in test builds;
  - `Schedule`: an ordered list of invocations with scoped ids
    `(stage, actor, skill, hand, pass, occurrence)` and explicit `PassBegin`/`PassEnd` steps;
  - `RequestBudget` in `tc-core`: `charge_iter` before input-dependent loops, `reserve_bytes` before
    allocation growth, and budgeted container wrappers; charged by schedule steps, ModDb
    evaluations, and loops inside setup and stages;
  - `CalcError` and diagnostics.
  
  No dependency-derived ordering and no dirty tracking (ADR-0001 §5, deferred to M6).
- **Acceptance:** unit tests with toy stages: the schedule runs in its written order, repeated
  passes produce distinct occurrences, an undeclared write fails, budget exhaustion returns
  `BudgetExceeded`, and actor links resolve aliases to the same instance; a determinism test.

### M1-15 · Projection runtime, checkpoint instances, checkpoint map · **Done** (#147–#149)

- **Deps:** impl M1-14, M0-13. **Size:** M.
- **Scope:**
  - `crates/engine/src/projection/` (generated table plus the runtime, including collections);
  - checkpoint instances emitted by the schedule;
  - `meta/checkpoint_map.toml` v1 for the M1 `call` capture points, each row marked `reliable` or
    `coupled` (attributes are `coupled` with the defence stages in M1: PoB exposes no reliable
    boundary between the two attribute evaluations);
  - the instance-matching test.
- **Acceptance:** projection snapshot tests; for every mapped row, every PoB instance on the M1
  validation fixtures has a matching engine instance with the same key. Owns example
  `checkpoint-map`.
- **Note (M0-13):** under trace.v1, `initEnv.exit` yields no instance on a fresh env, because no
  output exists before `calcs.perform` (design note §7.1); the env rebuilt between Full DPS
  rounds yields player and enemy instances (M3-17). Before a row maps `initEnv.exit` to
  `SetupModDb`, this task must either change the instance rule (for example, instances with a
  null output for the env actors) or add the v2 state capture of §7.4.
- **Decided (M1-17, design note 0003 Q5):** no row maps `initEnv.exit` until trace v2 captures
  state (M3-01, M3-23). M1 verifies the setup state by the setup-mods records.

### M1-16 · M1 fixtures and slices · **Done** (#99–#102)

- **Deps:** impl M0-10. **Size:** M.
- **Scope:**
  - at least 20 L4 fixtures: each class at levels 1, 50 and 90; flat, increased and more life;
    Str → life; Int → mana; resist nodes; max and chaos resist; flat and increased ES, armour and
    evasion; 5 real tree nodes; 3 custom-mod fixtures;
  - two projection-test fixtures (a two-skill build, and one with nested hand tables), each with
    hand-written `expect_collection` identities;
  - slices `M1-17`, `M1-18`, `M1-19`, `M1-20` and `M1-23`, with explicit present, exact and absent
    keys;
  - `meta/mechanics.toml` entries.
  
  A maintainer regenerates the goldens and traces.
- **Acceptance:** `repro` is stable, and the schemas validate.

### M1-17 · Setup stages: character, config defaults, tree, custom mods · **Done** (#150–#162)

- **Deps:** impl M1-14, M1-10, M1-11, M1-13; gate M1-16. **Size:** M.
- **Scope:** starts with a design note. Stages for the base character mods, class attributes,
  per-level life and mana, tree-node mods and custom mods through `ModSource`.
  - Behaviour reference: `CalcSetup.lua` `calcs.initModDB`, `initEnv` (about lines 975–995),
    `buildModListForNodeList`.
  - Resolving the build's class ids against the tree data is part of setup. The class for the
    active spec and for every entry of `Build::inactive_spec_classes` must exist in that spec's
    tree. Reject the build otherwise, because PoB aborts the whole load at
    `PassiveSpec.lua:700` (`SelectClass`). An active class or ascendancy id that does not
    resolve is rejected too, never defaulted. An inactive spec on a tree `0_1`–`0_4` that
    tc-data has no data for also rejects the build.
  - The oracle parse table answers only the exact lines PoB parsed (M1-13). The stages must
    prepare custom-mod lines as `ConfigTab` does (strip colour escapes as `StripEscapes` does,
    trim Lua's ASCII `%s` set: space, `\t`, `\n`, `\v`, `\f`, `\r`, and skip blank lines), replay
    `ProcessStats`' combination walk for tree stat lines, and turn an `Ok(None)` answer into a
    diagnostic, never into "no mods".
  - **Config defaults (design note 0003 Q1):** a `setup.config` stage adds the config tab's
    default player and enemy mods (enemy level 82 and so on) from a datagen snapshot of the
    default config. Any config option that differs from its default gets a diagnostic.
  - **Goldens (Q2):** the golden producer evaluates the build loaded from the committed
    `build.xml`, so the oracle and the engine see the same input. The affected goldens are
    regenerated.
  - **Tree node order (Q3):** `pob_math::lua_table` models LuaJIT 2.1's table order for integer
    keys, and `setup.tree` replays PoB's load path with it. An L0 corpus in `gen_numerics` checks
    it at 100% on native and wasm32.
- **Acceptance:** slice `M1-17` is 100%: the setup-mods records compare both actors' ModDBs
  byte for byte, order included (crosscheck.md §9.5). The `SetupModDb` checkpoints are emitted
  and schedule-tested (Q5).

### M1-18 · Attribute stage · **Done** (#163–#164)

- **Deps:** impl M1-17, M1-09; gate M1-16. **Size:** M.
- **Scope:** the attribute stage, including PoB's double evaluation as an explicit repeated pass,
  and the attribute-derived conditions and mods.
  - Behaviour reference: `CalcPerform.lua` `calculateAttributes`, `doActorAttribsConditions`
    (lines 233–530).
- **Acceptance:** slice `M1-18` is 100%. Attribution for attribute keys is by candidate stages (the
  `coupled` row), not by an intermediate checkpoint.
- **Note:** attribute-derived tags read stats through `GetStat`, so M1-03's typed GetStat mirror
  must land first (design note 0002 §8).

### M1-19 · Pool stage: life, mana, spirit ∥ · **Done** (#166–#170)

- **Deps:** impl M1-18; gate M1-16. **Size:** S.
- **Scope:** a pool stage built on the shared pool block (reusable later for minions).
  - Behaviour reference: `CalcDefence.lua` `calcs.doActorLifeManaSpirit`, and the no-reservation
    path of `doActorLifeManaSpiritReservation`.
- **Acceptance:** slice `M1-19` is 100%.

### M1-20 · Resistance and base-defence stages ∥ · **Done** (#171–#173)

- **Deps:** impl M1-18; gate M1-16. **Size:** M.
- **Scope:** resistance and base-defence stages, using `Scaler`.
  - Behaviour reference: the resistance and defence sections of `CalcDefence.lua` `calcs.defence`.
- **Acceptance:** slice `M1-20` is 100%, and the `AfterDefence` instances match for the M1 keys.

### M1-21 · Crosscheck gate on the real engine · **Done** (#227–#232)

- **Deps:** impl M0-19, M0-09, M1-15. **Size:** M.
- **Scope:**
  - `tc eval --protocol 1` request kinds for `l4-oracle` (setup mods and outputs), with the data
    directory chosen per request so the driver can pass BASE or PR data;
  - eval kind `l4-oracle` added to `kinds.toml`; `plan` selection over the real inventory for both
    named runs;
  - the nightly scoreboard append by the BASE-code job.
- **Acceptance:**
  - a test PR that flips a PASS to FAIL is rejected;
  - a test PR whose engine tries to read golden files at build or run time gets no benefit, because
    they were deleted before the build;
  - a test PR adding a fixture with an inventory approval on its head SHA shows it under inventory
    changes, and its committed baseline must match the `proposed` run.

### M1-22 · `tc-cli` · **Done** (#236, #237)

- **Deps:** impl M1-21. **Size:** S.
- **Scope:** `tc calc <xml|code|fixture-id>` and `tc diff <fixture-id>`, which shows the first
  diverging reliable checkpoint instance or the candidate stages, and the behaviour references.
- **Acceptance:** an insta snapshot test.

### M1-23 · `tc-wasm` · **Done** (#174–#177)

- **Deps:** impl M1-19, M1-20, M1-13; gate M1-16. **Size:** M.
- **Scope:** `crates/wasm`, with an `OracleModSource` root, a panic hook, error mapping
  (`BuildError`, `CalcError`) and a size budget.
- **Acceptance:**
  - **every M1 slice fixture** gives the same result on native and WASM (wasm-bindgen-test);
  - the smoke subset `M1-23-smoke` is named;
  - gzip size is under 3 MB;
  - the bounded-resource tests pass in WASM.

### M1-24 · Design system and screen specs ∥ · **Done** (#187)

- **Deps:** none (may start during M0). **Size:** M.
- **Scope:** `docs/design/ui/` (largely delivered):
  - tokens, type (Cinzel, Source Sans 3 and Source Code Pro as Adobe's unmodified files, Cormorant
    Garamond), Lucide icons, components;
  - `tree-style.md`, asset mode primary, procedural fallback second;
  - dark theme only, with Windows `forced-colors` support;
  - screen specs, including the Import screen's limited-import notice and About (GGG credit,
    disclaimer, support link);
  - **the contrast check**, `docs/design/ui/scripts/contrast.mjs`, which is part of this task.
- **Acceptance:** maintainer sign-off, and `node docs/design/ui/scripts/contrast.mjs` passes
  (319/319 pairs at the time of writing).

### M1-25 · Web scaffold, tokens, engine client · **Done** (#181–#182)

- **Deps:** impl M1-23, M1-24. **Size:** M.
- **Scope:** `apps/web`, following `docs/standards/typescript.md`:
  - Vite, React 19, TypeScript `strict`, pnpm;
  - tokens build, and `pnpm tokens:contrast` wired to the existing contrast script;
  - the engine client in a Worker (Comlink; typed error mapping; respawn);
  - base-path-aware data URLs.
- **Acceptance:** Vitest covers the engine client (calc, error, timeout and respawn paths), and
  `pnpm -r typecheck lint test` is green.

### M1-26 · Import page and stats sidebar (slice) · **Done** (#183–#186, #188, #216)

- **Deps:** impl M1-25. **Size:** M.
- **Scope:**
  - Import (code or XML);
  - the stats sidebar (M1 keys, `displayStats` formats);
  - diagnostics;
  - a **visible "limited import support" notice** (M1 supports builds whose lines are in the
    bundled oracle table);
  - the About page.
- **Acceptance:**
  - Playwright e2e on `M1-23-smoke` matches the goldens;
  - screenshots in **fallback** mode (the asset-mode gate starts in M4-03);
  - axe, and a `forced-colors` emulation pass.

### M1-27 · Pages deploy and deployed-site smoke test · **Done** (#239, #240)

- **Deps:** impl M1-26, M0-17. **Size:** S.
- **Scope:** a deploy workflow from `main` to GitHub Pages (base path, content-addressed data), and
  a post-deploy Playwright smoke test against the live URL.
- **Acceptance:** on the deployed site, a custom-mod fixture code calculates and matches its golden,
  and an unsupported line shows a diagnostic.
- **Status:** live at https://nithinbharathwaj.github.io/theory-craft/; the first smoke run was flaky and now waits for engine readiness before importing.

### M1-28 · Request budget threading and aggregate exhaustion tests · **Done** (#178–#180)

- **Deps:** impl M1-23, M1-13, M0-16. **Size:** M.
- **Scope:** thread the one `RequestBudget` through import (`tc-build` inflate and XML counters),
  `OracleModSource` lookups, setup, the schedule, stage-internal loops and projection (collection
  entries, output paths), charging before loops and reserving before growth; map exhaustion to typed
  errors at the WASM boundary.
- **Acceptance:** on native **and** WASM:
  - **work:** a request made of many individually valid inputs (for example 10,000 custom-mod
    lines, or a build with every node allocated and many items) exhausts the shared budget and
    returns `BudgetExceeded { stage, counter }` before the work happens;
  - **memory:** under a counting allocator, peak allocation for the same requests stays below the
    memory limit plus a fixed overhead, and exhaustion is reported before the growth;
  - each counter has a test that it is charged;
  - normal M1 fixtures use less than 10% of the default budget.

### M1-29 · UI refresh 2.1 ("Ember glass") and the new-build flow · **Done** (#189–#206, #209)

- **Deps:** impl M1-26, M1-24 (sign-off on the prototype). **Size:** L.
- **Scope:** [delivery-2.1.md](design/ui/delivery-2.1.md), 16 tasks:
  - tokens 2.1 with motion and transparency switches, the aurora backdrop and glass surfaces;
  - primitives (Button, Chip, Banner, Skeleton, Toast), pointer effects and CountUp;
  - the class art build step (`cargo xtask class-art`), the hash-locked art fetch and
    ClassMedallion, with no game art committed;
  - the web contract test against the `tc-wasm` samples;
  - the Start screen and the three-step new-build flow, with class data from the committed
    engine data;
  - the stats sidebar, Import and the command palette in 2.1;
  - the build overview and the effects acceptance pass.
- **Acceptance:** each task's tests and acceptance in delivery-2.1.md; e2e with axe on every
  screen, with and without class art; a forced-colours pass.
- **Status:** all 16 tasks merged, plus editing a new build's character.

### M1-30 · Per-ascendancy level 1 fixtures · **Done** (#233)

- **Deps:** impl M0-10, M1-16; the fixtures inventory (M0-08). **Size:** S.
- **Scope:** 23 fixtures `empty-<class>-<ascendancy>-l1` captured from PoB, written like
  `empty-witch-l1.toml` with `ascendancy` set, and the inventory approval they need.
- **Why:** only one fixture (`tree-orphan-notable-warrior-l50`) has an ascendancy, so ascendancy
  resolution in setup is barely tested. The new-build e2e test compares against `empty-<class>-l1`
  and so assumes ascendancy start nodes carry no stats; these fixtures check that.
- **Result:** each of the 23 fixtures has exactly the output and setup mods of its
  `empty-<class>-l1` in PoB, so ascendancy start nodes carry no stats. Lich and Abyssal Lich share
  start node 23710 but are separate ascendancies.

### M1-31 · Tree variant nodes · **Done** (#247–#253)

- **Deps:** impl M1-17 and the `868135ae` pin (passive tree `1_0`); gate M1-21. **Size:** M, in
  five branches (design note 0006 §9).
- **Scope:** starts with design note 0006. Tree `1_0`'s 15 multiple-choice variant nodes and the 16
  nodes that require one of their variants, which the pin reports as
  `Unsupported { mechanic: "tree.variant" }`.
  - Behaviour reference: `PassiveSpec.lua` `Load` (`VariantOverride`), `SwitchVariantNode`,
    `RestoreVariantsFromAllocations`, `IsNodeVariantVisible` and the start of
    `BuildAllDependsAndPaths`.
  - Data: variant options are dumped, parsed into the oracle table and read as
    `NodeOptions::Variants`; `Node::variant_requirement`.
  - Build model: `PassiveSpec::variant_overrides` holds each saved `VariantOverride`.
  - Resolve: overrides, inference from allocated requirement nodes (a conflict chooses nothing),
    the chosen option's stats sourced with the node id, and the deallocation of unmet
    requirement nodes before each pass's notable count and prune. `tree.variant` is removed;
    `AlternateClassStart` (Path Seeker) records `tree.alternate_class_start`.
  - Fixtures: `fixture-l4.v1` gains the optional `tree.variants`; the variant fixtures of note 0006
    §7 and `empty-duelist-l50`.
- **Acceptance:** slice `M1-31` is 100% on its setup-mods records, and no other L4 record regresses.
- **Status:** done: the design note (#247), build model (#248), fixture field (#249), data (#251),
  resolve (#252) and the six fixtures with slice `M1-31` (#253). The slice is 100% against PoB.

**Parallelism:**

- M1-24 starts early.
- First wave: M1-01, M1-04, M1-06, M1-11 and M1-16.
- The model and DB chain (M1-02 → M1-07 → M1-08, M1-09) runs alongside the data chain
  (M1-10 → M1-12 → M1-13).
- M1-19 and M1-20 can run in parallel.
- M1-28 follows M1-23.

---

## M2: Parser, items, gear, live mode

**Goal.** Deliver the Rust parser (rule engine plus handler groups on combinators), verified cold at
L1, including the synthetic cases. Also: items at L3, gear in setup and defence, the remaining ModDB
tags, and live mode.

**Exit criteria:**

1. L1 parser mode (cold, no fallback) is at least **93%** overall. Each handler group's slice is at
   least 90%, and the synthetic cases are at least 95%.
2. L3 is at least 90% for uniques in parser mode, and 100% in oracle mode.
3. L0 ModDB (all records, including `globalLimit`) and L0 luapat are at 100%. Parser budget tests
   pass in aggregate on native and WASM.
4. Slice `M2-31` (gear defence keys) is 100% in **both** `oracle` and `parser` modes.
5. Nightly live mode reproduces every golden and files the drift report through the trusted job.

| ID | Title | Deps (impl / gate) | Scope | Acceptance | Size |
|---|---|---|---|---|---|
| M2-01 | `tc-luapat` with budgets · **Done** (#261–#263) | M0-01 / M2-02 | Lua 5.1 matcher behind `PatternMatcher`; depth limit 200 ("too complex", as LuaJIT); steps charged to the request budget; typed `PatError` | L0 luapat 100%; depth and step-charge tests on native and WASM; 10-minute fuzz | M |
| M2-02 | L0 luapat corpus (Lua) · **Done** (#261–#263) | M0-05 / — | Patterns from the ModParser upvalues (read from PoB directly) × the line corpus; error cases | Deterministic | S |
| M2-03 | L1 generator v1 (Lua) · **Done** (#281) | M1-12 / — | **Reads PoB directly in the harness**: ModCache, uniques and rares DBs, `data.itemMods` `tradeHashes` at 0.5, gem lines. Does not depend on M2-26. Records `tie_results` for full ties and `uncached` for cache-differing lines, and checks the parser tables are unchanged after each line (crosscheck §8.3, §8.4; design note 0007) | At least 10,000 lines; deterministic | M |
| M2-04 | L1 synthetic and tie cases (Lua) · **Done** (#302, #303, #357) | M2-03 / — | Uses PoB's own `scan` upvalue to enumerate candidates: ambiguous, retry orders 1 and 2, unmatched suffix, no match, ties on index, end and pattern length; corpus **asserted disjoint from the `ModCache.lua` keys**; `tie_full` lines handled by the tie rule (crosscheck §8.4) | Every case class has at least 50 lines, except `tie_full`: at least 50 when the equal-length overlap search (crosscheck §8.4) finds a full overlap, otherwise exactly 0 (0 at `868135ae`); at least 5 distinct signatures per case; all asserted by the generator, so `repro` enforces them; disjointness test; every `tie_full` line carries `tie_results` computed from its full candidate set; `repro` stable | M |
| M2-05 | Parser table dump and data types · **Done** (#275–#280, #285, #304) | M1-10, M2-26 / — | `dump_parser.lua` (upvalues of `parseMod`): `patterns.jsonl` (`{list, pattern, value}`, function keys `parser:<list>/<escaped pattern>[/<path>]`), function records with upvalues, `lastlinedefined` and source digest, `locals.json`, the `data.*` fields handlers read; datagen files and `tc_data::parser` types, all locals typed (design note 0007 §3) | Counts equal Lua's (`specialModList` 2,721 at 868135ae); every `data.*` field read is dumped, mapped to a data file or listed as ignored | M |
| M2-06 | ModDb C: remaining tags · **Done** (#267–#269) | M1-08, M2-35 / M1-06 (extended) | SkillType, SkillName, SkillId, SkillPart, SlotName, SocketedIn, ItemCondition, GemTag, MonsterTag, DistanceRamp, Limit, BaseFlag, ModFlagOr, KeywordFlagAnd, `globalLimit` interactions; extend the L0 generator | **All** L0 ModDB records (not only `L0-M1`) at 100% | M |
| M2-07 | Parser rule engine and driver · **Done** (#266, #274, #282, #305–#307, #309; new repo #18, #31, #73, #74) | M2-01, M2-05, M1-28 / M2-03, M2-04 | Design note. Declarative rules from the tables; `scan` selection rules; order-1/order-2 retry; **cold path** (no oracle-seeded cache); cache tested separately; `RustModParser` charging lines and scan steps before the work and reserving before growth; parser-mode wiring in the roots | Static-rule L1 lines pass; synthetic no-match cases and ties among static entries pass (retry and form-dependent synthetic cases are measured from M2-09 on and meet their target in M2-25; retry and ties are unit-tested on hand tables); cache-equivalence property; fallback-compiled-out self-test (an oracle-only line FAILs); aggregate work and peak-memory budget tests with thousands of valid lines on native and WASM; line coverage of at least 90% for the driver and `scan` | M |
| M2-08 | Handler framework and combinators · **Done** (#312–#314, #316, #317, #319; new repo #75, #131) | M2-07 / M2-03 | Design note. `SpecialHandler` registry grouped by domain; binding to PoB pattern keys; combinator library (`per`, `while_`, `convert`, `gain_as`, `flag`, `extra_skill`, …); a test listing unbound function keys | Combinator unit tests; registry coverage report | M |
| M2-09 | Forms A · **Done** (#308, #310, #311; slice score not yet recorded) | M2-07 / M2-03 | INC, RED, MORE, LESS, BASE, FLAG, OVERRIDE, CHANCE; preFlag, skill name, modTag ×2, name, modFlag | Slice `M2-09` (L1 lines by form) ≥ 95% | M |
| M2-10 | Forms B · **Done** (#315, #320, #358; slice score not yet recorded) | M2-09 / M2-03 | DMG*, REGEN/DEGEN*, PEN, COST, GAIN/LOSE, GRANTS/REMOVES, DOUBLED, IMMUNE, suffixes, function-valued modTag and preFlag | Slice `M2-10` ≥ 95% | M |
| M2-11 … M2-23 | Handler groups (13), ∥ · **Partly done** (bindings for the specials the L1 corpus reaches, #359–#362, #365, #372, #373, #375–#380, #382; M2-11 explosions and keystones, new repo #134; group slice scores not yet recorded) | M2-08 / M2-03, M2-04 | One domain group per task, built on combinators. The behaviour reference is the PoB section (table below) | The group's slice (L1 by `special_pattern`) ≥ 90%; gaps listed | M each |
| M2-24 | Parser closure wave A · **Partly done** (#318, #363, #364, #366–#371, #374; the 92% target is not yet recorded) | M2-11…M2-23 / M2-03 | Residual L1 failures ranked by `todo.jsonl`, across groups; prefer combinator generalisation | L1 parser mode overall ≥ 92% | M |
| M2-25 | Parser closure wave B | M2-24 / M2-04 | Generalisation fixes driven by synthetic-case failures | L1 ≥ 93%; synthetic ≥ 95% | M |
| M2-26 | Data dump v1 · **Done** (#259, #260) | M1-10 / — | Bases, uniques, rares, item mods, runes, gems, skills, SkillStatMap; `$fn` keys | Deterministic; manifest counts | M |
| M2-27 | L3 generator (Lua) · **Done** (#286) | M2-26 / — | Uniques and rares DBs plus fixture items, every variant | Deterministic | S |
| M2-28 | Item parser A · **Done** (#287–#292, #296–#301) | M2-26 / M2-27 | `tc-item`: text → `Item` (header, rarity, base, quality, sockets, runes, variants, prefixes, ranges); untrusted-input limits | L3 parsed fields ≥ 95%; fuzz | M |
| M2-29 | Item parser B · **Done** (#383–#402; oracle mode; the parser-mode L3 score is not yet recorded) | M2-28 / M2-27 (+ M2-07 for parser mode) | Ranges, local mods, armour and weapon data; mod lines through `&dyn ModSource`; typed `Global` tag payload | L3 100% oracle mode, ≥ 90% parser mode | M |
| M2-30 | Setup stage: gear · **Done** (new repo #82, #84–#87) | M2-29, M1-17 / M2-32 | Design note. Slot assignment, item mods, item spirit; `Modifier` gains the optional `source_slot`/`source_slot_num` (read by PoB, `CalcSetup.lua:1519`, `:2191`); typed `DisablesItem`, `InSlot` and `SlotNumber` tag payloads | Slice `M2-30` (setup records) 100% | M |
| M2-31 | Gear-dependent defence stages · **In progress** (new repo #147, #176) | M2-30 / M2-32 | Armour, evasion, ES, ward from gear; block and spell block; reuses `Scaler` | Slice `M2-31` 100%. **Key list:** `/Armour`, `/Evasion`, `/EnergyShield`, `/Ward`, `/BlockChance`, `/SpellBlockChance`, `/BlockChanceMax`, `/SpellBlockChanceMax`, plus any further keys listed in `slices/M2-31.toml`. **Excluded:** damage-taken conversion, mitigation and EHP (M5) | M |
| M2-32 | Gear fixtures and slices · **In progress** | M0-10 / — | At least 30 L4 fixtures, including attributed ports from `TestDefence`, `TestItemMods` and `TestItemParse`; slices `M2-30`, `M2-31`, `M2-09`, `M2-10` and the group slices. **Status:** 34 fixtures (13 written here, 21 ports) with the goldens' requirement sources as identities (crosscheck §5.1); slices `M2-30` and `M2-31` list them in `parser` mode only, and their task adds `oracle` when the engine reads items. `M2-09`, `M2-10` and the group slices list L1 record ids, so they wait for the L1 corpus of M2-03 | `repro` stable | M |
| M2-33 | Live mode v1 · **Done** (#283–#284) | M1-21 / — | `oracle.lua` server (with `request_id`) on the live argv (`-i`); Rust client (restart, timeout, size limits); credential-free nightly job (`permissions: {}`); BASE-code reporting job that validates run identity and artefacts | Verifies all goldens; a container kill is recovered; drift issue filed by the reporting job only; owns example `oracle-requests` | M |
| M2-34 | Passive node stage | M2-07 / M1-12 | Node stat combination (behaviour reference `PassiveTree.lua` `ProcessStats`, lines 467–546) | L2 parser mode ≥ 95% | M |
| M2-35 | Typed payloads for the 14 `EvalMod` tag kinds of M2-06 · **Done** (#255–#257) | M1-02 / M1-01 | SkillType, SkillName, SkillId, SkillPart, SlotName, SocketedIn, ItemCondition, GemTag, MonsterTag, DistanceRamp, Limit, BaseFlag, ModFlagOr, KeywordFlagAnd: payloads under design note 0001's rules (exact or fall back); hand-corpus lines move from `Deferred` to typed | `xtask model-roundtrip` on the dump shows no `UnexpectedShape` fallback for these kinds; unit and property tests as in note 0001 §6 | M |

**Handler groups.** Domains, with their PoB behaviour reference. The `specialModList` line numbers
are at the pin and are informative; the authority is `meta/parser_sections.toml`.

| ID | Domain | PoB sections |
|---|---|---|
| M2-11 | Explosions, keystones | 2283–2655 |
| M2-12 | Masteries, exerted, empowered, ancestral, leech | 2656–2777 |
| M2-13 | Ascendancies I | 2778–3061 |
| M2-14 | Ascendancies II | 3062–3379 |
| M2-15 | Ascendancies III | 3380–3463 |
| M2-16 | Item-local and skill or gem modifiers | 3464–3609 |
| M2-17 | Extra skills and supports, conversion, crit | 3610–3794 |
| M2-18 | Generic and elemental ailments | 3795–4072 |
| M2-19 | Bleed, impale, poison, suppression, deflection | 4073–4223 |
| M2-20 | Buffs and debuffs | 4224–4648 |
| M2-21 | Traps, mines, hazards, totems, minions | 4649–4871 |
| M2-22 | Projectiles, strikes, leech and gain-on-hit, defences | 4872–5399 |
| M2-23 | Remaining (knockback, culling, …) | 5400–6328 |

**M2-28 follow-ups** (L3 divergences of `tc_item::parse`, not part of M2-28; at 868135ae the
`parsed` fields matched 99.96%, the line fields 94.96% and all fields 97.37%; since M2-29 every
field matches, held by the ratchet in
`tests/crosscheck/acceptance/l3-items.toml`):

- **Line order**, **combined lines** and **range of unparsed lines**: done in M2-29.
- **Affix lookup of advanced copy headers**: done in M2-29, with crafted affix ids resolved by
  affix name. When several affixes fit a line equally well, or share a crafted affix's name, PoB
  takes the first in its hash order, which cannot be reproduced. `tc-item` takes the first by id
  and reports `ItemDiagnostic::AffixTie`. No L3 record has one.
- **Gapped tags** (Doomfletch's "gain … as extra damage of each element", slot 1 empty): done in
  M2-29. The unique records all match (design note 0001 §3).
- **Rune rebuild**: done in M2-29. When every named rune is known, the rune lines are rebuilt
  from the rune data (`UpdateRunes`), with the item's augment types and the lines of one stat
  combined.
- **Rune inference**: done in M2-29. The runes of pasted `(rune)` lines are found from the rune
  data (`findRuneCombination`), matched at the effect the item gives them, and the lines
  rebuilt. PoB orders runes of equal values by hash; `tc-item` takes them by name and reports
  `ItemDiagnostic::RuneTie` where the order shows. No L3 record has one.
- **Renamed bases**: done in M2-29. The data dump lists each base's pre-1.0 names
  (`data.renamedBases`, such as `Slayer Armour` for `Overclad Armour`) as `renamedFrom`, and an
  old name finds the bases of the new one.
- **Weapon-stat tie-break**: done in M2-29. Among same-named weapon bases that tie, a pasted
  item's reported weapon stats are compared with a copy read on each base, local mods applied.
- **Rune effects in local data**: done in M2-29. Each rune line holds its effect modifier
  (`ApplySocketedRuneDisplayScalars`), and its mods count once more at that scale
  (`ScaleAddMod`) in the weapon and armour data; bonded lines' mods are not the item's own. When
  a soul core has lines for several of the types the item's soul cores also count as, PoB
  gathers them in hash order; `tc-item` reports `ItemDiagnostic::SoulCoreOrder` where the order
  changes the lines.
- **Recraft.** Serialized affixes trimmed by a lowered affix limit make PoB rebuild the item's
  explicit lines (`Craft`); this needs the affixes' mods.
- **L3 check in CI.** `cargo xtask crosscheck run --kind l3-items` needs `gen_l3`'s corpus from
  the harness, so no workflow runs it yet; add it to the nightly live crosscheck workflow once
  that lands (PR #284), after `harness run gen_l3 L4 L3/paste.jsonl`.
- **Not implemented:** rarity words other than normal, magic, rare, unique and relic.

**Open follow-ups**

- Some docs still mention `Bound::Unanswered` and `OracleOrigin` in stale ways.
- Consider having `gen_l3.lua` write `origin`, so `OracleModSource::from_item_records` can go.
- `crates/modparser/src/assemble.rs` reserves twice.

---

## M3: Offence slice

**Goal.** Hit-based DPS for one self-cast spell and one weapon attack with one support. Each block
is first verified against injected PoB state at validated capture points, or as a coupled block
where PoB has no reliable boundary, then end to end. Multi-skill FullDPS is not claimed in M3.

**Exit criteria:**

1. Each offence slice (`M3-09` to `M3-15`) is 100% in `injected` mode, at the entry and exit capture
   points it declares, or as part of the coupled block its design note names.
2. Slice `M3-16` (end to end, at least 40 fixtures) is 100% in both `oracle` and `parser` modes.
3. 10 L5 builds are tracked. The headline score is reported, not gated.
4. Nightly L6 runs at least 200 variants, with signature-preserving minimisation.
5. Every line capture point used by an M3 slice is validated on the pass-validation fixtures
   (two-skill FullDPS, dual wield, player/minion/enemy).
6. The strict all-examples gate (M3-22) passes.

| ID | Title | Deps (impl / gate) | Scope | Acceptance | Size |
|---|---|---|---|---|---|
| M3-01 | Line capture points (Lua) · **Done** (#333, #334; new repo #36–#38) | M0-13, M0-11 / M3-17 | `line` capture points in `capture_points.toml`: `debug.sethook` at pinned `file:line`, source fingerprint, named locals via `debug.getlocal` (missing local is an error), instance keys with hand and occurrence; `--check` disables a point on fingerprint mismatch; note (M1-17, design note 0003 Q5): `initEnv.exit` gets no checkpoint-map row until trace v2 (M3-23) captures state; its trace.v1 instances exist only between Full DPS rounds (crosscheck.md §7.1) | On the pass-validation fixtures, every offence point produces **exactly the pinned** instance keys from `fixtures-inventory/instances/` (main and off hand, both skills, minion and enemy); fingerprint-mismatch test; traced output equals untraced | M |
| M3-02 | Injected `StageCtx` testkit · **Done** (#344–#346) | M3-23, M1-14 / M3-17 | `tc_engine::testkit::ctx_from_checkpoint`; `injected` crosscheck mode with entry and exit points per slice | Round-trip test on 3 fixtures: injected state re-projected equals the entry capture; a slice whose entry or exit point lacks an instance is rejected; eval kind `injected` added to `kinds.toml` | M |
| M3-03 | Skill data types and embedded-function registry · **Partly done** (#325–#331; the `GemIds` dump diff is open, below) | M2-26 / — | `tc-data` skills, gems and stat maps (stat-map templates as their own type with an optional value, never a nil-valued `Modifier`); registry keyed by `$fn`; `tc_moddb::GemIds` built from the gem data as `calcLib.getGameIdFromGemName(name, true)` resolves names (behaviour reference: `Data.lua` `setupGem`, `CalcTools.lua`) | Every `$fn` is implemented or listed in `known-unported.toml`; the built `GemIds` diffed against a PoB dump of `getGameIdFromGemName(name, true)` for every `data.gemForBaseName` key, including Vaal and collision names, shows no difference | M |
| M3-04 | Setup: skill groups and gem resolution · **Done** (#348–#356) | M3-03, M1-17 / M3-24 | Design note. Skill-setup stages (behaviour reference: `CalcSetup.lua` skill section, `getGemModList`, `processGrantedEffect`) | Slice `M3-04` setup records 100% | M |
| M3-05 | Setup: supports · **Done** (new repo #1–#5) | M3-04 / M3-24 | Support application (behaviour reference: `applyGemMods`, `addBestSupport`) | Slice `M3-05` 100% | M |
| M3-06 | Active skill A · **Done** (new repo #6–#11) | M3-04 / M3-24 | Typed `Skill` construction, weapon flags, skill cfg (behaviour reference: `CalcActiveSkill.lua` `createActiveSkill`, `getWeaponFlags`) | Skill identity and flags equal `main_skill` and trace v2 state | M |
| M3-07 | Active skill B · **Done** (new repo #42, #53, #54) | M3-06 / M3-24 | Skill mod list and stat-map application (behaviour reference: `buildActiveSkillModList`) | Skill-modList layers equal trace v2 | M |
| M3-08 | Offence family framework · **Done** (new repo #13–#16, #21, #48, #56, #58, #59) | M1-14, M1-09 / M3-01, M3-17 | Design note. Offence schedule entries; `DamageTypeMap`; `ConversionMatrix` taking **ordered** inputs (conversion, gain-as, accumulation and rounding order as traced); the hand-pass construct with **entry state and reset/restore rules derived from the pass-validation traces**; the list of coupled blocks (which offence computations stay in one block) | Unit tests for the blocks with intermediate totals at PoB's rounding points; a test that the hand-pass entry state equals the captured entry state on the dual-wield fixture | M |
| M3-09 | Offence: skill data, area, duration, cooldown ∥ · **Done** (new repo #22, #67, #96; 15 blocked runs listed in `offence_skill_data.rs`: minion data, skill mod conversion, a Barrage tag) | M3-08 / M3-02, M3-24 | Stages (behaviour reference: the matching sections of `calcs.offence` and `calcSkillDuration`/`calcSkillCooldown`) | Slice `M3-09` 100% injected | M |
| M3-10 | Offence: costs ∥ · **In progress** (block and stage, new repo #23, #52) | M3-08 / M3-02, M3-24 | Stage ("Calculate costs") | Slice `M3-10` 100% injected | M |
| M3-11 | Offence: conversion ∥ · **Done** (new repo #20, #50; coupled with M3-12, note 0010) | M3-08 / M3-02, M3-24 | Conversion block on `ConversionMatrix` (behaviour reference: `processDamageConversion`, `calcConvertedDamage`, `calcGainedDamage`). If the design note finds no reliable boundary between conversion and hit damage, this task delivers the block's unit tests and M3-12 owns the coupled slice | Slice `M3-11` 100% injected, or unit tests plus the coupled-block declaration | M |
| M3-12 | Offence: hit damage · **In progress** (new repo #115, #119–#122) | M3-11 / M3-02, M3-24 | Hit-damage block (behaviour reference: `calcDamage`, damage passes), coupled with conversion where required | Slice `M3-12` 100% injected (as a coupled block where declared) | M |
| M3-13 | Offence: crit ∥ · **Done** (new repo #19, #92, #103) | M3-08 / M3-02, M3-24 | Stage | Slice `M3-13` 100% injected | S |
| M3-14 | Offence: speed and hit chance ∥ · **In progress** (blocks, stages and pass list, new repo #17, #95, #106, #110–#113) | M3-08 / M3-02, M3-24 | Stage (behaviour reference: speed sections, `calcs.hitChance`) | Slice `M3-14` 100% injected | M |
| M3-15 | Offence: DPS combine · **In progress** (new repo #114, #116–#118, #123–#125) | M3-12, M3-13, M3-14 / M3-02, M3-24 | Stage: average hit and damage, dual-wield combination, total DPS, the single-skill `SkillDPS` entry | Slice `M3-15` 100% injected, including required-absent keys | M |
| M3-16 | Offence integration (end to end) · **In progress** (new repo #99, #100, #108, #126, #127) | M3-05, M3-07, M3-09…M3-15, M2-30 / M3-24 | Design note 0015. `CalcEnv` from the build config; the schedule built at the `initEnv` boundary (pass list from the main skill's flags); the single-skill `SkillDPS` entry and Full DPS totals (`Calcs.lua` `calcFullDPS`, `mergeFullDPSPass`) and the `Spec:*` totals; offence reads of unmodelled perform variables diagnosed; checkpoint-map rows | Slices `M3-16` (at least 40 fixtures), `M3-16-full-dps` and `M3-16-skill-dps` 100% in `oracle` and `parser` modes, with no `Unsupported` on their fixtures | M |
| M3-17 | Offence fixtures (raw) · **Done** | M0-10 / M0-12 | At least 40 fixtures with goldens and v1 traces, including ports from `TestOffence`, `TestAttacks` and `TestSkills`, **plus the pass-validation fixtures**: two-skill FullDPS, dual wield, player with minion and enemy; **hand-written expected instance keys** per fixture in `fixtures-inventory/instances/` (from the fixture design, not from a trace). No slices | `repro` stable; every fixture has an instance file | M |
| M3-18 | Publication allowlist and approval flow · **Done** (new repo #33–#35) | M0-16 / — | `publish_allowlist.toml` (versioned); fail-closed sanitiser; `xtask fixture add-build` prints the exact XML and sha256; opaque consent id and `derived_repros` metadata | Unknown attribute or element is rejected; snapshot of the approval output; no consent data in the repo (guard check) | M |
| M3-19 | L5 intake (maintainer) | M3-18 / — | 10 approved builds | Goldens generated; headline score reported | S |
| M3-20 | L6 ops and generators · **Done** (new repo #93, #94, #97) | M2-33, M1-11 / — | **Owns `tc_build::ops`** (Rust; `alloc` requires an adjacent node, so no pathing) and op application in `oracle.lua`; seeded generators | Both engines apply identical ops to the same base (state equality test); owns example `l6-ops` | M |
| M3-21 | Signature minimiser, replay fixtures, promotion | M3-20 / — | Failure signature; ddmin; re-verify on both engines; `replay.v1`; promote with hash and consent checks | A planted bug minimises to one op with the same signature; an L5-derived repro without consent is refused; owns example `replay` | M |
| M3-22 | Strict all-examples gate | M3-21, M3-20, M2-33, M1-15, M1-06 / — | Switch `cargo xtask doc-examples` to strict mode: every owner must be in `landed.toml`, every marked example must validate | Strict check green; a planted invalid example and an unlisted owner each fail it | S |
| M3-23 | Trace v2: state capture (Lua) · **Done** (#335–#343, #347) | M3-01 / M3-17 | Checks captured runtime mods against the gapped tag model of M2-29 (design note 0001 §3, §8 Q5). Re-counts tags that fall back to `UnexpectedShape` because of a field the payload does not read, in the captured runtime mods (items, gems, CalcSetup); if any exist, `tc_core` keeps the typed payload with the extra fields beside it (lossless round trip) and `tc-moddb` evaluates them as PoB does, which ignores such fields (M1-08: none at the pin's dumped tree mods). At injection points: modDB layers, conditions, multipliers, stats, the instance's skill flags, cfg, data, skill modList and weapon data per hand, and the point's named locals; `schema/trace.v2.json` | Valid; traced output equals untraced; on every M3-17 fixture, each injection point captures state for exactly the pinned instance keys | M |
| M3-24 | Offence slices (capture-dependent) · **Done** (new repo #78, #79) | M3-17, M3-08 / M3-01, M3-23 | Slices `M3-04`…`M3-16`: setup and end-to-end slices, and injected slices with their entry and exit capture points, instance keys, required-present and required-absent keys; coupled-block declarations from the M3-08 design note | Every injected slice's entry and exit points produce exactly the pinned instance keys on every listed fixture; schemas validate | M |

**Open follow-ups**

- M3-03: `tc_moddb::GemIds` is not yet built from the gem data or diffed against a PoB dump of
  `getGameIdFromGemName` (the engine resolves gem names with its own `BaseNames`).
- `crates/engine/tests/skills.rs`: gems without a quality should get `quality="0"`.
- `crates/crosscheck/src/injected.rs`: `items` silently skips non-list values, and the `SkillId`
  error is unreachable.
- Doc gaps: `GEM_IGNORED`, the `SkillRecord` and `GemRecord` docs, an errors section on
  `GemData::new`, and the fragility of `GemData::default`.
- `lua_table`: verify that `ResetNodes` clears nodes in PoB's `pairs()` order.

---

## M4: Web app MVP

M4 can start after M1. It runs alongside M2 and M3, and uses fixture `CalcResult`s where the engine
is not ready yet. Each screen starts with a design note that references the design-system spec.

**Exit criteria:**

1. Playwright covers import → tree → allocate → stats update, with screenshots in fallback mode
   **and**, from M4-03, in asset mode (the asset visual gate is required from here on).
2. Hover delta p95 is under 50 ms on the M3 slice (engine bench).
3. The tree's median frame time is at most 33 ms in the CI Chromium trace, and a manual 60 fps check
   is recorded.
4. axe is clean, a `forced-colors` emulation pass is clean, and the keyboard paths for import, tree
   search and the sidebar work.

| ID | Title | Deps (impl / gate) | Scope | Acceptance | Size |
|---|---|---|---|---|---|
| M4-01 | Asset package pipeline · **Done** (new repo #43–#45, #71, #91; release `assets-pob-868135ae-1f6bac8cef2d`) | M1-10 / — | `cargo xtask assets` (ADR-0004 amendment of 2026-12-25): the data pin's tree (`TreeData/1_0` texture arrays named by `ddsCoords`, zstd → DDS → BC1/BC7/RGBA8 → WebP grid atlases at 0.28.1; connector PNGs), `Data/Skills` gem icons (zstd → DDS → BC1/RGBA8 → WebP) **and PoB's `src/Assets/*.png`** (item card headers, separators, slot icons `icon_<slot>.png`, tooltip art), at two scales where the tree renderer needs them; content-addressed names and package (`pob-<sha8>-<sha12>`), `assets-manifest.json`, `NOTICE-ASSETS.md` (with PoB's MIT notice); release workflow; `assets.lock.json` and `pnpm assets:fetch` (sha256); base-path URLs. Class art keeps its own lock. PB catch-up A1: the asset package and lock at `60e8e7c4b` are done in `pb-c24-assets` | Reproducible sha256; fetch verifies; manifest lists every `src/Assets` image used by the UI spec; fallback when absent | M |
| M4-02 | Tree geometry · **Done** (#321–#324) | M1-10 / — | Group, orbit and index → x/y; edges and arcs; exposed through WASM | Equal to PoB-computed x/y for every node | M |
| M4-03 | Tree renderer · **In progress** (new repo #70, #132) | M4-02, M1-25, M4-01 / — | Design note. PixiJS scene, culling, inertial pan and zoom, sprites (asset mode, primary) and glyphs (fallback), path glow. **Masteries as in PoB:** static group-centre art (371 `isOnlyImage` nodes), and each notable's `activeEffectImage` drawn at the notable's position at 15% opacity, 100% when allocated or on the hovered path (261 notables) | Screenshots in both modes, and the asset visual gate switched on as required; frame-time budget; screenshots of a notable's effect unallocated, allocated and on a hovered path | M |
| M4-04 | Tree pathing (Rust) · **Done** (new repo #139, #140, #142, #143, #165) | M3-20, M1-11 / M2-33 | Design note. `tc_build::pathing`: PoB-equivalent shortest-path allocation and deallocation (dependent nodes), producing `tc_build::ops` lists; exposed through WASM. Variant nodes as in design note 0006 §6: unmet requirement nodes are unpathable, a path step takes the first option, deallocation clears the override, and `SetVariant` | A live check agrees with PoB on 500 seeded allocations and deallocations (met: 500/500) | M |
| M4-05 | Stats sidebar (full) · **Done** (new repo #24, #25, #55) | M1-26 / — | `displayStats` formats, conditions and overcap; diagnostics | Formatter table tests; screenshots | M |
| M4-06 | Calcs panel (breakdowns) · **Done** (new repo #46, #47, #72, #150) | M1-15 / — | Engine `explain(stat)` from ModDb `tabulate` with sources, plus UI | Engine unit tests; e2e on 3 stats | M |
| M4-07 | Hover deltas | M4-10 / — | Engine `diff`: full recalculation against a cached base (incremental recalculation is M6), plus motion | p95 under 50 ms; e2e | M |
| M4-08 | Local builds and export · **Done** (new repo #39–#41, #160) | M0-16 / — | IndexedDB library; export code | Round-trip e2e; the exported code loads in PoB (live check) | M |
| M4-09 | Shell polish · **Partly done** (routing and keyboard shortcuts, PWA and About, new repo #65, #66) | M4-05 / — | Routing, keyboard navigation, PWA, About (credit, disclaimer, support link), `forced-colors` refinements | axe; `forced-colors` pass; screenshots; offline reload | M |
| M4-10 | Tree interaction (UI) | M4-03, M4-04 / — | Allocate and deallocate through `tc_build::pathing`; search; ascendancy selection; the variant picker (design note 0006 §6) | e2e allocate/deallocate flows match the live-checked paths; screenshots | M |

---

## M5: Mechanics breadth, build editing, fallback removal

**Exit criteria:**

1. **Mechanic coverage.** Every entry of the committed, pin-specific discovery manifest
   (`meta/mechanic_discovery.toml`) is mapped in `meta/mechanics.toml` to exactly one of:
   **supported**, **reviewed deferral** (issue and reason), or **justified non-mechanic**. The checker
   fails on any unmapped entry. Every supported mechanic has a **positive** and a **control**
   assertion; PoB's values are verified to differ between the two variants, and our engine matches
   PoB on both.
2. L5 has at least 50 builds. At least 80% fully match their applicable headline keys, with no
   partial-parse or unsupported diagnostics.
3. L1 parser mode is at least 98%. L4 has at least 300 fixtures.
4. **Fallback removal (its own item):**
   - production fallback usage is 0 across the L3, L4 and L5 inventory;
   - L1 is at least 99.5%;
   - `oracle-fallback` is off by default, and the oracle parse table is dropped from the web bundle.

The **control** variant is the same fixture with the mechanic's input removed; the harness generates
it. A pair whose PoB values do not differ on the asserted key is rejected as non-discriminating.

**Tasks.** Every stage task starts with a design note and names its behaviour reference. Its gate is
its slice, created by M5-27.

| ID | Title | Deps (impl / gate) | Size |
|---|---|---|---|
| M5-01 | Mechanic discovery manifest and checker · **In progress** (new repo #32, #89): `xtask mechanics discover` extracts a pin-specific manifest (ConfigOptions variables, SkillTypes, mod names produced at L1, `Flag`/`Condition`/`Multiplier` names read in `Calc*.lua`, output writers, parser sections) into `meta/mechanic_discovery.toml`; the checker requires every entry to be mapped to supported, reviewed deferral or justified non-mechanic, and verifies positive/control pairs differ in PoB | M0-13, M2-05 / — | M |
| M5-02 | Buffs and auras stages, with typed `GlobalEffect` and `IgnoreCond` tag payloads | M3-16 / M5-27 | M |
| M5-03 | Curses and debuffs stages | M5-02 / M5-27 | M |
| M5-04 | Charges and misc stages · **In progress** (new repo #60–#64) | M1-18 / M5-27 | M |
| M5-05 | Reservation stage (full) · **In progress** (new repo #68, #129) | M3-07 / M5-27 | M |
| M5-06 | Block, deflect, mitigation, damage-taken conversion stages: `defence.block` effective chances and block effect, `defence.hit_avoidance`, `defence.mitigation` (design note 0031); slices `M5-06` and `M5-06-hit-avoidance`. Damage taken as another type and the damage taken multipliers are deferred to M5-07 (note 0031 §3) | M2-31 / M5-27 | M |
| M5-07 | EHP A (pool reduction, taken-from-hit), including the damage shift tables and damage taken multipliers deferred from M5-06 (note 0031 §3): the defence estimations schedule step and checkpoint `AfterDefenceEstimations` with `defence.damage_taken`, `defence.taken_from_hit` and `defence.ehp_pools` (design note 0032); slice `M5-07`. Stun, hits to die and the EHP totals are M5-08 | M5-06 / M5-27 | M |
| M5-08 | EHP B (estimations, hits to die) | M5-07 / M5-27 | M |
| M5-09 | Leech stage | M3-16 / M5-27 | M |
| M5-10 | Ignite stage(s) | M3-16 / M5-27 | M |
| M5-11 | Bleed stage(s) | M3-16 / M5-27 | M |
| M5-12 | Poison stage(s) | M3-16 / M5-27 | M |
| M5-13 | Non-damaging ailments and thresholds | M3-16 / M5-27 | M |
| M5-14 | Skill DoT stage | M3-16 / M5-27 | M |
| M5-15 | Minions A (minion actor, modDB, skills), reusing the pool and defence blocks | M3-07 / M5-27 | M |
| M5-16 | Minions B (minion defence and offence passes) | M5-15 / M5-27 | M |
| M5-17 | Triggers A (meta gems, energy) · **In progress** (design note 0029, new repo #156) | M3-16 / M5-27 | M |
| M5-18 | Triggers B (other trigger handlers) | M5-17 / M5-27 | M |
| M5-19 | Totems, traps, mines, warcries | M3-16 / M5-27 | M |
| M5-20 | Radius jewels plus data v2, including `nodesInRadius` and the prune's exemption for nodes an `AllocateFromNodeRadius` mod or an Intuitive Leap-like jewel lets be allocated unconnected (until then `Unsupported { mechanic: "tree.allocate_from_radius" }`, design note 0003 §4); owes the L2/L3 check of the captures each `JewelFunc` value carries, which L1 cannot see (crosscheck §9.3) | M2-26 / M5-27 | M |
| M5-21 | Keystones, masteries, weapon sets · **In progress** (new repo #57) | M1-17 / M5-27 | M |
| M5-22 | Config options A: declarative option data from `ConfigOptions.lua` · **In progress** (new repo #26) | M2-26 / — | M |
| M5-23 | Config options B: option → conditions and mods stage · **In progress** (new repo #138, #163) | M5-22 / M5-27 | M |
| M5-24 | Items screen (paste, craft); item cards use PoB's `src/Assets` headers and separators, and **slot silhouettes** stand in for item art (PoB exports none) | M4-09, M2-29, M4-01 / — | M |
| M5-25 | Skills screen · **In progress** (new repo #157) | M4-09, M3-07 / — | M |
| M5-26 | Config screen (driven by M5-22) · **In progress** (new repo #141, #151) | M4-09, M5-22 / — | M |
| M5-27 | Fixture and slice waves (repeatable), including generated control variants, verified to differ in PoB | M0-10, M5-01 / — | M |
| M5-28 | L5 growth to 50 (maintainer) | M3-19 / — | S |
| M5-29 | Parser closure wave C (L1 ≥ 98%) | M2-25 / — | M |
| M5-30 | Parser closure wave D (L1 ≥ 99.5%) | M5-29 / — | M |
| M5-31 | Fallback removal | M5-30 / M5-27, M5-28 | S |
| M5-32 | FullDPS multi-skill pass · **In progress** (new repo #153): the reusable pass construct (per-skill `initEnv`/schedule rounds, entry state, reset/restore and accumulation order from traces), `SkillDPS` with several entries, best-ailment entries; the per-perform skill list and whether `skillData` writes survive a round (design note 0015 §4, §6); the per-skill cost checks | M3-16 / M3-17, M5-27 | M |
| M5-33 | Party tab: imported party member stats, auras, curses, warcries, links, enemy conditions and enemy mods (`PartyTab.lua`, `CalcSetup.lua:1058`). Until then a build with any is diagnosed `Unsupported { mechanic: "party" }` (design note 0003 §2) | M5-03 / M5-27 | M |

**Note (M1-17):** M1-17 already adds a datagen snapshot of the default config and the
`setup.config` stage that applies it (design note 0003 §5.3). M5-22 and M5-23 replace that
snapshot with the declarative options.

---

## PB: Pin bump to PoB 0.28.1

**Goal.** Move the pin from `868135ae` to PoB2 release 0.28.1 (`60e8e7c4b`: 157 upstream commits,
about 3.4k lines of calculation logic) under ADR-0003 §7 (amendments of 2026-12-28 and 2026-12-31), then win the
headline score back at the new pin. **Order of milestones: PB, then M7 (launch), then M6.** M7
launches only on 0.28.1 or a later release. M5 tasks continue by their dependencies.

**Order inside PB.** The prep tasks (additive at the old pin, ∥) land while the review queue drains
on the old pin. The bump follows once no open branch touches `tests/crosscheck/golden/` or `data/`.
Assets and catch-up follow the bump. Until the bump, start no old-pin work in areas upstream
rewrote: default attacks beyond the merged stack (new repo #107, #109, #130), shields and
quarterstaffs, leech, ailments, costs, triggers, Full DPS and quest config options. Write those
tasks (M3-10, M5-09…M5-12, M5-17, M5-18, M5-32) against the new pin. Each catch-up brief names the changed PoB locations at `60e8e7c4b`.

**Exit criteria:**

1. `harness/pob.lock.toml` pins `60e8e7c4b`. Data, goldens, capture points and the asset package
   are at the new pin.
2. The headline score is at least its pre-bump level, and the release freeze is lifted.
3. Every entry the bump added to `tests/crosscheck/meta/pin_divergences.toml` is removed or has a
   reviewed reason.

| ID | Title | Deps (impl / gate) | Size |
|---|---|---|---|
| PB-P1 | Pin from the lock ∥ · **Done** (new repo #152): tests that hard-code the pin (Rust and web) read `harness/pob.lock.toml` and derive `data/pob-<sha8>` through one helper | — / — | M |
| PB-P2 | Pin divergences file ∥ · **Done** (new repo #172, #173, #177, #178): the exact pinned lists in the engine tests (offence hit and non-damaging upstream lists, crit and skill-data blocked runs, speed blockers, the parser's answered-line pin, fixture counts) move into `tests/crosscheck/meta/pin_divergences.toml`, which the tests read | — / — | M |
| PB-P3 | DDS tree atlases ∥: the asset package reads `ddsCoords` texture arrays next to WebP (the 0.28.1 tree has no WebP); synthetic DDS tree fixture | — / — | M |
| PB-P4 | Forward-compatible names ∥ · **In progress** (new repo #170, #171): shield and quarterstaff helpers that accept old and new base types, a `ModFlag::QUARTERSTAFF` alias, optional rampage constants, the new optional dump tables, skill data that accepts `hit = false`, `fakeHit` and `additionalAttackTime` | — / — | M |
| PB-00 | The bump (`pob-bump-0.28.1`): busted suite in the pinned image, lock, data, all L4 goldens and traces, L0–L3 and numerics corpora, meta scans with `--update`, the 12 offence capture points re-located, `pin_divergences.toml` re-measured. In scope (pin, `data/`, `tests/crosscheck/`), with a regression approval on the exact head | PB-P1…PB-P4 / the queue holds no golden- or `data/`-touching branch | S + generated |
| PB-A1 | Asset release at the new pin; `apps/web/assets.lock.json`; class art | PB-00, PB-P3 / — | S |
| PB-C1…C4 | Catch-up, setup ∥: base and character (C1); tree and build tree (C2); gear: new shield and quarterstaff types, charms, socket and affinity multipliers (C3); Wildwood charm empowerments (C4) | PB-00 / — | S–M each |
| PB-C5…C7 | Catch-up, skill setup: default attacks (C5a/b, after the default-attacks stack); grants and supports (C6); active-skill flags, `fakeHit`, `additionalAttackTime` (C7) | PB-00 / — | M each |
| PB-C8…C11 | Catch-up, perform and defence ∥: conditions and misc (C8); charms and flasks (C9); buffs, curses and guards (C10); pools, reservation and defence (C11) | PB-00 / — | S–M each |
| PB-C12…C18 | Catch-up, offence ∥: skill data (C12); costs (C13); speed and combine (C14); hit and average (C15); leech (C16); ailments and DoT (C17); output keys and the web contract (C18) | PB-C7 / — | S–M each |
| PB-C19a…c | Catch-up, mod parser ∥: rebind the changed and new specials, by handler group; re-measure the answered-line pin | PB-00 / — | M each |
| PB-C20 | Catch-up, items ∥: `tc-item` tags, affix flags, renamed uniques, roll ranges, augment shield types | PB-00 / — | M |
| PB-C21 | Catch-up, web: slot rules for the new item types; the renderer's DDS art, quest-reward node size and hidden connections; config screen changes | PB-A1 / — | M |
| PB-C22 | Catch-up, fixtures: re-port the changed TestAttacks, TestDefence, TestLeech and TestAilments specs; new fixtures for shields, quarterstaffs, Aftershock, `fakeHit` ignite and Mysticism | PB-00 / — | M |

Each catch-up PR removes its entries from `pin_divergences.toml`.

---

## M7: Public launch

Launch only on PoB 0.28.1 or a later release, once PB's exit criteria hold.

| ID | Title | Deps (impl / gate) | Size |
|---|---|---|---|
| M7-01 | README: screenshots, parity badge, PoB and GGG credits, disclaimer, support link · **Partly done** (new repo #149; screenshots open) | M4 / — | S |
| M7-02 | CONTRIBUTING guides: the recipes from `docs/standards/architecture.md`, adding a fixture, pin bumps | M5 / — | S |
| M7-03 | Release deploy hardening: versioned data and assets on Pages under the base path; deployed smoke test on every release | M1-27, M4-01 / — | S |
| M7-04 | Scoreboard page (chart of `history.jsonl`) · **Done** (new repo #83) | M1-21 / — | S |
| M7-05 | GGG `.build` research note (design note 0037), then import and export (tasks in note 0037 §9) | M4-08, PB-00 / — | M then M |

---

## M6: Optimiser and desktop

M6 starts after the launch (M7).

**Exit criteria:**

1. `calculate` median is at most 5 ms on L5 (native).
2. If incremental recalculation ships, it is enabled only after the property test "partial
   recalculation ≡ full recalculation" passes on every slice and on seeded L6 variants; otherwise
   hover deltas stay on full recalculation.
3. The optimiser improves its target on 10 benchmark builds, reproducibly from a seed.
4. A pool of 4 web workers gives at least 3x the throughput of 1.
5. Tauri builds, unsigned, for Windows, macOS and Linux.

| ID | Title | Deps (impl / gate) | Size |
|---|---|---|---|
| M6-01 | Effect declarations (ADR-0001 amendment): every stage declares output reads and writes **and** non-output effects (mods, conditions, multipliers, skill state); a derived order is computed and must equal the explicit schedule on every fixture | M5 / — | M |
| M6-08 | Dirty-stage invalidation from M6-01 declarations, with the "partial ≡ full" property test over all slices and seeded L6 variants | M6-01 / — | M |
| M6-02 | `tc-optimizer` (greedy and beam search over tree points, constraints, "not guaranteed optimal" messaging) | M5 / — | M |
| M6-03 | Web worker pool and `Engine.optimize` with progress | M6-02 / — | M |
| M6-04 | `apps/desktop` Tauri shell, `TauriEngine`, file open and save | M4-09 / — | M |
| M6-05 | Native `rayon` optimiser with progress events | M6-02, M6-04 / — | M |
| M6-06 | Packaging (unsigned at first), auto-update, release CI | M6-04 / — | M |
| M6-07 | WebKitGTK tree performance | M6-04 / — | S |

---

## Contributor rules

See [CONTRIBUTING.md](../CONTRIBUTING.md).

## Pin-bump playbook

1. `pob-bump(commit)` runs in a credential-free job: PoB's busted suite, data regen, golden and
   trace regen, the capture-point fingerprint check, the mechanic discovery diff, and `repro`.
2. A BASE-code job validates the run identity and artefacts and opens a `pob-bump` PR. The
   preferred PR contains no engine changes. The gate reports:
   - the `regression` run (BASE data and goldens; unchanged when the bump changes no engine code);
   - the `proposed` run (new data and goldens) as **new-pin expectation changes**;
   - inventory changes, capture points disabled by fingerprint mismatch, newly discovered unmapped
     mechanics;
   - writer and dispatch diffs, mapped through `checkpoint_map.toml` to our stages.
3. Failures become tasks. Release once the headline score has recovered.
4. Publish a new asset package. Bump `assets.lock.json`.

Until that job exists, or when the new pin needs engine changes to match, a bump may change paths
outside its scope (engine code and tests) with an inventory approval on its head; the guard then
lists them as warnings. Any regression in the `regression` run still needs a regression approval.
Engine changes that are additive at the old pin land first, in their own PRs (ADR-0003 §7).

Since the amendments of 2026-12-28 and 2026-12-31: pin only PoB release commits; the bump stays
in scope, merges with `ci` green while the mismatches it causes are listed in
`tests/crosscheck/meta/pin_divergences.toml`, takes a regression approval for the score it loses,
and the engine catches up in later PRs that remove those entries (see PB). The pin-coupled tests
read the lock and `data/` (PB-P1).

---

## Open questions for the user

The following were decided on 2026-12-09 and are recorded in the ADRs:

- GitHub Pages;
- unsigned desktop builds at first;
- the latest tree only;
- strict tolerance (at most 4 ULPs, discrete values exact);
- React;
- PoB-exact results with a clean-room architecture.

Still open:

1. **Support link target(s).** Which of GitHub Sponsors, Ko-fi and Patreon, and under whose account?
2. **L5 build sourcing.** Please confirm "consenting contributors only, allowlist-sanitised,
   exact-text approval, no scraping". Can you provide the first 10 builds?
