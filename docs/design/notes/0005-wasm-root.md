# 0005 · The WASM composition root (M1-23)

- Status: proposed with the implementation (first commit of M1-23).
- Task: PLAN M1-23 (consumed by M1-25 to M1-28)
- Binding: ADR-0001 §6 and §8, ADR-0002 §5, ADR-0004 §2, ADR-0005 §3,
  `docs/standards/{rust,architecture}.md`, design note 0002 §9

## 1. Scope

`crates/wasm` (`tc-wasm`) wires the data, the oracle `ModSource` and the engine for the web
worker. It adds no stage and no arithmetic. Done is: every fixture of every `M1-*` slice gives
the slice's result on native and on `wasm32` (wasm-bindgen-test in Node); the smoke subset
`M1-23-smoke` is named; the release module is under 3 MB gzipped, data excluded; the
bounded-input tests pass on `wasm32`.

## 2. One entry point for every root

A request's schedule is built once, in `tc-engine`, and every root runs it:

- `tc_engine::calculate(build, data, source, budget)` runs `calculate_with` with the M1 perform
  stages (`Attributes`, `Pools`, `Resistances`, `BaseDefences`).
- `tc_engine::calculate_with(build, data, source, perform, budget)` resolves the build, opens one
  `main` pass, pushes `SetupStages` and then `perform` for the default main skill, closes the pass,
  runs it with `run_captured` and projects the player's output.
- The result, `Calculation`, holds the output, the captures and the envs; `diagnostics()` reads
  the main env's. Capturing costs one projection per checkpoint (in M1, two empty setup tables and
  the `AfterDefence` table); `tc diff` (M1-22) and the crosscheck read the captures, so the product
  path keeps them rather than building a second schedule.
- The slice tests (`crates/crosscheck/tests/m1_slices.rs`) call `calculate_with` with stub stages
  in the slots that a slice does not test, so the tests and the product share the wiring.
- **Precision is game data.** `setup::new_state(data, budget)` builds the stores' `Precision`
  with `Precision::from_table(data.high_precision_mods())`: `defaultHighPrecision` (1) for
  fractional values `ScaleAddMod` scales, and the per-mod digits, such as 4 for the `MORE`
  product of `ReservationMultiplier` and `SupportManaMultiplier`. It is the one constructor: the
  L0 ModDB runner reads the dump's table with it, and every harness and slice test builds its
  state through `new_state`.
- The budget is a parameter, and the one budget meters the whole request, import included
  (§6); nothing here creates a budget below the root.

## 3. The JavaScript API

On `wasm32` the crate exports one class, built by `wasm-bindgen`:

```ts
class Engine {
  static load(manifest: Uint8Array, files: Map<string, Uint8Array>): Engine;
  readonly pobCommit: string;
  readonly treeVersion: string;
  calculateXml(xml: string): { output: object; diagnostics: object[] };
  calculateCode(code: string): { output: object; diagnostics: object[] };
  configStateXml(xml: string): ConfigState;
  configStateCode(code: string): ConfigState;
}
```

- **Data.** The worker fetches `manifest.json` and each file it lists (ADR-0002 §5) and passes
  them by path; `GameData::load` checks every digest. The data is not in the module.
- **Results** are plain objects. `output` is the player's output table in canon's nested form
  (crosscheck §3.3): numbers are JSON numbers, and `-0`, the infinities and NaN are
  `{"$f": …}` markers, an empty table `{"$t": "empty"}`. Each diagnostic is
  `{kind, …, invocation}`: `Unsupported {mechanic}`, `ModLine {origin, line, problem}` with
  `origin` `{kind: "Custom", block}` or `{kind: "TreeNode", node}`, and `PrunedNodes {nodes}`;
  `invocation` is the reporting stage's instance key.
- **Config state** (`configStateXml`, `configStateCode`) is the config tab after setup, for the
  config screen, built by `tc_engine::setup::config_state` and written by `config_state_json`.
  It throws as the calculation does. Every map is keyed by option variable, in ascending order:
  - `inputs`: each option's default, then the saved inputs after the renames `tc-build` makes on
    load (`enemyIsBoss` `Shaper` and `Sirus` to `Pinnacle`, `Uber Atziri` to `Boss`;
    `presetBossSkills` loses `Uber `). Saved names no option has are kept. `unknownInputs` lists
    the inputs PoB sets from data the engine lacks, which are not in `inputs`: a boss skill
    other than `None` sets `enemyDamageType` from `data.bossSkills`.
  - `placeholders`: what `ConfigTab:GetDefaultState` returns after `BuildModList`: the numeric
    placeholder, which the `enemyIsBoss` preset overwrites for the enemy's resists, level,
    damage, penetration, armour, evasion, speed and critical hits (design note 0020), else the
    control's default. `unknownPlaceholders` lists the variables whose placeholder PoB sets from
    data the engine lacks; they are not in `placeholders`. That is armour and evasion for `Uber`,
    and for `Pinnacle` away from the snapshot's enemy level (`data.bossStats`); the damages,
    penetrations, speed and critical chance under a boss skill other than `None`
    (`data.bossSkills`); and, for `None` and `Boss`, the damages, armour and evasion when the
    enemy level is not a whole number (Pinnacle and Uber read the tables at no less than 82).
  - `modelled`: `{"status":"full"}`, `{"status":"none"}` or `{"status":"partial"}`, with
    `values` when the values the engine applies are known. It follows when `setup.config`
    reports `config.options`: a rule's values, quest rewards without snapshot mods, the quest
    choices whose lines the mod source knows, the `enemyIsBoss` presets, `enemyLevel` (partial:
    a level the preset cannot model is reported), and the direct reads (`Above` is partial;
    `Set` and `Differs` are partial with an `apply`, else none; an input nothing applies or
    reads is none). `crates/engine/tests/config_state.rs` checks each option's coverage against
    the report for sample values.
  - `used.skillTypes`: the `SkillType` values of the player's active skills after setup, with
    the default `MeleeUnarmedPlayer` skill when there is no main skill, which PoB's
    `ifSkillType` reads; nothing after setup changes them. `used.unavailable` names the
    sets PoB fills from its main calculation (`Calcs.lua` `buildOutput`) that the engine does
    not compute yet: the condition, multiplier, stat, tag type and mod sets read from the ModDbs
    after `calcs.perform`, offence and defence; the keystones `calcs.perform` merges; the skill
    flags offence sets; and the skills, which include minions' skills.
- **Errors** are thrown as plain objects `{source, error: {kind, …}}`, never strings: `source` is
  `data`, `build` or `calc`, `kind` is the variant name of `tc_data::Error`, `BuildError` or
  `CalcError`, and the variant's fields follow (`max` for each limit, `fault`, `element`,
  `field`, `stage`, `counter` and so on). A variant added later than this crate maps to
  `{kind: "Other", message}`; messages carry no input text.
- **Panics** write `tc-wasm panicked: …` to `console.error` from a hook installed at
  instantiation, then trap; the worker sees a `RuntimeError`, terminates and respawns
  (ADR-0004 §2).
- **`NotBytes`.** A listed path whose map value is not a `Uint8Array` throws
  `{source: "data", error: {kind: "NotBytes", path}}`; an absent path is `MissingFile`.
- **Contract samples.** tc-wasm owns the payload shape; the web's schemas follow it.
  `crates/wasm/tests/samples/` holds one payload per shape: `result-clean`,
  `result-pruned-nodes`, `result-mod-line`, `config-state-new` (an empty build),
  `config-state-boss-skill` (unknown inputs), `config-state-uber-fireball` (unknown
  placeholders and skill types), `error-invalid-build`,
  `error-build`, `error-data`,
  `error-budget-exceeded` (the calculation's) and `error-build-budget-exceeded` (import's)
  (`.json`, one line each). `tests/samples.rs` regenerates them on
  native and `wasm32` and fails on any byte of difference; `TC_BLESS_SAMPLES=1 cargo test -p
  tc-wasm --test samples` rewrites them, and the diff is reviewed with the change that caused it.
- Rust callers use the same pieces without `wasm-bindgen`: `tc_wasm::calculate`,
  `calculation_json` and `Error::to_json`, which write the JSON the class parses into objects.
  The JSON is written field by field, so its bytes do not depend on a JSON library's map order.

## 4. Size budget

The `wasm-check` CI job gzips (at the default level) the module its release build wrote for
`wasm32-unknown-unknown`, before `wasm-bindgen` strips it, so the measure bounds what the web
serves from above, and fails above 3,000,000 bytes. At M1 the module is 1.79 MB, 0.52 MB
gzipped; after `wasm-bindgen`, 1.34 MB and 0.38 MB.

## 5. Tests

- **Native and WASM, one source** (`crates/wasm/tests/m1_slices.rs`). Each fixture of each
  `M1-*` fixture slice runs through `tc_wasm::calculate`; the output is read back from
  `calculation_json`, as JavaScript receives it, and compared with the golden by
  `tc_crosscheck::compare` on the slice's keys at 0 ulps. The diagnostics must be exactly
  none, or for the five fixtures whose load prunes saved nodes, the one `PrunedNodes` that
  `crosscheck/tests/setup_mods.rs` checks against the goldens. The test reads the
  slices, builds, goldens and data at run time: through `std::fs` natively, through Node's `fs`
  on `wasm32`. Both targets pass the same byte-for-byte assertions, so they agree on every key an
  M1 slice asserts. The setup-mods records stay native (`crosscheck/tests/setup_mods.rs`); the
  output depends on them.
- **Smoke subset.** `M1-23-smoke` is a slice of five fixtures (custom mods, a tree build, an
  ascendancy, charms and an empty level-1 build) with M1-23's keys; the web build's e2e runs it
  (M1-26).
- **Bounded input.** Through `tc_wasm::calculate` on both targets: a decompression bomb, deep
  nesting, an oversized code and an exhausted budget each give their typed error. `tc-build`'s
  allocation-counting limit tests keep running on `wasm32`. The aggregate budget tests are in
  §6.
- **The class** (`wasm32` only): `load` with a missing file throws a `data` payload, and
  `calculateXml` and `calculateCode` return the object `calculation_json` writes or throw a
  `build` payload.

## 6. Amendment: M1-28 (one request budget, import to projection)

Binding: ADR-0001 §6, design note 0002 §5, design note 0003 §7.

- **Counters.** `Counter` adds `InflateBytes`, `XmlNodes` and `ParsedLines` to `ScheduleSteps`,
  `ModEvals`, `Iterations` and `Memory`; `Counter::ALL` lists them. The pattern-step counter lands
  with the parser (M2).
- **Import** (`tc-build`). `decode`, `parse` and `Build::from_xml` take the request's budget and
  name their stage while they run:
  - `import.code`: memory for the base64 output; then, for each inflated chunk within the local
    cap, `InflateBytes` before it is kept, and memory for each new output buffer, the whole
    buffer, since the old one lives until it is copied;
  - `import.xml`: one `XmlNodes` per tag or CDATA section before it is read, and memory for the
    comment-free copy, every name, value and text, and every child or attribute list growth;
  - `import.model`: memory for every string, list and map entry the model copies from the tree,
    and for the default block a config set gets when it has none. A `BTreeMap` insertion reserves
    one whole node (`reserve_btree_entry`), since a map never holds more nodes than it has had
    insertions; `enemyIsBoss`'s rewrite reserves 16 bytes per byte plus 32 for its four live
    strings. A failed allocation after a reservation is `OutOfMemory`, as in the other stages.
    `Iterations` is charged before the loops over the config section's sets and over each set's
    entries, one per child.

  Model reading is linear in the tree. Config sets are found by id through a map from the id's
  bits (ids are never NaN, and `-0` is folded into `0`) to the set's position, which keeps
  document order; the first version scanned the sets read so far for each set, which took
  7.4 s in release for 110,000 sets. The other passes (specs, overrides, weapon sets, sockets,
  party buffs, and the sections the model keeps as elements) each visit an element's children a
  fixed number of times, so `XmlNodes` bounds them.

  The local `Limits` stay and are checked first. Exhaustion is `BuildError::BudgetExceeded`, written at the boundary as
  `{"source":"build","error":{"kind":"BudgetExceeded","stage":…,"counter":…}}`.
- **Oracle.** `OracleModSource::parse` charges one `ParsedLines` before each lookup and reserves
  its copy (the mod list, each mod's heap and the unparsed part) before making it.
- **Engine.** Setup, the schedule, stage loops and the projection already charged before their
  work (notes 0002 §5 and §9, 0003 §7). `StageCtx::query`'s meter now starts from
  `BudgetLimits::zero()`, so it holds only `ModEvals` whatever counters exist.
- **Defaults.** Every `M1-23` fixture uses less than a tenth of each default limit; the largest
  use is 19 schedule steps, about 1,700 mod evaluations, 14,000 iterations, 0.5 MB, 14 KB
  inflated, 257 XML nodes and 38 parsed lines. Memory defaults to 256 MiB: reservations come
  before growth, so a hostile request grows the WASM heap to about that much before it stops,
  and WASM memory never shrinks. `InflateBytes` defaults to 16 MiB, the local per-code cap,
  which is checked first: it is a backstop that binds only across several inputs or under a
  lower limit.
- **Follow-up: shared mod sources.** Each custom mod copies its block's `Custom:<title>` source,
  and `Modifier::heap_bytes` reserves that copy per mod, so a long title costs its length per
  line. Sharing the source (`Arc<str>`) would need `heap_bytes` to count a shared string once
  per request, which the model does not track; the memory limit bounds the cost meanwhile.
- **Not metered.** Per-line and per-node temporaries (a custom-mod line's escape-stripped copy,
  a tree node's split lines) are freed before the next and bounded by the local field and text
  caps, so they are part of the fixed overhead.
- **Tests** (`crates/wasm/tests/budget.rs`, native and `wasm32`, with a thread-local counting
  allocator that counts a reallocation's new block before it frees the old one):
  - each counter is charged by a tree fixture, its exact use passes, and one less gives the
    payload naming the stage;
  - 10,000 custom-mod lines stop at the line past a `ParsedLines` limit, and before any parse
    when `Iterations` cannot cover the block;
  - every tree node allocated stops on `Iterations` before setup parses a line;
  - for the fixture, the 10,000 lines and every node, peak memory stays below the reservations
    plus 256 KiB, and below half the reservations, or all but one byte of them, plus 256 KiB
    when that is the limit;
  - every `M1-23` fixture uses less than a tenth of each default.

  `tc-build`'s `tests/limits.rs` covers each import counter and stage, many valid elements
  running out of `XmlNodes`, import's peak against its reservations, and 100,000 config sets
  read with linear charged `Iterations` and reserved memory.
