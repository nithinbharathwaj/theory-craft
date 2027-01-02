# ADR-0003: Crosscheck, a first-class differential test suite against PoB2

- Status: Proposed
- Date: 2026-12-09 (revised after two external review rounds; §4 tolerance note added by M0-15;
  §7 pin-bump rule amended 2026-12-13, 2026-12-28 and 2026-12-31)
- Exact formats, protocols and the CI flow: [`docs/design/crosscheck.md`](../design/crosscheck.md)

## Context

Correctness means "the same results as PoB2" (ADR-0001 §1). We need all of these from one place:

- a fast PR gate whose judge, selection, expected values and result identity the PR under test
  cannot influence;
- a scoreboard over time;
- localisation that survives our clean-room pipeline;
- a ranked to-do list;
- a safe way to absorb PoB pin bumps.

Facts established at the pin:

- The image `ghcr.io/pathofbuildingcommunity/pathofbuilding-tests@sha256:171dc3da…5daf` passes PoB's
  busted suite at `0ed218c5`: 1035 of 1035 tests, in about 1 m 51 s.
- Headless boot takes 2.1 s, and a rebuild about 0.1 s.
- Headless `Inflate` and `Deflate` are stubs.
- `tostring` keeps only 14 significant digits.
- Breakdowns are display strings.
- PoB's calc modules never `pairs()`/`next()` over `output`, and never use `rawget`/`rawset`, so a
  tracing proxy is viable.

## Decision

Crosscheck is a separate suite. Rust code lives in `crates/crosscheck`, Lua code in `harness/` and
artefacts in `tests/crosscheck/`.

### 1. Modes

- **Locked mode.** Committed PoB goldens are compared with our engine. It needs no Docker and runs
  on every PR.
- **Live mode.** A long-lived, credential-free oracle process
  (`harness/lua/oracle.lua`, JSON lines) runs side by side with our engine. It runs nightly, for pin
  bumps, and on demand. It is used for repro checks, drift against PoB `dev`, and L6 perturbation.
- **Engine modes** inside a run:
  - `oracle`: mods come from PoB parse results;
  - `parser`: a cold parser with the fallback compiled out;
  - `injected`: a stage starts from captured PoB state;
  - `production`: the shipping configuration. Its only output is fallback usage.

### 2. Levels

| Level | Unit | PoB answer captured |
|---|---|---|
| L0 | Numerics (hex bits), `Common.lua` helpers, ModDB state and operations (`l0-moddb.v1`: actors, parents, ordered layers, query context, mutations, intermediate results) plus targeted fixtures, `luapat` | results |
| L1 | one mod line: the ModCache corpus, tree, uniques, item mods and gems, **plus synthetic oracle-generated cases** (ambiguous candidates, both retry orders, unmatched suffix, no match, every tie field) | `{mods, extra}`, the matched pattern and the form |
| L2 | passive node | node mod list after `ProcessStats` |
| L3 | item text | parsed item, per-line mods, armour and weapon data |
| L4 | micro scenario, one mechanic each | PoB-written XML, layered setup modDB, outputs, trace |
| L5 | approved real build | setup modDB, outputs, trace |
| L6 | an L4 or L5 base plus a seeded op list (live only) | outputs |

### 3. Captures for each build

The harness captures four things:

- the PoB-written `build.xml` (for L4);
- the setup modDB **with layers and insertion order** (a check, not proof; ModDB semantics are
  proven at L0);
- the flattened outputs, using **reversible typed key paths**, with dynamic collections
  (`SkillDPS` and similar) in PoB's insertion order and missing fields kept distinct from zero;
- a **runtime trace**: every write to `output` (through a proxy), every call to the top-level entry
  points, and **capture instances** at declared capture points (`call` boundaries from M0; fingerprinted
  `line` anchors from M3), each keyed by `(point, actor, skill, hand, pass, occurrence)`.

A traced run must reproduce the untraced outputs byte for byte. That proves the instrumentation did
not change the answer; trace completeness is checked separately, per slice.

### 4. Comparison: two tiers

- **Exact primitive contract** (L0: numerics, helpers, ModDB, luapat). Bit-exact with typed result
  tuples; NaN is "is NaN"; approved, measured numerics exceptions only.
- **Bounded, slice-scoped release gate** (L1–L6 outputs). For the applicable keys of a pinned slice,
  a value passes **iff**:
  - it is bit-equal to PoB's; or
  - its ULP distance is at most N (default 4) **and** zero-ness and sign agree; or
  - **only through a per-key override**, `|a − e| ≤ rel · max(|a|, |e|)`, with zero-ness and sign
    agreeing.

  There is no absolute tolerance. NaN matches only NaN, an infinity only the same infinity.
- **Discrete outputs are exact:** bools, strings, counts, flags.
- **Presence.** Required-present keys must exist; **required-absent** keys (`absent_keys`) must not;
  extra paths under a prefix declared closed are non-pass.
- **Outside the applicable set,** differences are advisory and never enter the ratchet.
- **Tolerance status.** The default is a user decision (2026-12-09). Numerics conformance (PLAN
  M0-14/M0-15) may loosen it **only** through an amendment to this ADR, with measured data.
- **Tolerance note (M0-15, measured at 0ed218c5).** Every numeric primitive is bit-exact on the
  numerics corpus with no approved exception, measured natively and as `wasm32-wasip1` under
  Node's WASI: `pow` and `log` match through a port of the image's musl routines. The default
  of 4 ULPs is not needed for L0 numerics and is confirmed unchanged for the release-gate tier.

### 5. Localisation (clean-room aware)

- PoB's traces yield `meta/writers.toml` (all writers per key) and `meta/dispatch.toml` (call order,
  repeated passes and actor contexts). Both describe PoB only.
- `meta/capture_points.toml` defines PoB capture points; `meta/checkpoint_map.toml` maps them to our
  checkpoint instances and stages, many-to-many, and marks each row `reliable` or `coupled`.
- **Instance matching** is per fixture, by key, never by global order.
- **Attribution** is the first reliable mapped instance whose applicable values diverge. For a
  `coupled` row, or a key no row covers, the report lists **candidate stages** instead.
- **Injected slices** declare entry and exit capture points and the required state, and are valid
  only if both points produce instances on every fixture of the slice.
- Capture points and pass rules (entry state, reset and restore between skills, hands and actors)
  are validated on traced multi-skill, dual-wield and player/minion/enemy fixtures before any slice
  relies on them.
- The static `output.X =` scan is only a freshness helper.

### 6. Parser and fallback in metrics

- Parser-mode correctness always runs **without** `oracle-fallback`, and with **no cache seeded
  from oracle data**. A self-test proves that an oracle-only line fails in parser mode.
- Cache behaviour is tested separately.
- Production fallback usage is reported per level, and is never a pass metric.
- Fixtures do not count as fully matching if they contain either of these:
  - a line our parser leaves partially parsed (an `extra` remainder) where PoB parsed it fully;
  - an unsupported-mechanic diagnostic.

### 7. Records, inventory, ratchet

- **Records** are keyed by `(mode, level, item, actor, assertion)`.
- **The inventory** is the fixtures inventory plus its slices, together with the L0–L3 ids, each with
  the sha256 of its input.
- **Two named runs**, both with the candidate engine and both scored by the BASE comparator:
  - `regression`: BASE inputs, data, goldens, inventory and policy. A BASE `PASS` that becomes
    non-pass, vanishes, is skipped or becomes excluded is a regression and needs a regression
    approval.
  - `proposed`: the PR's validated inputs, data, goldens and inventory. The committed baseline must
    equal this run's records.
- The two runs are reported separately. If the PR changes no inputs, data, goldens or inventory, they
  are the same run.
- **Inventory changes** (including a same-id fixture whose input hash changed) need an inventory
  approval, are listed with their `proposed` status, and never count as improvements. That approval
  never approves a regression.
- **Pin bumps** (a change to `harness/pob.lock.toml`) may change only the pin, `data/` and
  `tests/crosscheck/`, unless the head carries an inventory approval. With one, they may also change
  other paths, engine code and tests included; the guard lists each as a warning so the review still
  sees it. Without one, each is an error. Their `proposed` run is the new-pin expectation report.
  Their `regression` run is unchanged only when they stay in scope; any BASE `PASS` they lose needs
  a regression approval, as in any PR.
- **Pin-bump amendment (2026-12-13, PoB 1.0).** This rule used to forbid engine changes outright,
  assuming an automated `pob-bump` job that opens engine-free PRs. That job does not exist, and
  the bump to 1.0 could not be engine-free: about 30 tests outside `tests/crosscheck/` hard-code
  the pin, the tree version or data counts; the PoB-comparison tests in `ci` assert that every
  check passes; and matching 1.0 needed three engine changes. With `ci` and `crosscheck/gate`
  required and no bypass, such a bump could not merge. An in-scope bump stays the preferred shape
  once the job exists; pin-coupled tests that read the lock and data instead of literals would
  make it possible again. Engine changes that are additive at the old pin land first, in their own
  PRs; the rest match PoB only at the new pin, so they ride with the bump.
- **Pin-bump amendment (2026-12-28, PoB 0.28.1).** Supersedes the last sentence above.
  - **Release commits only.** The pin is always a PoB2 release commit (the `Release x.y.z` commit
    on `master`), never a `dev` commit. Each release matches a game patch, so a bump never lands
    mid-change. The 0.28.1 bump pins `60e8e7c4b`.
  - **Pin-coupled tests.** Tests that depend on the pin read `harness/pob.lock.toml` and `data/`
    rather than literals, and list what they measure to differ from PoB in
    `meta/pin_divergences.toml` (see the 2026-12-31 amendment). That file is not the gate's
    scoring file `known-divergences.toml`: a bump re-measures it inside its scope and needs no
    inventory approval.
  - **Fix forward.** A bump may lower the headline score. Each BASE `PASS` it loses needs a
    regression approval on the exact head, as in any PR. The engine changes that match PoB only
    at the new pin follow in separate catch-up PRs. Releases and Pages deploys of new engine
    behaviour stay frozen until the headline score is back at its pre-bump level.
  - **Timing.** Bump only when no open branch touches `tests/crosscheck/golden/` or `data/`.
- **Pin-bump amendment (2026-12-31, listed mismatches).** A pin bump may merge with `ci` green
  while the mismatches the new pin causes are listed in `meta/pin_divergences.toml`. Prefer a keyed
  `[[check]]`, with an exact id per item, to a `tests` entry: a listed test checks nothing after its
  first panic, so `asserts_once` keeps each listed test to one assertion outside loops and
  closures, and table tests such as `gear.off_hand` and `modparser.shared_helpers` key their
  failing cases. The L4 check keeps `<assertion>: <status>` counts, because equality with
  `baseline/oracle/L4.tsv` is checked record by record. Each catch-up PR removes the entries it
  fixes; a stale entry fails its check.

### 8. Trust model

- **`ci`** (`pull_request`, read-only, no secrets) runs ordinary checks on PR code. Its crosscheck
  output is never trusted.
- **`crosscheck-gate`** (`pull_request_target`, so its definition always comes from the default
  branch):
  - `plan` (BASE code) records the run identity (repository, head SHA, base SHA, run id and
    attempt), validates PR data, runs the guard, **selects items and modes** from the protected
    inventory, and stages their inputs;
  - `build-candidate` (PR code, no permissions, no secrets) deletes expected-result paths, builds a
    static `tc` binary and uploads it. It never sees the plan, inputs or driver;
  - `collect` (BASE code, no permissions) runs that binary in a sandbox container (no network,
    read-only, no capabilities, resource limits, only the prescribed inputs mounted) and talks to it
    over a bounded, framed stdin/stdout channel. The BASE driver owns framing, timeouts and the
    upload;
  - `evaluate` (BASE code) verifies results against the exact plan, rejects stale head or base,
    **recomputes** every record with the BASE comparator, applies §7, and publishes the commit
    status for **that exact head SHA**.
- **Approvals** (inventory and regression) are commit statuses set by a BASE-code workflow on the
  exact head SHA; pushes invalidate them, and base updates re-run the gate. A regression approval
  also binds the hash of the approved regression set.
- **Bootstrap.** The required gate runs only a passing self-test corpus until real eval kinds exist
  in BASE. Negative probes (5-ULP, malformed artefact, stale identity, comparator swap with the guard
  satisfied) run in a separate `gate-selftest` job whose expected outcome is "rejected". Items join
  the protected inventory only once BASE supports their eval kind and their producer passed `repro`.
- **Protected paths** are listed one pattern per path in CODEOWNERS and enforced by the approval
  rule while there is one maintainer.
- **Residual limit.** Candidate engine code can still fabricate values inside its sandbox. Code
  review stays mandatory for every PR.
- **Policy changes take effect only after merge**, and `gate-selftest` re-proves them.
- **Live, pin-bump and drift jobs** use the same split: a credential-free oracle job and a separate
  BASE-code job that validates identity and artefacts before opening a PR or issue.

### 9. Determinism

- Goldens are accepted only after the reproducibility check passes: **all** artefacts must be
  byte-identical across at least 3 fresh containers and different checkout paths, on the oracle
  platform.
- Every artefact producer is listed in `harness/producers.toml`; each producer task checks its own
  outputs, and a final per-milestone gate checks all producers together.
- An unstable item goes to an investigation task. We never bless a single sample, and never re-sort
  an order-significant sequence.
- **PoB's own order dependence** (full parser ties) is captured across the repro runs: a result that
  is stable across runs is an ordinary golden marked order-dependent; one that varies becomes a known
  divergence listing the observed results, and is never counted as a pass.

### 10. Outputs

- `report.json`, `report.md` and `todo.jsonl` (clusters ranked by affected records, with the
  checkpoint and candidate stages).
- `score.json`, appended nightly by the trusted job to `history.jsonl` on the `scoreboard` branch.

### 11. Privacy

- L5 builds are published only through a versioned **allowlist** sanitiser, which fails closed on
  unknown fields.
- The exact sanitised XML is approved by both the contributor and the maintainer before commit.
- Consent records and raw submissions stay outside the repo.
- L6 repros derived from L5 builds are published only when the consent covers derived repros.
- Minimisation preserves a **failure signature**, `(actor, assertion, mode, mismatch kind)`, and is
  re-verified on both engines.
- Promotions are versioned replay fixtures that reference an approved base by hash.

## Consequences

- A PR proves progress through records that flip to PASS, as recomputed by trusted code.
- Policy changes are a two-step process: merge first, then they take effect.
- Live mode needs Docker. `cargo test` never does.
- Goldens, traces and baselines are large and generated. They are `linguist-generated` and excluded
  from the PR-size budget.

## Rejected alternatives

- **One recomputation against BASE that also checks the PR's baseline.** BASE inputs cannot produce
  the records for approved additions or new-pin expectations. Two named runs are needed.
- **Trusting actuals produced by PR-controlled jobs.** Deleting expected files inside a PR-controlled
  job does not prove which fixtures ran in which mode. The BASE workflow selects, drives and binds
  results to the run identity instead.

- **Compare breakdown text.** It is display-formatted.
- **Trust a PR-produced report with schema validation.** Validation cannot detect a fabricated
  result. The trusted job recomputes instead.
- **Static writer scan as the stage map.** It misses call order, repeated passes and aliased
  writers.
- **Relative or absolute epsilons by default.** A default of `1e-9` admits millions of ULPs near
  1, and admits zero-crossings.
- **Use busted as the golden generator.** It produces assertions, not dumps. It remains the
  pin-bump health check.
- **`mlua` in-process from Rust tests.** It would put LuaJIT and PoB into every dev environment.
