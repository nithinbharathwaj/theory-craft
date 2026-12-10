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
- The budget is a parameter. M1-28 threads it further (import, `OracleModSource`); nothing here
  creates a budget below the root.

## 3. The JavaScript API

On `wasm32` the crate exports one class, built by `wasm-bindgen`:

```ts
class Engine {
  static load(manifest: Uint8Array, files: Map<string, Uint8Array>): Engine;
  readonly pobCommit: string;
  readonly treeVersion: string;
  calculateXml(xml: string): { output: object; diagnostics: object[] };
  calculateCode(code: string): { output: object; diagnostics: object[] };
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
  `result-pruned-nodes`, `result-mod-line`, `error-invalid-build`, `error-build`, `error-data`
  and `error-budget-exceeded` (`.json`, one line each). `tests/samples.rs` regenerates them on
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
  allocation-counting limit tests keep running on `wasm32`. The aggregate budget tests are
  M1-28's.
- **The class** (`wasm32` only): `load` with a missing file throws a `data` payload, and
  `calculateXml` and `calculateCode` return the object `calculation_json` writes or throw a
  `build` payload.
