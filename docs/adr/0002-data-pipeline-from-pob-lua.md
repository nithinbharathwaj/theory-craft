# ADR-0002: Game data is generated from pinned PoB2 Lua data, not from game files

- Status: Proposed
- Date: 2026-12-09

## Context

PoB2 already ships normalised game data:

- `src/Data/*.lua`: Skills, Bases, Uniques, Mod*, Gems, SkillStatMap, Misc and Global enums.
- `src/TreeData/<ver>/tree.json`: 2 MB per version. Images make the folder 88 MB.

Most of this data is plain tables. It also contains:

- **Mod constructors**, for example `mod("Damage","MORE",...)` inside skill `statMap`s. These evaluate
  to plain tables.
- **About 20 embedded functions** (`preDamageFunc` and similar in `Data/Skills/act_*.lua`). Some of
  these are in `Data/Bases`, where there is one per file, and in `SkillStatMap.lua`.
- **Values computed at load time.** `PassiveTree:ProcessStats` parses node stats into `node.modList`.
  The `ModParser` tables are built when the module loads.

Our engine must produce PoB's results (ADR-0001), so it needs exactly PoB's view of this data,
including its derived fields.

## Decision

1. **Two-stage pipeline.** Both stages are reproducible from `harness/pob.lock.toml`.
   - **Dump (Lua, in the pinned PoB test image).** `harness/lua/dump_*.lua` boots
     `HeadlessWrapper.lua` and serialises PoB's in-memory tables (`data.*`, `main.tree[latestTreeVersion]`,
     and the ModParser upvalue tables) with `harness/lua/lib/canon.lua`. The encoding is specified in
     `docs/design/crosscheck.md` §3. In summary:
     - typed, reversible keys (`#n` for integer keys, escaped string keys);
     - numbers use `%.17g`;
     - markers `{"$f":"-0"|"inf"|"-inf"|"nan"}`, `{"$t":"empty"}` and `{"$fn":…}`. `$fn` file paths
       are relative to PoB's `src/`;
     - unsupported key types fail closed;
     - **our encoding** never exposes LuaJIT's `pairs()` order: a table with keys exactly `1..n`
       keeps its index order, any other table written as a list is built from sorted keys, and mod
       lists are sorted by their full canonical encoding. PoB's own *results* can still depend on
       `pairs()` order (for example full parser ties); those are captured by the tie rule in
       `docs/design/crosscheck.md` §8.4, not hidden;
     - order-significant sequences are never re-sorted. Instability is caught by the reproducibility
       check (ADR-0003 §9).
   - **Normalise (Rust, `crates/datagen`).** Reads the raw dump, validates it (required fields,
     counts, enum ranges, unknown `$fn` references) and writes `data/pob-<sha8>/` in our schema.
2. **Committed output.**
   - `data/pob-<sha8>/` is committed: canonical, pretty-enough JSON with one record per line where
     practical, and a `manifest.json` that holds the PoB commit, the image digest, the per-file
     sha256 and record counts.
   - The raw dump is not committed. It is regenerated on demand.
   - Developers and CI need no Lua, Docker or PoB checkout to build or test the engine.
3. **Drift check.** CI job `data-drift` runs nightly, and on PRs that touch `harness/` or `datagen`.
   It regenerates the data and fails on any byte difference, the same idea as PoB's own
   `check_modcache` job.
4. **Embedded functions.** Each one is implemented in an engine registry keyed by its stable key,
   for example `skill:FireballPlayer:statSets[1].preDamageFunc`. `datagen` emits the list of required
   keys. A unit test fails if a key in data has neither an implementation nor an entry in
   `known-unported.toml`, which is surfaced as a diagnostic.
5. **Runtime format.**
   - JSON is parsed with serde inside the engine. The engine is pure and takes bytes, with no I/O.
   - The web app fetches **plain JSON** files with content-addressed names
     (`data/pob-<sha8>/<name>.<sha256-16>.json`).
     - URLs are built from the configured base path (`import.meta.env.BASE_URL`).
     - GitHub Pages compresses JSON for transfer itself. We do not ship pre-compressed `.br` files
       and do not rely on custom headers (ADR-0004).
   - **Oracle parse table.** `data/pob-<sha8>/oracle/parse.<sha256-16>.jsonl` holds the exact
     line → `ParseResult` (`mods`, `extra`) records for every line the current milestone needs:
     - M1: all tree `0_5` node stat lines and the M1 fixture custom mods;
     - M2: also the hand-picked `forms` and `bindings` lines of the L1 corpus (crosscheck §8.3);
     - later: the full L1 set.

     Datagen builds it from the L1 parse corpus (`gen_l1`). Each line is one canon record
     `{"extra":…,"line":…,"mods":[…],"origin":…}`, ascending by line bytes. `mods` is left out when
     PoB returned nil, and an empty list is the empty table. `extra` is left out when nil.
     `origin` is the first of the line's corpus origins in the order `tree`, `fixture`, `forms`,
     `bindings` (crosscheck §8.3), so a synthetic line is told from a tree or fixture one. The manifest
     (schema `tc-data.v1`) lists the file under its subdirectory, with its sha256 and record count.
     
     `OracleModSource` loads it in native and WASM roots alike.
   - A binary format (postcard) is adopted only if a measured budget is exceeded:
     - data load in WASM greater than 400 ms on the reference machine; or
     - transfer size greater than 8 MB compressed.
6. **Scope grows with milestones.**
   - v0 (M1): constants, enums, classes, tree 0_5 nodes with PoB-parsed node mods, highPrecisionMods.
   - v1 (M2): ModParser tables, bases, uniques, item mods, runes/socketables, gems, skills,
     SkillStatMap.
   - v2 (M5): minions, spectres, bosses, timeless jewel data, cluster jewels.
   - StatDescriptions, trade data and art are out of scope until a feature needs them.
7. **Game files are not a source** until a later ADR. A RePoE-style extraction would make us
   independent of PoB's data cadence, but it would break the "same view as PoB" guarantee that parity
   depends on.

## Consequences

- Patch day:
  1. Bump the pin.
  2. Run `cargo xtask data regen`.
  3. Review the data diff.
  4. Regenerate the goldens (ADR-0003).
- We depend on PoB's data cadence. This is acceptable, because parity is defined against PoB anyway.
- Committed data is derived from GGG game data ("(c) Grinding Gear Games", as PoB's headers say). It
  is not ours to licence under MIT.
  - NOTICE and `data/README.md` say so.
  - The user has accepted fan-tool reuse of game content, as PoB does (2026-12-09).
  - The data is text, small (target under 40 MB) and needed by tests, so it is committed. Images are
    not committed.
- Images are a separate output: `tc-datagen assets` writes a non-MIT, content-addressed asset
  package. It is never committed to the source tree; it is released as a GitHub Release asset
  (ADR-0004 §5).
- `data/` holds only the JSON that the engine needs. The engine never depends on images.

## Rejected alternatives

- **Parse PoB's `.lua` data files in Rust without running Lua.** It misses load-time derived data and
  evaluated constructors, and it is brittle.
  - This applies to game data. The asset package reads PoB's generated image tables (`tree.lua`
    `spriteCoords` and `assets`, `SkillAssets.lua` `ddsCoords`) with a literal-only reader that fails
    on any construct other than tables, strings, numbers and booleans. Those files have no derived
    data, and they feed images, never `data/` (ADR-0004, amendment of 2026-12-25).
- **Extract from the PoE2 client now (RePoE/pobr approach).** It is a second source of truth and would
  diverge from the oracle.
- **Do not commit data; generate it in every CI run.** Every Rust test would then need Docker and the
  PoB checkout. This is slower and less contributor-friendly.
