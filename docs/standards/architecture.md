# Architecture standards and extension recipes

This document applies ADR-0001 (clean-room architecture, PoB-exact results) and ADR-0005 (layout
and gates). Reviewers check every PR against the boundaries and recipes below.

## Crate boundaries

| Crate | Owns | Must not |
|---|---|---|
| `tc-canon` | The canon codec (`CanonValue`, `decode`, `encode`, the flattened form), re-exported as `tc_core::canon` | depend on any other `tc-` crate |
| `tc-core` | Typed domain model (`StatId`, `ModName`, `Modifier`, `Tag`, flags, `OutStat`, collections), `ModSource` trait, `RequestBudget`, pure `calc` blocks (`pob_math`, `Scaler`, `ConversionMatrix`, `DamageTypeMap`, pools) | depend on any `tc-` crate but `tc-canon`, or query a `ModDb` |
| `tc-judge` | The crosscheck's comparator side: driver protocol, plan and results, comparison, tolerance, inventory, records, baseline rules; re-exported by `tc-crosscheck` | depend on any `tc-` crate but `tc-canon` |
| `tc-gate` | The `tc-gate` binary of the gate workflows: the guard, `plan`, `collect`, `evaluate`, `approve` and `selftest` | depend on any `tc-` crate but `tc-judge` and `tc-canon` |
| `tc-moddb` | ModDB storage and exact query semantics, actor links and routing, ModDB-backed calc adapters (`calc_val`, `calc_mod`) | know about stages, skills or the UI |
| `tc-luapat` | Lua 5.1 pattern matching behind `PatternMatcher` | be used outside `tc-modparser` and `tc-crosscheck` (the L0 luapat runner) |
| `tc-data` | Typed game data loaded from bytes; `OracleModSource`; the passive tree geometry (node positions, edges, arcs) computed once at load | calculate any build stat, or compute anything after load |
| `tc-modparser` | Rule engine over PoB parser tables; special-handler registry and combinators; `RustModParser` | be a dependency of `tc-engine` or `tc-item` |
| `tc-build` | Build codes, XML, `Build` model, publication allowlist, ops | calculate anything |
| `tc-item` | Item text → `Item` → mods (through `&dyn ModSource`) | depend on `tc-modparser` |
| `tc-engine` | Explicit `Schedule`, stages, state stores, `StatStore`, projection, checkpoint instances | do I/O, use time or randomness, depend on `tc-modparser` |
| `tc-wasm`, `tc-cli`, `tc-crosscheck` | Composition roots: wire data, `ModSource` and the engine | contain domain logic |

The rules are enforced by `cargo xtask deps-check` and the `deny.toml` bans.

Dependency rules apply to normal and build edges (all features, all targets); dev edges are checked by `cargo deny` bans only, so tests may use `tc-crosscheck` helpers.

## Engine shape

- **Stages** implement `Stage` (ADR-0001 §5) and declare the output families they write (checked in
  test builds). A stage never calls another stage directly.
- **The schedule** (`engine/src/schedule.rs`) is an ordered, reviewed list of invocations with
  scoped ids `(stage, actor, skill, hand, pass, occurrence)` and explicit pass boundaries. Changing
  it needs a design note.
- **State** lives in explicit stores: `ModDb` per actor instance, conditions and multipliers,
  `SkillState`, and `StatStore`. Actor references route through explicit links.
- **Mechanic families** are modules under `stages/<family>/` with their schedule entries. A
  `Mechanic` trait is introduced only when the third family needs the same registration shape.
- **Results** go into the typed `StatStore`. PoB key strings appear only in the generated
  projection.
- **Checkpoint instances** (`SetupModDb`, `AfterAttributes`, `AfterDefence`,
  `AfterDefenceEstimations`, `AfterTriggers`, `AfterOffence`, keyed by actor, skill, hand, pass and
  occurrence) are part of the engine contract. `tests/crosscheck/meta/checkpoint_map.toml` maps them,
  many-to-many, to PoB capture points, and marks each row `reliable` or `coupled`.
- **Coupled arithmetic stays in one block.** Stage boundaries follow arithmetic coupling: if a split
  would change the order of conversion, accumulation or rounding, do not split.

## Design notes (required step)

A new stage, mechanic family, parser handler group or UI screen starts with a **design note**:
`docs/design/notes/NNNN-<topic>.md`, at most one page. It covers:

1. the behaviour reference (PoB locations, and the pinned fixtures and keys that define "done");
2. the stages and handlers added, the output families they write, and the **state they mutate**
   (mods, conditions, multipliers, skill state);
3. their position in the schedule, invocation ids and pass boundaries, with pass entry state and
   reset/restore rules taken from traced PoB;
4. the shared building blocks reused, and any new block justified;
5. order-sensitive or coupled arithmetic, its ordered inputs, and which block owns it;
6. the test plan: unit, injected (entry and exit capture points), coupled-block, and the crosscheck
   slice with its required-present and required-absent keys.

The design note is reviewed and merged, or approved in the implementation PR's first commit,
before the implementation.

## Recipes

### Add a stage

1. Write the design note.
2. Add `crates/engine/src/stages/<family>/<stage>.rs` implementing `Stage`.
3. Add its invocation(s) to `engine/src/schedule.rs` at the position the design note states.
4. If the stage produces a new output family, declare it in `crates/core/stats/outputs.toml` and
   run `cargo xtask codegen`.
5. Add the mapping rows to `meta/checkpoint_map.toml` if the stage straddles a PoB capture point.
6. Tests:
   - unit tests;
   - an injected test where reliable entry and exit capture points exist, otherwise a coupled-block
     test;
   - the slice named in the PLAN task, which must pass in crosscheck.

### Add a mechanic family

1. Write the design note.
2. Create the `stages/<family>/` module and add its schedule entries.
3. Add the config options the family introduces, as data-driven declarations.
4. Map the family's entries from `meta/mechanic_discovery.toml` in `meta/mechanics.toml`, each with
   one positive and one control assertion whose PoB values are verified to differ.

### Add a parser handler group

1. Write the design note: which PoB `specialModList` section, and which combinators.
2. Add `crates/modparser/src/handlers/<domain>.rs`. Bind each handler to its PoB pattern key, and
   build it from combinators (`per`, `while_`, `convert`, `gain_as`, `flag`, `extra_skill`, …).
3. A new combinator goes in `handlers/combinators.rs` only when at least two groups need it (rule
   of three applies within a group).
4. Tests: the group's L1 records (by `special_pattern`) and synthetic cases.

### Add a UI screen

1. Write the design note, referencing the design-system screen spec.
2. Create `apps/web/src/features/<screen>/`. Use shared components; use only tokens.
3. Add Vitest and Testing Library tests, a Playwright flow, fallback-mode screenshots (asset mode
   too once M4-03 has landed), axe, and a `forced-colors` check.

## Dependency and data rules

- PoB **data** (tables, parser tables, stat maps) is consumed as data through `tc-data` (ADR-0002).
  It is never hand-copied into Rust literals.
- Generated code (`xtask codegen`) is committed, carries a `// @generated` header, and is never
  edited by hand.
- New external crates need a reason in the PR description, and must pass `cargo deny`.
