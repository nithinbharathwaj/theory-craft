# Rust standards

Reviewers audit every Rust PR against this document. ADR-0001 explains why the engine is designed
the way it is. [`architecture.md`](architecture.md) explains where code goes.

## Toolchain and lints

- The toolchain is Rust 1.100.1, set in `rust-toolchain.toml`, with edition 2024. Lints are
  configured once, in `[workspace.lints]`.
- The checks every PR must pass are in [CONTRIBUTING.md](../../CONTRIBUTING.md#verify-before-you-open-a-pr).
- Clippy denies `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented` and `dbg_macro`.
- In the WASM-reachable crates (`core`, `moddb`, `luapat`, `data`, `modparser`, `build`, `item`,
  `engine`), clippy also denies `indexing_slicing`.
- Clippy warns on `cast_possible_truncation`, `float_cmp`, `needless_pass_by_value`,
  `redundant_clone`, `large_enum_variant` and `too_many_lines` (threshold 80).
- Two exceptions apply:
  - Tests may `unwrap`, `expect`, `panic!` and index.
  - A proven invariant may use `expect`, with an `// INVARIANT:` comment that states why it holds.

## Module boundaries and naming

- One concept per module. A module's public API is small; anything not needed outside it stays
  `pub(crate)` or private.
- Names describe the domain, not PoB internals: `ConversionMatrix`, not `convTable`.
  - PoB terms are kept only where they are part of the external contract: output key names, through
    the projection, and data field names in `tc-data` serde attributes.
- Types beat strings and bools. Use enums and newtypes (`StatId`, `ModFlags`, `Element`) instead of
  `&str`, `bool` parameters or magic numbers.

## Functions and duplication

- Keep functions small and focused. If a function needs a comment to separate its "phases", split
  it.
- **Rule of three.** The second occurrence of similar logic is a warning sign; the third must be
  extracted into a shared helper or combinator.
- Reuse the shared building blocks (`Scaler`, `ConversionMatrix`, `DamageTypeMap`, pool helpers,
  parser combinators) before writing new arithmetic.
- Order-sensitive floating-point logic lives only in the designated function for that rule
  (ADR-0001 §4), with a comment that explains which PoB result depends on it.

## Errors and panics

- Libraries use `thiserror`, with one error enum per crate, marked `#[non_exhaustive]`. Binaries
  and `xtask` may use `anyhow`.
- **No panics on any path reachable from untrusted input or from WASM.** Return `Result`, or record
  a `Diagnostic`.
- Untrusted input (build codes, XML, item text, mod text, patterns) needs a test or fuzz target
  that proves it cannot panic, along with its resource limits.
- Errors carry context (what was being parsed or calculated). They never carry user data in
  `Display` beyond short, sanitised excerpts.

## State and determinism

- No global mutable state: no `static mut`, and no lazily mutated globals except interning tables
  that are thread-safe and do not affect results. The one exception is their process-wide cap:
  `Error::InternFull` is the only error that depends on earlier requests (design note 0007 §5).
- Engine-side crates do no I/O, use no `std::time` and no randomness, and never let `HashMap`
  iteration order reach a result. Use `BTreeMap` or `IndexMap` when order matters.
- Extension points are traits (`Stage`, `SpecialHandler`, `PatternMatcher`, `ModSource`) plus, where
  it exists, a registry (the parser's handler registry). The engine's execution order is the
  explicit, reviewed `Schedule`, never an inferred order. Do not add `match` arms to a central
  function to extend behaviour.
- Do not build machinery ahead of need: no trait or registry with one implementation (except the
  seams an ADR requires, such as `PatternMatcher` and `ModSource`), and no speculative generality
  before M6 (dependency-derived scheduling, dirty tracking). Rule of three applies.
- Order-sensitive blocks take ordered inputs (slices in PoB's evaluation order), never sets.
- Every request threads the one `RequestBudget`. Charge **before** every input-dependent loop and
  reserve **before** every input-dependent allocation growth (use the budgeted container wrappers);
  no unmetered work or growth over input-sized data, including inside setup and stages.

## Documentation

- Every public item has a doc comment: one line is enough, and add an example when it is
  non-obvious.
- A module that implements PoB-defined behaviour carries a behaviour reference:
  `// Behaviour reference: <PoB file> <function § section> @ <sha8>`. This is not a translation
  marker.

## Performance

- Allocate nothing per modifier or per stat in hot paths, which means `ModDb` queries and stage
  `run` functions. Use boxed slices, interning and preallocated stores; `SmallVec` only with a
  criterion result that shows a gain (ADR-0001 §2).
- Never clone a `ModDb` or `StatStore` per stage. Pass borrows.
- Hot code (ModDb queries, `Scaler`, the parser scan, full `calculate`) has criterion benches. A
  PR that touches hot code shows the bench delta in its description.

## Testing standard

- **Unit tests** sit next to the code and cover the logic and edge cases of each function or type.
- **Oracle and table tests** read the L0–L3 JSONL corpora through `tc-crosscheck` helpers. They
  never hand-copy expected values from PoB.
- **Stage tests** construct a `StageCtx`, or inject captured PoB state at a capture point, and assert
  projected outputs and intermediate totals.
- **Property tests** use proptest, are seeded, and run at least 1,000 cases in CI. They cover
  round-trips, "never panics" and invariants. Algebraic properties are asserted only where they
  actually hold. For sums, that means **bounded generators** under which every partial sum in every
  order is exactly representable (for example values `k/2^10` with `|k| ≤ 2^30` and at most 64
  terms); "each input is representable" is not enough.
- **Snapshot tests** use insta. Review `.snap` diffs; never accept them blindly.
- **Crosscheck.** Any PR that changes results includes the baseline update produced by
  `cargo xtask crosscheck --update-baseline`.
