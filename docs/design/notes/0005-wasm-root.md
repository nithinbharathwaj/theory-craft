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
  treeGeometry(): { nodes: object[]; edges: object[] };
  gems(): { version: number; gems: object[] };
  supportsFor(skillId: string, linked: string[]): string[] | null;
  calculateXml(xml: string): { output: object; diagnostics: object[];
    skillFlags: string[]; allocatedNodes: object[] };
  calculateCode(code: string): { output: object; diagnostics: object[];
    skillFlags: string[]; allocatedNodes: object[] };
  explainXml(xml: string, stat: string): object[] | null;
  explainCode(code: string, stat: string): object[] | null;
}
```

- **Data.** The worker fetches `manifest.json` and each file it lists (ADR-0002 §5) and passes
  them by path; `GameData::load` checks every digest. The data is not in the module.
- **Results** are plain objects. `output` is the player's output table in canon's nested form
  (crosscheck §3.3): numbers are JSON numbers, and `-0`, the infinities and NaN are
  `{"$f": …}` markers, an empty table `{"$t": "empty"}`. Each diagnostic is
  `{kind, …, invocation}`: `Unsupported {mechanic}`, `ModLine {origin, line, problem}` with
  `origin` `{kind: "Custom", block}`, `{kind: "TreeNode", node}`, `{kind: "Item", slot}` or
  `{kind: "Other"}`, and `PrunedNodes {nodes}`;
  `invocation` is the reporting stage's instance key. The web carries an `Unsupported`
  diagnostic's `mechanic` id through to `Diagnostic.mechanic`. `skillFlags` is the player's main
  skill's PoB `skillFlags` as the calculation pass left them (offence's `showAverage`,
  `notAverage` and the rest included): the names of the true flags, ascending, always an array.
  `allocatedNodes` lists the active spec's allocated passive nodes as `{node, weaponSet}`,
  ascending by `node`, the tree node id, class and ascendancy starts included. It omits ids the
  tree does not have and nodes PoB deallocates on load (no path to a start node, or a required
  variant not chosen). `weaponSet` is the set's number, a positive integer, or `null` for a node
  allocated for both sets (PoB `allocMode` 0).
- **Tree geometry.** `treeGeometry()` gives the passive tree's node positions and edges, as
  `tree_geometry_json` writes them, for the tree renderer (M4-02).
- **Gems.** `gems()` gives every gem of the data, ascending by gem id, as `{version, gems}`;
  `version` (`GEMS_VERSION`, now 1) rises only when a field is removed or redefined. A gem is
  `{id, name, gemType, support, tags, tagString, reqStr, reqDex, reqInt, naturalMaxLevel,
  skills}`: `gemType` is the data's (`Support`, `Spell`, …), `support` is the PoB `support` flag
  of the skill the gem grants first (it agrees with `gemType` on every gem at the pin), `tags`
  are ascending, and the requirements are PoB's attribute weights, from which the web takes the
  gem's colour. Each granted skill is `{id, name, icon, fromItem, fromTree, legacy, lineage,
  statSets}`, in the gem's order: `icon` is the data's art path or `null`, `legacy` and `lineage`
  are PoB's `legacy` and `isLineage`, and `statSets` the labels of its stat sets, the choices
  PoB's stat set selector lists. The web applies the gem selector's filters to the first skill
  of each gem: `PopulateGemList` leaves out gems whose skill is `fromItem` or `fromTree`, and
  `FilterSupport` hides `legacy` gems unless "Show legacy gems" is on (off by default,
  `SkillsTab.lua:78`) and shows a support by the support type setting: all (the default),
  normal (not `lineage`) or lineage (`lineage` only). The data at the pin has no skill `parts` and
  no stat description lines, so neither is in the payload. The web keeps the list: it reads
  every granted skill's record, which takes about half a second natively.
- **Support compatibility.** `supportsFor(skillId, linked)` gives the ids of the support gems
  whose first skill can support the skill `skillId` beside the linked supports, ascending, or
  `null` when the data has no such skill. `linked` holds the skill ids of the supports in the
  group, in its order; an id that is not a support skill is passed over. It is PoB's gem
  selector's rule (`GemSelectControl` `canSupport`), in `tc_engine::setup::SupportTarget`:
  `addBestSupport` keeps the first of a repeated support and lets a later support of a gem
  family replace the earlier one (the linked supports count as one level and quality), the
  skill's types grow by the types the kept supports add, in `createActiveSkill`'s passes, and
  each support gem is then checked with `canGrantedEffectSupportActiveSkill`. The class
  reads the support gems' skills once, on its first call; each call reserves the records it
  reads and charges the passes over `linked` to a default budget, and running out throws the
  `calc` payload `BudgetExceeded` with stage `supports`. `tests/gems.rs` checks every case of
  the support compatibility corpus (crosscheck §8.3), on native and `wasm32`.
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
  `crates/wasm/tests/samples/` holds one payload per shape: `gems` (the whole list),
  `supports-linked` (Fireball beside Arcane Surge), `supports-unknown-skill`, `result-clean`,
  `result-pruned-nodes`, `result-mod-line`, `result-unsupported` (Fireball without quality: two
  `Unsupported` diagnostics), `error-invalid-build`, `error-build`, `error-data`,
  `error-budget-exceeded` (the calculation's) and `error-build-budget-exceeded` (import's)
  (`.json`, one line each). `tests/samples.rs` regenerates them on
  native and `wasm32` and fails on any byte of difference; `TC_BLESS_SAMPLES=1 cargo test -p
  tc-wasm --test samples` rewrites them, and the diff is reviewed with the change that caused it.
- Rust callers use the same pieces without `wasm-bindgen`: `tc_wasm::calculate`,
  `calculation_json`, `gems_json`, `SupportGems::supports_json` and `Error::to_json`, which
  write the JSON the class parses into objects. The JSON is written field by field, so its
  bytes do not depend on a JSON library's map order.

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
