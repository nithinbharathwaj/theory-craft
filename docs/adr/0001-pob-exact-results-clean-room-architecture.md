# ADR-0001: PoB-exact results, clean-room architecture

- Status: Proposed
- Date: 2026-12-09 (rewritten in review round 2, then §1, §2 and §4–§7 revised in round 3;
  §2 amended by the review of design note 0001; supersedes the earlier "mirror PoB's structure"
  draft)
- Upstream pin: PathOfBuilding-PoE2 `0ed218c5477844352ee8b1465ae895a64245a6e1`

## Context

theory-craft must produce the same results as Path of Building PoE2 (PoB2) and keep doing so while
PoB2 evolves. PoB2's results come from the following parts:

- **A modifier store.** Defined in `Classes/ModStore.lua`, `ModDB.lua` and `ModList.lua`. A mod is
  `{name, type ∈ BASE|INC|MORE|FLAG|OVERRIDE|LIST, value, flags, keywordFlags, source, tags…}`, with
  about 21 tag types evaluated in `ModStoreClass:EvalMod`, parent-chain lookup, and fixed rounding
  points. For example, `ModDBClass:MoreInternal` rounds the product of MORE mods to 2 decimals per
  DB layer, except for `data.highPrecisionMods`.
- **A calculation pipeline.** It is written as a few very large functions over one mutable `env`:
  `calcs.perform` is about 2.5k lines and `calcs.offence` about 6k. Results are written into a
  string-keyed `output` table; an empty build has 672 keys.
- **A Lua-pattern mod parser** (`Modules/ModParser.lua`). It works from about 20 tables, including a
  `specialModList` of 2,721 entries at 868135ae, 1,385 of which are closures.
- **Game data.** Tables, stat maps and parser tables, consumed as data (ADR-0002).

The project's success depends on two things at once:

- **results that match PoB exactly**;
- **a codebase that is clean, reusable and extensible**, so that contributors can add mechanics
  without editing giant functions, and features such as hover deltas and the optimiser can
  recalculate incrementally.

## Decision

### 1. Results are the contract; code shape is ours

**Behaviour we reproduce exactly** (by construction, and verified):

- PoB's rounding points;
- the order of floating-point operations wherever that order changes bits;
- mod semantics: BASE, INC, MORE, FLAG, OVERRIDE and LIST, tags and conditions, actor routing,
  parent lookup, and replace and convert;
- the externally visible output key names and shapes.

**How this is verified has two tiers** (ADR-0003 §4):

- **Exact primitive contract.** Numerics, `Common.lua` helpers, ModDB operations and `luapat` are
  compared bit for bit (L0), apart from individually approved, measured numerics exceptions.
- **Bounded, slice-scoped release gate.** Calculated outputs (L2–L6) are compared on the applicable
  keys of a pinned slice: bit-equal or within a small ULP bound, discrete values exact, required
  presence and required absence exact. Outside the slices, differences are advisory.

We therefore claim "the same results as PoB on every gated slice, within the stated bound", not
"every output bit-identical".

**How we compute is our design.** We do not translate Lua functions line by line.

### 2. Typed domain model (`tc-core`)

- **Stat identifiers.**
  - Mod names are a typed `ModName`: `Stat(StatId) | Condition(VarId) | Multiplier(VarId)`. The
    last two are PoB's `Condition:<var>` and `Multiplier:<var>` mod names (`ModStore.lua:21-28`).
    (`PerStat` is a tag type, not a mod name.)
  - `StatId` and `VarId` are interned `u32` ids. Ids that code refers to are a generated enum
    (`xtask codegen`); names that appear only at runtime are interned.
  - Internal code never compares or indexes by raw strings.
- **Modifiers.** A modifier is typed:
  `Modifier { name, kind: ModKind, value: ModValue, flags: ModFlags (u64), keyword_flags: KeywordFlags (u64), source: Option<Source>, tags: Box<[Tag]> }`.
  Tags are immutable after construction, so a boxed slice suffices and a tag-less mod allocates
  nothing. (`SmallVec` returns only with a benchmark that shows a gain.)
  - `Tag` is a **struct**: `Tag { kind: TagKind, global_limit, unscalable }`. The two fields beside
    the kind are the ones PoB reads on every tag whatever its type (`ModStore.lua:84-88`,
    `:1071-1082`).
  - `TagKind` is an enum with a typed variant per PoB tag type, added by the task that first
    consumes it, plus `Unknown(RawTag)`, which keeps the whole tag losslessly, records why it was not
    typed (unrecognised type, deferred kind, unexpected shape), and produces a diagnostic when
    evaluated.
  - The canon codec these types convert to and from is `tc_core::canon` (design note 0001).
- **Domain types.** `Actor` (player, minion, enemy), `Skill`, `Item`, `DamageType`, `Element`,
  `Pool`, `Hand` and so on.
- **Calculated results.** These live in a typed `StatStore`, keyed by `OutStat`, a generated enum
  with dimensions, for example `OutStat::DamageMin(Hand, DamageType)` and `OutStat::Resist(Element)`.
- **Dynamic collections.** Outputs that PoB builds as runtime lists or maps (for example
  `SkillDPS`, a list of `{name, dps, count, trigger, skillPart | source}` records) are typed
  collections, not ad-hoc keys:
  - each collection declares its **element identity** (for `SkillDPS`: the skill's socket group,
    skill id and part, or the named "Best … DPS" entry) and its **ordering rule**, which is PoB's
    insertion order;
  - optional fields are `Option`, so **missing** and **zero** stay distinct;
  - nested shapes are declared in `outputs.toml` and generated like scalar families.
- **Projection.** The `OutputProjection` layer, in `tc-engine/src/projection`, maps typed results
  and collections to PoB output key paths (`/MainHand/PhysicalMin`, `/SkillDPS/#2/dps`). It is used
  only at the boundaries: crosscheck, the UI DTOs and debugging. Its table is generated from
  `crates/core/stats/outputs.toml`.
  - Each collection or table prefix is declared **closed** (no paths beyond PoB's) or open.
  - It is tested **forward** against real oracle outputs: entries identified independently of the
    golden (from the fixture's declared skills, hands and actors) are projected, and paths, order,
    presence and identifying fields must equal the oracle's at every index, including several
    collection entries, missing versus zero, and nested tables. A round trip alone is not accepted,
    because it can hide reciprocal indexing errors.

### 3. ModDB with exact semantics, typed API (`tc-moddb`)

- `sum`, `more`, `flag`, `override_value`, `list`, `tabulate`, `max`, `has_mod`, and
  `eval(mod, cfg)` reproduce PoB's semantics, including insertion-order traversal and
  parent-then-child order where it affects bits.
- Each query takes a typed `QueryCfg`: flags, keyword flags, skill name and types, slot, source.
- L0 conformance (ADR-0003) proves these semantics state-for-state against PoB.

### 4. Shared numeric building blocks and ordered arithmetic

These are written once and reused for player, minion and enemy:

- `tc-core::calc` (pure, no ModDB): `pob_math` (Lua primitives and the `Common.lua` helpers);
  `Scaler`, for "base × (1 + inc/100) × more" with PoB's exact rounding points; `ConversionMatrix`;
  `DamageTypeMap<T>`; pool arithmetic.
- `tc-moddb::calc`: the ModDB-backed adapters (`calc_val`, `calc_mod`) that query a `ModDb` and feed
  the pure blocks. `tc-core` never depends on `tc-moddb`.

**Ordered arithmetic.**

- An order-sensitive block takes **ordered inputs** (a slice or sequence in PoB's evaluation order),
  never an unordered set, and documents the order it expects.
- When PoB's operation order or rounding changes bits, that rule lives in exactly one named function
  (for example `Scaler::apply`, `ModDb::sum`), with a comment that explains why.
- **Coupled arithmetic stays in one block.** If splitting a computation across two stages would
  change the order of conversion, gain-as, accumulation or rounding, it is one block, tested as one
  unit, with checkpoint tests on its intermediate totals and rounding points where PoB exposes them.
  Stage boundaries follow arithmetic coupling, not PoB's section headings.

### 5. Calculation pipeline: an explicit schedule (`tc-engine`)

This is a deliberate **simplification** of the earlier design, which derived the order from declared
dependencies. A dependency graph can validate and still run a consumer before a mutation it needs,
because stages also change modifiers, conditions, multipliers and skill state, not only outputs. So
until M6:

**State.** The engine's mutable state is explicit:

| Store | Scope | Notes |
|---|---|---|
| `ModDb` | per actor instance, with parent links | layered (base, skill, …) as in PoB |
| conditions, multipliers | per actor instance | typed `VarId` keys |
| `SkillState` | per active skill instance | flags, cfg, skill mod list, weapon data per hand |
| `StatStore` | per actor instance | typed results |

- **Actors** are addressed by `ActorRef` (player, enemy, minion *n*). Each actor holds explicit
  `enemy`, `parent` and `minion` links, so actor-qualified lookups (`ActorCondition` with
  `actor = "enemy"` or `"parent"`) route exactly as PoB's `getActor` does. Two references may alias
  the same actor (for example a minion's `parent` and the player); aliasing is by `ActorRef`
  equality, never by copied state.
- **State versions.** Each phase observes the state as left by the previous step of the schedule.
  Where PoB reads a value before a later step overwrites it (for example the first attribute pass),
  the schedule names the two steps separately, and the later one is a new invocation.

**Schedule.** `Schedule` is an **ordered, reviewed list** of steps in `engine/src/schedule.rs`:

- each step is a stage invocation with a **scoped invocation id**:
  `(stage, actor, skill, hand, pass, occurrence)`;
- pass boundaries are explicit steps (`PassBegin { kind, entry_state }`, `PassEnd`), with documented
  entry state and reset/restore rules taken from traced PoB (ADR-0003 §5);
- the order is written down, reviewed, and changed only through a design note. Nothing is
  topologically sorted.

**The `Stage` trait** stays, for typing and isolated tests:

```rust
pub trait Stage: Send + Sync {
    fn id(&self) -> StageId;
    fn writes(&self) -> &'static [OutFamily]; // enforced: the StatStore rejects undeclared writes in tests
    fn run(&self, ctx: &mut StageCtx<'_>, inv: &Invocation) -> Result<(), CalcError>;
}
```

- `writes` is checked at runtime in test builds and feeds attribution (candidate stages). There are
  no `reads` or `after` declarations until M6.
- **Every stage can be tested in isolation** from a constructed `StageCtx`, or from captured PoB
  state at a capture point (ADR-0003 §5).

**Checkpoints.** The schedule emits checkpoint **instances**, keyed by
`(checkpoint, actor, skill, hand, pass, occurrence)` and projected to PoB keys. They are matched to
PoB's capture instances per fixture, by key, not by global order.

**Deferred to M6** (each gated by its own ADR amendment):

- dependency-derived scheduling;
- dirty-stage invalidation for incremental recalculation.

Both require declarations that cover **non-output effects** (mod, condition, multiplier and skill
state mutations), and a property test that a partial recalculation equals a full recalculation on
every slice. Until then, hover deltas run a full recalculation against a cached base.

### 6. Request budget

One `RequestBudget` (in `tc-core`) is created per request and threaded through **import → parse →
setup → evaluation → projection**. It has two parts, both charged **before** the work happens:

- **Work.** Every loop whose trip count depends on input charges its count before it starts
  (`budget.charge_iter(counter, n)?`). This applies inside setup and inside stages, not only per
  schedule step. Counters include inflate bytes, XML nodes, parsed lines, pattern-matching steps
  (shared across all lines), mod evaluations and stage-internal iterations.
- **Memory.** Every growth of an input-dependent container reserves its bytes first
  (`budget.reserve_bytes(n)?` before `Vec`/map growth, ModDb insertion, collection entries and
  output paths). Engine-side crates use budgeted wrappers for such containers. The reservation
  covers peak and temporary allocations, not only what is retained at the end.

Exhaustion anywhere returns a typed `BudgetExceeded { stage, counter }`. Local limits (per inflate,
per match) still exist and are tighter. Aggregate tests on native **and** WASM cover both parts:
requests made of many individually valid inputs exhaust work, and a counting allocator in the test
harness asserts that peak allocation stays below the memory limit plus a fixed overhead. The web
worker timeout is a backstop only.

### 7. Extensibility

**Mechanic families** are modules under `engine/src/stages/<family>/` that provide stages and setup
hooks, plus explicit schedule entries. A `Mechanic` trait and registry are **not** introduced up
front. One is introduced by design note when the third family needs the same registration shape
(expected in M5).

**Parser.**

- PoB's parser tables are consumed **as data** (ADR-0002).
- Static entries become declarative rules.
- The roughly 1,000 function-valued `specialModList` entries are implemented as **typed handlers
  grouped by domain**: conversion, ailments, defences, minions and so on. They are built from shared
  combinators, for example `per(multiplier)`, `while_(condition)`, `convert(from, to, pct)`,
  `gain_as(...)`, `flag(name)`, `extra_skill(...)`. Each handler is bound to its PoB pattern key.
- The `scan()` selection rules (earliest match, then longest, then longest pattern), the order-1 then
  order-2 retry, and ASCII-only lowering are reproduced exactly by the rule engine.

**Pattern matching.**

- `tc-luapat`, a Lua 5.1 pattern matcher, sits behind our `PatternMatcher` trait. It exists so that
  PoB's parser tables can be consumed faithfully.
- It has a recursion-depth limit of 200, matching LuaJIT's limit, so that "too complex" behaves the
  same, and it charges its steps to the request budget (§6).

### 8. Mods come through a `ModSource` port

- The `ModSource` trait (and `ParseResult { mods, extra }`) lives in `tc-core`.
- `OracleModSource` lives in `tc-data`. It is an exact line → `ParseResult` table produced by PoB.
- `RustModParser` lives in `tc-modparser`.
- `tc-engine` and `tc-item` depend only on the trait. The composition roots wire an adapter:
  `tc-wasm`, `tc-cli` and `tc-crosscheck`. CI enforces that `tc-engine` and `tc-item` do not depend
  on `tc-modparser` (ADR-0005).
- **Shipping default:** parser first, with an oracle fallback behind the cargo feature
  `oracle-fallback`, which raises a diagnostic.
- **Correctness runs:** every parser-mode run builds **without** that feature and uses a cold parser
  (ADR-0003 §6).
- Fallback is removed by its own milestone item (PLAN M5).

### 9. Numerics

- All arithmetic is `f64`.
- Transcendental functions go through `libm` (musl-derived, the same as the Alpine-based PoB image).
  `clippy.toml` `disallowed-methods` bans `f64::powf`, `exp`, `ln`, `log*`, `sin`, `cos` and `tan`
  outside `tc-core::calc::pob_math`.
- **Agreement with LuaJIT is an expectation, verified by measurement.** LuaJIT inlines or uses its
  own code for some operations (`lj_vm_*` for `floor`, `sqrt`, `^`/`pow`), and Lua's `%` is
  `a - floor(a/b)*b`.
- **Numerics conformance** (PLAN M0-14/M0-15) covers every `math.*` and `bit.*` function and
  operator that PoB's calc path uses, with aliases such as `local m_floor = math.floor` resolved.
  It distinguishes three kinds of case:
  - exact conformance;
  - explicitly approved finite exceptions, each with a measured ULP bound;
  - non-finite classification.
- Where LuaJIT differs from libm, `pob_math` implements LuaJIT's behaviour.
- `sin`, `cos` and `atan2` use the `libm` crate, whose ports are musl's: PoB's oracle runs on
  Alpine (musl), and glibc differs by 1 ulp on some tree angles.

### 10. Determinism and scope

- No `HashMap` iteration order may reach a numeric result.
- PoB's own order-dependence (`pairs()`, for example full parser ties) is captured by the rule in
  ADR-0003 §9 and recorded, never imposed silently.
- The build model parses every tree version the pinned PoB knows. The engine supports only the
  tree in the loaded game data (the pinned PoB's `latestTreeVersion`); a build on any other tree is
  refused with a tree-version diagnostic (decided by the user, 2026-12-09).

### 11. Behaviour references

Code that implements PoB-defined behaviour carries a comment that points to where PoB defines it:
`// Behaviour reference: CalcDefence.lua calcs.defence § resistances @ 0ed218c5`. This supports
attribution and review. It is **not** a translation marker.

`docs/standards/` defines the coding, architecture and extension rules that reviewers audit
against.

## Risk (honest)

- A clean-room design raises the chance of **subtle divergence** from PoB.
  - Operation order, rounding points, conditional branches and side effects that PoB performs
    implicitly in a big function can be missed when the logic is redistributed across stages.
  - Localising a failure is also harder: there is no one-to-one file mapping to point at.
- **Mitigations:**
  - crosscheck at every level, from L0 primitives through L6 perturbations (ADR-0003);
  - capture points in PoB with explicit instance keys, mapped many-to-many onto our checkpoints
    and stages through `meta/checkpoint_map.toml`; where PoB has no reliable boundary, the coupled
    block is tested as one unit and the report lists candidate stages;
  - an explicit, reviewed schedule (§5) rather than an inferred order;
  - L0 conformance of `pob_math`, `Scaler` and the ModDB primitives, which proves the shared blocks
    state-for-state;
  - stage tests that start from captured PoB state (injected mode);
  - traced multi-skill, dual-wield and player/minion/enemy fixtures before any pass abstraction is
    treated as reusable;
  - a short reviewed design note before any new stage or mechanic family (`docs/standards/architecture.md`).

## Consequences

- Each mechanic family is a module plus explicit schedule entries, and stages are testable alone.
- The schedule is more manual than an inferred graph. That is accepted until M6: it is reviewable,
  and it cannot silently reorder a mutation.
- Incremental recalculation is deferred to M6 and must prove equivalence with full recalculation.
- Reviews check two things: behaviour against the PoB reference, and design against the standards.
- Upstream changes in PoB are mapped through traces and the checkpoint map (pin-bump playbook), not
  through file-to-file diffs.

## Rejected alternatives

- **Mirror PoB's structure (line-by-line port, one file per PoB section, one mutable env,
  string-keyed outputs).**
  - Advantages: easier localisation and a mechanical review against Lua.
  - Disadvantages: it inherits functions of thousands of lines, stringly-typed state, duplication
    across player, minion and enemy, poor extensibility, and no basis for incremental
    recalculation.
  - Rejected for maintainability. Its main advantage, localisation, is recovered by checkpoints.
- **Dependency-derived stage scheduling from M1.** Rejected for M1–M5: declarations of output
  reads and writes do not capture state mutations, so a valid graph can still be wrong. Revisited in
  M6 with full effect declarations.
- **Run PoB's Lua inside the product (mlua or Lua-in-WASM).** It gives parity for free, but no Rust
  engine, no clean architecture and no native optimiser.
- **Translate Lua patterns to `regex`.** The semantics differ (lazy `-`, `%b`, `%f`, the scan
  rules), and it would silently mismatch PoB's parser tables.
- **Use only precomputed oracle mods, with no parser.** User-crafted items and custom mods need a
  real parser.
