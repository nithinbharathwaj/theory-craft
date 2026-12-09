# 0001 · Domain model and `ModSource` (M1-02)

- Status: approved with changes (architect review, 2026-12-09; see §9, which overrides earlier
  sections where they differ)
- Task: PLAN M1-02 (consumed by M1-03, M1-07, M1-08, M1-10, M1-13)
- Binding: ADR-0001 §2 and §8, ADR-0005 §1, `docs/standards/{rust,architecture}.md`,
  `docs/design/crosscheck.md` §3

## 1. Behaviour reference (PoB @ 0ed218c5)

A PoB mod is a Lua table built by `modLib.createMod` (`Modules/ModTools.lua:57-91`): string keys
`name`, `type`, `value`, `flags`, `keywordFlags`, optional `source`, and tags at integer keys
`1..n` (`ModTools.lua:74-90`). This note fixes how that table becomes typed Rust and back. It adds
no stage, mutates no engine state, has no schedule position and does no arithmetic, so design-note
items 2, 3 and 5 of `architecture.md` are empty.

Vocabularies (each list is complete at the pin; the reviewer can check them against these lines):

- **Mod types (11).** `INC MORE BASE OVERRIDE MAX CHANCE DUMMY Flag MIN` (`ModTools.lua:21`) plus
  `FLAG LIST` (`ModTools.lua:50`). `Flag` (title case) is a distinct type, used only by the
  `CanNotUse*` mods (`ModTools.lua:20`, `ModParser.lua:5614-5619`). `MIN` is declared but unused.
  Dispatch: `ModStore.lua:182-195`.
- **`ModFlag` (33 names: 31 bits and 2 masks).** `Data/Global.lua:231-268`; masks `SourceMask`
  (`:243`) and `WeaponMask` (`:268`). Values are Lua doubles limited to 53 bits by the 64-bit
  helpers (`Global.lua:123`, `HIGH_MASK_53`).
- **`KeywordFlag` (30 bits).** `Global.lua:270-306`, including `MatchAll = 0x40000000` (`:306`),
  whose semantics are in `MatchKeywordFlags` (`Global.lua:317`).
- **Mod names with a prefix.** Only `Condition:` and `Multiplier:` (`ModStore.lua:21-28`); `PerStat`
  is a tag type, not a mod-name prefix.
- **Tag types (27).** The 25 in `ModTools.lua:23` plus `Condition` (`ModTools.lua:26`) and
  `PerStat` (`ModTools.lua:32`). 21 are evaluated in `ModStoreClass:EvalMod`
  (`ModStore.lua:490-1084`): Multiplier `:496`, MultiplierThreshold `:574`, PerStat `:605`,
  PercentStat `:654`, StatThreshold `:704`, DistanceRamp `:722`, Limit `:739`, Condition `:742`,
  ActorCondition `:773`, ItemCondition `:800`, SocketedIn `:857`, SkillName `:892`, SkillId `:927`,
  SkillPart `:931`, SkillType `:952`, GemTag `:970`, BaseFlag `:989`, SlotName `:1002`, ModFlagOr
  `:1023`, KeywordFlagAnd `:1030`, MonsterTag `:1037`. The other 6 are read elsewhere: DisablesItem
  (`CalcSetup.lua:1399`), Global (`ModParser.lua:1192`), GlobalEffect (`CalcActiveSkill.lua:73`),
  IgnoreCond (`Calcs.lua:641`), InSlot and SlotNumber (`Item.lua:2557`).
- **Fields read on every tag**, whatever its type: `globalLimit` and `globalLimitKey`
  (`ModStore.lua:1071-1082`), and `unscalable` (`ModStore.lua:84-88`).
- **Special mod names.** `Condition:<var>` and `Multiplier:<var>` are how conditions and
  multipliers are stored as mods (`ModStore.lua:21-28`, used at `:413` and `:422`).
- **Nested mods in values.** `value.mod` is a full mod (`ModStore.lua:93-96`, `ModTools.lua:277-283`).
- **Source.** A string. Queries match its category with `source:match("[^:]+")` (`ModDB.lua:144`).
- **Parser result.** `parseMod` returns `modList` (nil or a list) and `extra` (nil or the unparsed
  remainder), retried with order 2 (`ModParser.lua:7376-7393`).

## 2. Internal types (`tc-core::model`; no serde derives)

- **`ModKind`**: one variant per type above: `Base, Inc, More, Flag, Override, List, Max, Min,
  Chance, Dummy, ItemDisableFlag` (`"Flag"`). The names follow ADR-0001 (`kind`, `ModValue`); the
  PLAN calls them type and value. Any other string is an error at the boundary (fail closed):
  PoB matches types by exact string, so an unknown type is a data change to review, not a mod to
  carry.
- **`ModName`**: `Stat(StatId) | Condition(VarId) | Multiplier(VarId)`. The prefixes `Condition:`
  and `Multiplier:` are split off on decode and put back on encode, so the round trip is exact.
  `StatId` and `VarId` are defined here as **opaque** types (`Eq + Hash + Clone`, built from the
  PoB string, `pob_name() -> &str`) with a private `Arc<str>` representation. M1-03 swaps that
  representation for generated and interned `u32` ids without changing the API, so M1-07 can be
  written now. They are deliberately **not `Ord`**: once interned, the id order is the interning
  order and must not reach a result (rust.md, "State and determinism").
- **`ModFlags`, `KeywordFlags`**: `u64` bitflags (crate `bitflags` 2, no default features) with
  PoB's names and exact values, including both masks. Unknown bits are kept (`from_bits_retain`),
  never dropped. Note that `WeaponMask = 0x0000000F5FFF0000` deliberately excludes the `Warstaff`
  bit (`0x20000000`); the constant is copied, never "fixed". The constants are written by hand because code refers to them by name. A test
  checks them, both ways, against the `ModFlag` and `KeywordFlag` tables in the M1-01 dump (§6).
- **`Source`**: a newtype over the PoB string, with `category() -> Option<&str>` returning the first
  maximal run of non-`:` characters, as `[^:]+` does (so `":x"` gives `x`, and `""` gives `None`).
  Typed sources (`Tree(NodeId)` and so on) wait for the rule of three.
- **`ModValue`**: `Number(f64) | Bool(bool) | Str(Box<str>) | Function(FnRef) | Table(LuaTable)
  | Mod(Box<Modifier>)`.
  - `Mod` occurs only as the entry under key `mod` in a table, and is decoded strictly: if that
    entry is not a valid mod, decoding fails; there is no silent raw fallback.
  - `LuaTable` is a lossless table, `BTreeMap<TableKey, ModValue>`, with
    `TableKey = Int(i64) | Str(Box<str>)`. LIST payloads are heterogeneous by mod name
    (`{key,value}`, `{skillId,…}`, `{mod}`, …). Typing them is each consumer's job, for example
    `value.as_skill_data()`, added when a stage needs it; M1-02 only stores them losslessly.
  - `FnRef { site, key }` carries canon's `$fn` marker, for example the LIST `func` values.
  - **Floats are stored, never computed.** The model keeps the `f64` bit pattern it was given:
    `-0`, `±inf` and NaN are values like any other, and no normalisation happens here.
- **`Tag`**: `struct Tag { kind: TagKind, global_limit: Option<GlobalLimit>, unscalable: bool }`.
  The fields that PoB reads on every tag sit beside the kind instead of being repeated in 27
  payloads (§9, Q2). They are decoded from **every** tag, `Unknown` included, because PoB applies
  them whatever the type (`ModStore.lua:84-88`, `:1071-1082`); they are removed from the raw table
  and re-inserted on encode. `TagKind` has a typed variant for each kind M1 evaluates (the 7 below)
  plus `Unknown(RawTag)`; the other 20 kinds are typed by the task that first consumes them (§9).
- **`RawTag { table: LuaTable, reason: Fallback }`** keeps the whole tag table, `type` included,
  so it round-trips byte for byte. `Fallback` is `UnrecognisedType`, `Deferred` (a PoB tag type
  whose payload is not modelled yet; see §9) or `UnexpectedShape { field }`. The reason is never encoded; M1-08 uses it to word the diagnostic
  that ADR-0001 §2 requires.
- **`Modifier { name, kind, value, flags, keyword_flags, source: Option<Source>, tags: Box<[Tag]> }`**
  (ADR-0001 §2 as amended). Tags keep their `1..n` order and are immutable after construction; a mod
  without tags allocates nothing. A unit test pins `size_of::<Tag>()` and `size_of::<Modifier>()`,
  and any payload larger than the tag budget is boxed (clippy `large_enum_variant`).

**Typed payloads are exact, or they fall back.** A payload models PoB's semantic states, not its
keys:

- An either/or pair is one enum: `var | varList` → `VarSet::{One, AnyOf}`, `stat | statList` →
  `StatSet`, `limit | limitVar` → `Amount::{Value(f64), Var(VarId)}`, and
  `limitTotal | limitNegTotal` → `LimitMode::{Cap, Total, NegTotal}`.
- Genuine options are `Option`, for example `actor: Option<ActorLink>`, where
  `ActorLink = Player | Parent | Enemy | Minion | PartyMembers` (`getActor`, `ModStore.lua:73-80`).
- Switches (`neg`, `upper`, `equals`, `floor`, `invert`, `unscalable`) are `bool`, decoded only from
  `true`; an absent field is `false`.

Anything that does not fit **falls back to `Unknown`** with an `UnexpectedShape` reason, instead of
being coerced: an unknown field, a wrong Lua type, both halves of an either/or pair, a switch set to
`false`, or `globalLimit` without `globalLimitKey`. So decoding is lossless by construction, and the
acceptance test (§6) requires **zero known-type fallbacks** on the dump: every fallback found there
becomes a payload fix, not a tolerated gap.

One PoB detail is modelled on purpose: `div` and `divVar` are independent options, because EvalMod
writes `tag.div` back into the tag (`ModStore.lua:527`, `:621`), so captured state can hold both.

M1 payloads (fields from the EvalMod lines above; this is what M1-08 needs):

| Kind | Payload |
|---|---|
| `Condition` | `vars: VarSet`, `neg` |
| `ActorCondition` | `actor: Option<ActorLink>`, `vars: Option<VarSet>` (an actor-only tag matches `cfg.actor`, `:791`), `neg` |
| `Multiplier` | `actor`, `limit_actor`, `vars`, `div: Option<f64>`, `div_var: Option<VarId>`, `limit: Option<(Amount, LimitMode)>`, `invert`, `base: Option<f64>` |
| `MultiplierThreshold` | `actor`, `threshold_actor`, `vars`, `threshold: Amount`, `upper`, `equals` |
| `PerStat` | `actor`, `stats: StatSet`, `div`, `div_var`, `limit`, `base` |
| `PercentStat` | `actor`, `stats`, `percent: Option<Amount>`, `floor`, `limit`, `base` |
| `StatThreshold` | `stats`, `threshold: StatAmount` (`threshold \| thresholdStat`), `threshold_percent: Option<Amount>`, `upper` |

The other 20 kinds are **not typed in M1-02** (§9): they decode to `Unknown` with reason
`Deferred`, losslessly, and their owning tasks type them under the same rules. Their fields will come
from their EvalMod branch or from the consumer cited in §1, for example `SkillName { names: NameSet, include_transfigured, summon_skill }`,
`ModFlagOr { flags: ModFlags }`, `KeywordFlagAnd { flags: KeywordFlags }`, and `GlobalEffect
{ effect_type, effect_name, … }`. Stat names in tags (`stat`, `statList`, `thresholdStat`) are PoB
*output* names read through `GetStat`. They get a separate opaque `OutputName`, not `StatId`, which
names mod stats; the M1 payloads `PerStat`, `PercentStat` and `StatThreshold` are its consumers, and
M1-03 resolves it to `OutStat` (§9, Q3).

## 3. Canon boundary and byte-identical round trip

**Boundary type.** The canon codec is `tc_core::canon` (owned by M0-06; §9, Q1): `CanonValue`, the
decoded nested form of crosscheck.md §3.3, with `canon::decode(&[u8])` and `canon::encode(&CanonValue)`:

- `Number(f64)`, `Bool`, `Str`, `Array(Vec<_>)`, `Object(BTreeMap<CanonKey, _>)`, `Empty`
  (`{"$t":"empty"}`) and `Function { site, key }`;
- the markers `{"$f":"-0"|"inf"|"-inf"|"nan"}` decode to the matching `Number`;
- keys are unescaped (`~0 ~1 ~2 ~3`), and `#k` becomes `CanonKey::Int(k)`.

M1-02 does not define the codec. It adds the model conversions, `TryFrom<&CanonValue> for Modifier`,
which fails closed, and `From<&Modifier> for CanonValue`, which cannot fail, in `model/modifier.rs`
and `model/tag.rs`. The internal types never derive serde.

**Why the bytes are identical.** Bytes → `CanonValue` → `Modifier` → `CanonValue` → bytes is the
identity, because each step holds an invariant:

1. **Key order.** The model stores no object-key order. The canon encoder sorts encoded keys by
   bytes (§3.3), so encoding is a function of the tree alone. The only order that matters is
   sequence order: tags (`#1..#n`) and arrays, which the model keeps in boxed-slice/`Vec` index
   order, and which is never re-sorted (§3.5). An array comes back as an array because its keys are
   exactly `1..n`; a table with gaps comes back as an object with `#k` keys.
2. **Numbers.** Values are carried as `f64` bit patterns, and the canon encoder formats them with
   `%.17g`, which identifies every finite double uniquely. Decoding must be correctly rounded:
   `tc_core::canon` enables `serde_json`'s `float_roundtrip` itself, so no caller can forget it, and
   M0-06 pins a known hard case. `-0` and the non-finite values go
   through the markers. A NaN payload is not contractual and always encodes as `"nan"`.
3. **Flags.** Decoding accepts only integers in `[0, 2^53]`; they convert to `u64` and back to
   `f64` exactly.
4. **Shape.** `source` absent ⇔ `None`. Unknown tags keep their whole table. The top-level key set
   is closed: anything else fails with `Error::InvalidMod { path, problem }`, where `path` is the
   canon path, for example `/#2/value/mod/flags` (it is a data path, not user data).

The byte encoder is `tc_core::canon::encode` (M0-06), so the byte-level round trip is a `tc-core`
integration test and needs no other crate.

**Fails closed at the pin** (these are not dump mods; see Q5):

- **tags with gaps.** `NewMod(…, ModFlag.Attack, nil, {tag})` stores the tag at `[2]` with `[1]`
  nil (`CalcPerform.lua:1371`), and EvalMod's `ipairs` never sees it;
- **runtime annotations.** `converted` (`ModDB.lua:100`, read at `:92`) and `sourceSlot`
  (`Item.lua:2572`, read at `CalcSetup.lua:2191`). Both are read by PoB, so they are semantic, not
  noise; §9 (Q5) assigns them;
- **a nil `value`.** This occurs in stat-map templates (`SkillStatMap.lua:1366`), which are not mods.

## 4. `ModSource` (`crates/core/src/modsource.rs`)

```rust
pub trait ModSource: Send + Sync {
    /// `Ok(None)`: this source has no answer for the line (an oracle miss).
    fn parse(&self, line: &str, budget: &mut RequestBudget) -> Result<Option<ParseResult>, Error>;
}
pub struct ParseResult {
    pub mods: Option<Vec<Modifier>>, // PoB: nil, or a list that may be empty
    pub extra: Option<Box<str>>,     // PoB: unparsed remainder
}
```

- **What counts as an error.** "PoB could not parse this line" is data (`mods: None`, or
  `extra: Some`), and "this source does not know the line" is `None`. The caller turns both into
  diagnostics with its own context (M1-13, M1-17). `Err` is only for failures that end the request.
  `tc_core::Error` is the crate's one `#[non_exhaustive]` thiserror enum (rust.md). M1-02 gives it
  `InvalidMod`, and M1-14 adds `BudgetExceeded`. An associated error type is ruled out because
  `tc-item` uses `&dyn ModSource`.
- **Budget seam.** `crates/core/src/budget.rs` declares an empty `pub struct RequestBudget` with
  `Default`. It meters nothing and does not pretend to. M1-14 adds `charge_iter` and
  `reserve_bytes`, and M1-28 threads the budget. Putting the parameter in now keeps the trait
  signature stable for `OracleModSource` (M1-13), which can land before M1-14.
- **`&self` and `Send + Sync`**, matching `Stage`. A parser cache needs interior mutability, which
  is M2-07's choice (Q6).
- **Implementors.** `tc-data::OracleModSource` (M1-13) and `tc-modparser::RustModParser` (M2-07).
  `tc-engine` and `tc-item` depend only on the trait in `tc-core`, and only the roots (`tc-wasm`,
  `tc-cli`, `tc-crosscheck`) name a concrete source. `tc-core` gains no `tc-` dependency, and
  deps-check and the `deny.toml` ban stay as they are.

## 5. File layout and dependencies

```
crates/core/src/
  lib.rs            re-exports; Error
  model/mod.rs      Modifier, ModKind re-exports
  model/modifier.rs Modifier, ModKind, canon conversions for the mod table
  canon/            CanonValue, decode, encode, typed paths   (M0-06, not this task)
  model/mod_name.rs ModName, StatId, VarId (opaque until M1-03), OutputName
  model/tag.rs      Tag, TagKind, M1 payloads, RawTag, Fallback, ActorLink, VarSet, Amount, …
  model/flags.rs    ModFlags, KeywordFlags
  model/source.rs   Source
  model/value.rs    ModValue, LuaTable, TableKey, FnRef
  modsource.rs      ModSource, ParseResult
  budget.rs         RequestBudget placeholder           (seam, §4)
```

New `tc-core` dependencies from M1-02: `thiserror` (the crate error) and `bitflags` 2 (flag
operations and `Debug`). `serde` and `serde_json` (with `float_roundtrip`) arrive with M0-06's
codec. **No `smallvec`** (§9). All are MIT or Apache and WASM-safe. `proptest` is a dev-dependency.

## 6. Test plan

**Unit tests**, next to each type:

- every `ModKind` string both ways, and an unknown type rejected;
- every flag name and value; unknown bits retained; `2^53` accepted; `2^53+2`, `-1`, `0.5` and NaN
  rejected;
- `Source::category` on `"Tree:1"`, `"Base"`, `":x"`, `""` and `"a::b"`;
- `ModName` prefix split on `Condition:X`, `Multiplier:X`, `Condition:` and `ConditionX`;
- for each `TagKind`, one exact case with every field set, and one fallback case per rule (an
  extra field, both halves of a pair, `neg = false`, a wrong type, half a `globalLimit`);
- a nested `value.mod`, decoded strictly; an empty table becomes `Empty`; a mixed table keeps its
  `#k` keys.

**Property tests** (proptest, seeded, at least 1,000 cases):

- for an arbitrary typed `Modifier`, `from(to(m))` equals `m` with floats compared by bits; the
  generators include `-0`, `±inf`, NaN, subnormals and `±2^53`;
- for an arbitrary `CanonValue` shaped like a mod (random tag types and fields, nesting at depth),
  `TryFrom` either fails or re-encodes to an identical tree, and **never panics**;
- `size_of::<Tag>()` is pinned.

**Byte-level hand corpus.** This stands in until the dump exists, and stays afterwards. The file
`crates/core/tests/data/model_corpus.jsonl` holds one canon-encoded mod per line. It covers:

- every `ModKind`, every flag bit and both masks;
- `source` absent and present;
- every value leaf and marker, including a nested mod and a `$fn`;
- each of the 7 typed tag kinds with all their fields, and each of the 20 deferred kinds as
  `Deferred`;
- multiple tags in order;
- an `Unknown` type;
- a known type with an extra field.

The test in `crates/core/tests/model_roundtrip.rs` decodes each line with `tc_core::canon`,
converts it to the model and back, re-encodes it and asserts byte equality.
It also asserts the expected `Unknown` and fallback count per line. The corpus checks itself: a
line that is not canonical cannot pass.

**Acceptance against the M1-01 dump.** The raw dump is not committed (ADR-0002), so the check runs
wherever the dump is produced. `cargo xtask model-roundtrip --dump <dir>` (anyhow; about 60 lines)
does the following:

- finds every mod table at the JSON paths that M1-01's output schema declares;
- runs the same function as the corpus test;
- fails on zero mods, on any byte difference, and on any `UnexpectedShape` fallback of a typed kind
  (`Deferred` is counted, not failed);
- prints the count per `ModKind` and `TagKind`, so the vocabulary coverage is visible.

It also checks the dump's `ModFlag` and `KeywordFlag` tables against `flags.rs`. The last M1-02 PR
(or M1-01's, whichever lands second) runs it in the harness and pastes the output. M1-10 then calls
the same public `tc-core` API inside `datagen` (the conversion it performs anyway), so every `data
regen` and the nightly `data-drift` job keep enforcing it; no helper is shared between xtask and
datagen.

**`Unknown` round-trip.** The corpus and the properties include `UnrecognisedType` tags (with
nested tables, arrays and markers in their fields) and `UnexpectedShape` tags of every known kind.
Each must come back byte-identical and keep its `Fallback` reason.

## 7. PR split (each at most about 550 changed lines, tests included)

1. **M1-02a, core model.** `value`, `flags`, `source`, `mod_name` (with `OutputName`), `modifier`,
   `error`; `Tag` with the shared fields and `Unknown` only; `modsource` and `budget`; unit tests and
   tree-level property tests. Unblocks M1-07 and M1-10.
2. **M1-02b, M1 tags.** The 7 M1 payloads with `ActorLink`, `VarSet`, `StatSet`, `Amount`,
   `LimitMode`, the fallback rules (including `Deferred`) and their tests. Unblocks M1-08.
3. **M1-02c, acceptance.** The hand corpus and its byte-level test, and `xtask model-roundtrip`
   with the flag-table check, run against the M1-01 dump.

## 8. Open questions for the architect (answered in §9)

- **Q1 · Canon tree ownership.** This note puts `CanonValue` in `tc-core`, and M0-06's codec
  should decode and encode that type rather than a second tree. Should the codec itself move into
  `tc-core` (pure and WASM-safe), so that `datagen` can run the M1-10 check without depending on
  `tc-crosscheck`? Either way, M0-06 should become a gate dependency of M1-02.
- **Q2 · Tag shape.** ADR-0001 §2 says "`Tag` is an enum". This note uses a struct around
  `TagKind` because `globalLimit` and `unscalable` apply to every tag type. Is the ADR wording to
  be amended, or should these fields live only in the payloads where data sets them?
- **Q3 · Names before M1-03.** Is it acceptable that M1-02 defines opaque `StatId` and `VarId`
  whose representation M1-03 replaces? And is a separate `OutputName` right for `GetStat` names,
  or should M1-03 resolve those to `OutStat`?
- **Q4 · Flags.** Hand-written constants checked against the dump (proposed), or generated by
  `xtask codegen` from the dump?
- **Q5 · Fail-closed cases.** Gapped tags, `converted`, `sourceSlot` and nil values are rejected
  until a task needs them. Will the L4 `mods.json` comparison (M1-17) or gear (M2-30) need
  `sourceSlot` in the model?
- **Q6 · `ModSource` bounds.** Is `Send + Sync` with `&mut RequestBudget` right, or should the
  budget be a shared handle?

## 9. Review decisions (architect, 2026-12-09)

Verdict: **approved with changes.** The vocabulary citations were spot-checked at `0ed218c5` and are
correct: the 11 mod types (`ModTools.lua:20-21`, `:50`; dispatch in `ModStore.lua:182-195`
`Combine`), the 33 `ModFlag` names (31 bits, masks at `:243` and `:268`), the 30 `KeywordFlag`
names (`MatchAll` at `:306`, `MatchKeywordFlags` at `:317`), the 25 + 2 tag types, and the 21
`EvalMod` branches (line numbers as cited). The gapped-tag case (`createMod` treats a `nil`
keyword-flags argument as the first tag, `ModTools.lua:57-73`) is confirmed. The changes below are
already applied to §§1–7.

- **Q1 · Canon codec: in `tc-core`, as its own module, owned by M0-06.** `tc_core::canon` holds
  `CanonValue`, decode, encode (with an exact `%.17g` emulation) and the flattened typed paths of
  crosscheck.md §3. It has four consumers: `tc-data` (decode), `tc-engine` projection (paths, M1-15),
  `tc-crosscheck` (both) and `tc-datagen` (encode), and engine-side crates may not depend on
  `tc-crosscheck`. It is a module, not `model/wire.rs`, because the format is broader than mods. It
  is not a new crate, which would break the "tc-core depends on no `tc-` crate" rule for no gain.
  `tc_core::canon` enables `serde_json/float_roundtrip` itself. **M0-06 becomes an implementation
  dependency of M1-02**, not only a gate dependency, because M1-02's conversions compile against
  `CanonValue`; one module has one owner. M0-06 grows to size M. (Overrules "gate dep" and
  "`wire.rs`".)
- **Q2 · Tag is a struct.** `Tag { kind: TagKind, global_limit, unscalable }`, because PoB reads
  those fields on every tag whatever its type. The shared fields are decoded from `Unknown` tags too
  (§2). ADR-0001 §2 is amended.
- **Q3 · Opaque ids now; `OutputName` kept.** `StatId` and `VarId` are opaque, string-backed and not
  `Ord`; M1-03 swaps the representation. `OutputName` **is** needed now: its consumers are the M1 tag
  payloads `PerStat`, `PercentStat` and `StatThreshold`, which name output stats, not mod stats.
  Reusing `StatId` would merge two namespaces. M1-03 resolves `OutputName` to `OutStat`. (Overrules
  "no `OutputName`": the consumer exists.)
- **Q4 · Flags hand-written, checked against the dump both ways.** No codegen.
- **Q5 · Fail closed now; owners assigned.**
  - `sourceSlot` (and `sourceSlotNum`, `CalcSetup.lua:1519`) are read by PoB (`CalcSetup.lua:2191`),
    so they become an optional typed field on `Modifier`, added by **M2-30** (gear setup), the first
    task whose setup mods carry them.
  - `converted` is **ModDb entry state**, not a property of the mod: **M1-07** stores it per entry
    (it changes what `ConvertMod` matches, `ModDB.lua:92`) and writes it at the capture boundary
    (L0 results, `mods.json`).
  - Gapped tags occur only in mods that calc code builds at runtime; **M3-23** (state capture) decides
    their representation if captured state contains them. Until then they fail closed.
  - A `nil` value occurs only in stat-map templates, which are not mods; **M3-03** models templates
    as their own type with an optional value. `Modifier` never gets a nil value.
- **Q6 · `&mut RequestBudget`** with a `Send + Sync` trait and `&self`. Each request owns its budget;
  parallel callers (M6) use one budget per request. No shared handle.
- **PR split: right, with a smaller third PR.** The 3-PR split stands, but only the 7 M1 tag kinds
  are typed in M1-02. Typing the other 20 now would be machinery ahead of need. They decode to
  `Unknown { reason: Deferred }`, losslessly, and are typed by their consumers: the 14 `EvalMod`
  kinds in the new task **M2-35** (before M2-06); `DisablesItem`, `InSlot` and `SlotNumber` in
  **M2-30**; `Global` in **M2-29**; `GlobalEffect` and `IgnoreCond` in **M5-02**.
- **Dependencies.** `thiserror` and `bitflags` are justified. **`smallvec` is dropped**: tags are
  built once at setup and never grow, a `Box<[Tag]>` costs nothing for the common tag-less mod, and
  two inline `Tag`s would make every `Modifier` larger on the ModDb hot path. It can return only with
  a criterion result from M1-07's bench. ADR-0001 §2 is amended accordingly. `serde`/`serde_json`
  belong to M0-06's codec.
- **`xtask model-roundtrip` is the right home.** It needs the uncommitted raw dump and runs in the
  harness context, which is dev tooling (`anyhow`). M1-10's `datagen` performs the same conversion
  through the public API anyway; no shared helper crate is created.
- **Machinery ahead of need, otherwise:** the empty `RequestBudget` seam is acceptable (it keeps the
  `ModSource` signature stable across M1-13 and M1-14 and has no behaviour). `Source` stays a
  newtype; typed sources wait for the rule of three. Nothing else to cut.
- **Correction to ADR-0001 §2:** `ModName` lists `PerStat(StatId)`, but `PerStat` is a tag type, not
  a mod-name prefix. `ModName` is `Stat | Condition | Multiplier`. ADR-0001 §2 is amended.

