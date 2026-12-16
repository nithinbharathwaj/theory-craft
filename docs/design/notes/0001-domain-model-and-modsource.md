# 0001 · Domain model and `ModSource` (M1-02)

- Status: approved (2026-12-09); §8 records the decisions and their reasons.
- Task: PLAN M1-02 (consumed by M1-03, M1-07, M1-08, M1-10, M1-13)
- Binding: ADR-0001 §2 and §8, ADR-0005 §1, `docs/standards/{rust,architecture}.md`,
  `docs/design/crosscheck.md` §3

## 1. Behaviour reference (PoB @ 0ed218c5)

A PoB mod is a Lua table built by `modLib.createMod` (`Modules/ModTools.lua:57-91`): string keys
`name`, `type`, `value`, `flags`, `keywordFlags`, optional `source`, and tags at integer keys `1..n`
(`:74-90`). This note fixes how that table becomes typed Rust and back. It adds no stage, mutates no
engine state and does no arithmetic, so design-note items 2, 3 and 5 of `architecture.md` are empty.
Each vocabulary below is complete at the pin:

- **Mod types (11).** `INC MORE BASE OVERRIDE MAX CHANCE DUMMY Flag MIN` (`ModTools.lua:21`) plus
  `FLAG LIST` (`:50`). `Flag` (title case) is used only by `CanNotUse*` (`:20`,
  `ModParser.lua:5614-5619`); `MIN` is unused. Dispatch: `Classes/ModStore.lua:182-195`.
- **`ModFlag` (31 bits, 2 masks).** `Data/Global.lua:231-268`; `SourceMask` `:243`, `WeaponMask`
  `:268`. Values are limited to 53 bits by the 64-bit helpers (`HIGH_MASK_53`, `:123`).
- **`KeywordFlag` (30 bits).** `Global.lua:270-306`, including `MatchAll = 0x40000000` (`:306`),
  whose semantics are in `MatchKeywordFlags` (`:317`).
- **Mod-name prefixes.** Only `Condition:` and `Multiplier:` (`Classes/ModStore.lua:21-28`, used
  at `:413`, `:422`). `PerStat` is a tag type, not a prefix.
- **Tag types (27).** The 25 in `ModTools.lua:23` plus `Condition` (`:26`) and `PerStat` (`:32`).
  21 are evaluated in `ModStoreClass:EvalMod` (`Classes/ModStore.lua:490-1084`): Multiplier `:496`,
  MultiplierThreshold `:574`, PerStat `:605`, PercentStat `:654`, StatThreshold `:704`,
  DistanceRamp `:722`, Limit `:739`, Condition `:742`, ActorCondition `:773`, ItemCondition `:800`,
  SocketedIn `:857`, SkillName `:892`, SkillId `:927`, SkillPart `:931`, SkillType `:952`, GemTag
  `:970`, BaseFlag `:989`, SlotName `:1002`, ModFlagOr `:1023`, KeywordFlagAnd `:1030`, MonsterTag
  `:1037`. The other 6 are read elsewhere: DisablesItem (`CalcSetup.lua:1399`), Global
  (`ModParser.lua:1192`), GlobalEffect (`CalcActiveSkill.lua:73`), IgnoreCond (`Calcs.lua:641`),
  InSlot and SlotNumber (`Item.lua:2557`).
- **Fields read on every tag**, whatever its type: `globalLimit` with `globalLimitKey`
  (`Classes/ModStore.lua:1071-1082`) and `unscalable` (`:84-88`).
- **Nested mods.** `value.mod` is a full mod (`Classes/ModStore.lua:93-96`, `ModTools.lua:277-283`).
- **Source.** A string; queries match its category with `source:match("[^:]+")` (`ModDB.lua:144`).
- **Parser result.** `parseMod` returns `modList` (nil or a list) and `extra` (nil or the unparsed
  remainder), retried with order 2 (`ModParser.lua:7376-7393`).

## 2. Internal types (`tc-core::model`; no serde derives)

- **`ModKind`**: `Base, Inc, More, Flag, Override, List, Max, Min, Chance, Dummy, ItemDisableFlag`
  (`"Flag"`). Any other string fails closed: PoB matches types by exact string, so an unknown type
  is a data change to review.
- **`ModName`**: `Stat(StatId) | Condition(VarId) | Multiplier(VarId)`; the prefix is split off on
  decode and restored on encode. `StatId` and `VarId` are **opaque** (`Eq + Hash + Clone`,
  `pob_name() -> &str`, private `Arc<str>`); M1-03 swaps in interned `u32` ids behind the same API.
  They are **not `Ord`**: interning order must not reach a result (rust.md). Tag stat names
  (`stat`, `statList`, `thresholdStat`) are PoB *output* names read through `GetStat`, so they get
  a separate opaque **`OutputName`** (§8, Q3).
- **`ModFlags`, `KeywordFlags`**: `u64` bitflags (`bitflags` 2) with PoB's names and values,
  including both masks, written by hand because code names them. Unknown bits are kept
  (`from_bits_retain`). `WeaponMask = 0x0000000F5FFF0000` deliberately excludes `Warstaff`
  (`0x20000000`); the constant is copied, never "fixed".
- **`Source`**: a newtype over the PoB string; `category() -> Option<&str>` returns the first
  maximal run of non-`:` characters, as `[^:]+` does (`":x"` gives `x`, `""` gives `None`).
- **`ModValue`**: `Number(f64) | Bool | Str(Box<str>) | Function(FnRef) |
  JewelFunc(Box<JewelFunc>) | Table(LuaTable)`.
  `LuaTable` holds entries keyed by `TableKey = Int(IntKey) | Str(Box<str>)` plus a
  `nested_mod: Option<Box<Modifier>>` slot for key `mod`, which is decoded strictly (no raw
  fallback); `insert` refuses key `mod`, so every constructible value round-trips (§8). It stores
  LIST payloads losslessly; typing them (`value.as_skill_data()`) is each consumer's job.
  `FnRef { site, key }` carries canon's `$fn`. Floats are stored by bit pattern, never normalised.
  `JewelFunc { kind, stage, entry, site }` is the parser's `JewelFunc` value (M5-20): the
  `jewelFuncList` entry, its `type`, the closure's site and, when PoB called the entry's function,
  the five captures it passed. It encodes to PoB's `{ func = $fn, type }` table and is the one
  value that does not round-trip: decoding that table gives a `Table` (design note 0007 §7).
- **`Tag`**: `struct Tag { kind: TagKind, global_limit: Option<GlobalLimit>, unscalable: bool }`
  (§8, Q2). `TagKind` is a typed variant per kind that M1 evaluates (table below) plus
  `Unknown(RawTag)`.
- **`RawTag { table: LuaTable, reason: Fallback }`** keeps the whole tag table, `type` included.
  `Fallback = UnrecognisedType | Deferred | UnexpectedShape { field }`. `Deferred` is a PoB tag type
  whose payload is not typed yet. The reason is never encoded; M1-08 words the diagnostic from it.
- **`Modifier`**: `{ name, kind, value, flags, keyword_flags, source: Option<Source>,
  tags: Box<[Tag]> }` (ADR-0001 §2). Tags keep their `1..n` order; a tag-less mod allocates
  nothing. Unit tests pin `size_of::<Tag>()` and `size_of::<Modifier>()`; a payload over the tag
  budget is boxed.

**Decoding a tag** (identical in PR a and PR b, except which kinds are typed):

1. **Shared fields first, for every tag.** Well-formed `globalLimit` + `globalLimitKey` and
   `unscalable = true` are removed from the table into the struct fields. A malformed shared field
   (half a `globalLimit` pair, a wrong Lua type, `unscalable = false`) **stays in the raw table**,
   the struct field is `None`/`false`, and the result is `Unknown(UnexpectedShape { field })`.
2. **Then the kind.** An unknown `type` gives `UnrecognisedType`. A known kind without a typed
   payload gives `Deferred`; in PR a that is every known kind. A typed kind decodes exactly or gives
   `UnexpectedShape`.
3. **Encode** writes the remaining raw table or typed payload, then re-inserts the shared fields.

**Typed payloads are exact, or they fall back.** An either/or pair is one enum: `var | varList` →
`VarSet = OneOrList<VarId>` (`One | List`), `stat | statList` → `StatSet = OneOrList<OutputName>`,
`limit | limitVar` → `Amount::{Value(Number), Var(VarId)}`. A limit and its switches are one
`Limit { amount: Amount, mode: LimitMode }`, `LimitMode::{Cap, Total, NegTotal}` from
`limitTotal | limitNegTotal`. Genuine options are `Option`, e.g. `actor: Option<ActorLink>`,
`ActorLink = Player | Parent | Enemy | Minion | PartyMembers` (`getActor`,
`Classes/ModStore.lua:73-80`). Switches (`neg`, `upper`, `equals`, `floor`, `invert`) decode only
from `true`. Anything else (an unknown field, a wrong type, both halves of a pair, a switch set to
`false`) gives `UnexpectedShape` rather than a coercion, so decoding is lossless and the dump check
(§6) can require zero `UnexpectedShape`. `div` and `divVar` are
independent options, because EvalMod writes `tag.div` back (`Classes/ModStore.lua:527`, `:621`).
`PerStat` and `PercentStat` ignore `limitNegTotal` (`:626-651`, `:676-701`), so a tag that sets it
falls back with `UnexpectedShape` instead of being typed with a switch PoB does not read.

| Kind (typed in PR b) | Payload |
|---|---|
| `Condition` | `actor: Option<ActorLink>` (carried, never evaluated; §10), `vars: VarSet`, `neg` |
| `ActorCondition` | `actor: Option<ActorLink>`, `vars: Option<VarSet>` (actor-only matches `cfg.actor`, `:791`), `neg` |
| `Multiplier` | `actor`, `limit_actor`, `vars`, `div: Option<Number>`, `div_var: Option<VarId>`, `limit: Option<Limit>`, `invert`, `base: Option<Number>` |
| `MultiplierThreshold` | `actor`, `threshold_actor`, `vars`, `threshold: Amount`, `upper`, `equals` |
| `PerStat` | `actor`, `stats: StatSet`, `div`, `div_var`, `limit` (never `NegTotal`), `base` |
| `PercentStat` | `actor`, `stats`, `percent: Option<Amount>`, `floor`, `limit` (never `NegTotal`), `base` |
| `StatThreshold` | `stats`, `threshold: StatAmount` (`threshold \| thresholdStat`), `threshold_percent: Option<Amount>`, `upper` |

The other 20 kinds stay `Deferred` and are typed by their consumers under the same rules (§8). M2-35 types 14 of them (§11); only `Global` and `GlobalEffect` remain `Deferred`.

## 3. Canon boundary and byte-identical round trip

The codec is `tc_core::canon` (M0-06): `CanonValue` (`Number`, `Bool`, `Str`, `Array`,
`Object(BTreeMap<CanonKey, _>)`, `Empty`, `Function { site, key }`), the decoded nested form of
crosscheck.md §3.3, with `decode(&[u8])` and `encode`. M1-02 adds only `TryFrom<&CanonValue> for
Modifier` (fails closed) and `From<&Modifier> for CanonValue` (infallible), in `model/modifier.rs`,
`model/value.rs` and `model/tag/`. Bytes → tree → model → tree → bytes is the identity because:

1. **Key order.** The model stores no object-key order; the encoder sorts keys by bytes
   (crosscheck.md §3.3). Sequence order (tags `#1..#n`, arrays) is kept and never re-sorted
   (crosscheck.md §3.5). Keys exactly `1..n` come back as an array; gapped keys as `#k` objects.
2. **Numbers.** `f64` bit patterns are kept; the encoder writes `%.17g`, and decoding is correctly
   rounded (`float_roundtrip`, enabled inside `tc_core::canon`). `-0` and non-finite values use the
   markers; a NaN payload is not contractual and always encodes as `"nan"`.
3. **Flags.** Only integers in `[0, 2^53]`, and not `-0`, decode; they convert to `u64` and back
   exactly.
4. **Shape.** `source` absent ⇔ `None`; raw tags keep their table. The top-level key set is closed:
   anything else is `Error::InvalidMod { path, problem }`, with a canon path such as
   `/#2/value/mod/flags` (a data path, not user data).

**Gapped tags** (amended in M2-29, §8 Q5) decode. `createMod` builds `{ name = …,
select(tagStart, ...) }` (`ModTools.lua:57-91` @ 868135ae), so a `nil` flags or keyword-flags
argument before the tags leaves slot 1, or slots 1 and 2, empty. `Modifier::tags` holds the
visible tags, the run from slot 1 to the first empty slot, and `Modifier::hidden_tags` holds the
slots after it. Encoding writes every set slot at its index (`#2`, `#3`), so the round trip stays
byte-identical. A key below 1, or more than 8 empty slots, is `GappedTags`.

**Fails closed at the pin** (none occur in dump mods; owners in §8, Q5): the runtime
annotations `converted` (`ModDB.lua:100`, read at `:92`) and `sourceSlot` (`Item.lua:2572`, read at
`CalcSetup.lua:2191`), and a nil `value` (stat-map templates, `SkillStatMap.lua:1366`).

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

- "PoB could not parse this line" is data (`mods: None` or `extra: Some`); "this source does not
  know the line" is `None`. Callers turn both into diagnostics (M1-13, M1-17). `Err` only ends the
  request.
- **`Error`** lives in `crates/core/src/error.rs`, re-exported as `tc_core::Error`: the crate's one
  `#[non_exhaustive]` thiserror enum (rust.md). Whichever of M0-06 and M1-02 lands first creates the
  module; M1-02 adds `InvalidMod`, M1-14 adds `BudgetExceeded`. No associated error type, because
  `tc-item` uses `&dyn ModSource`.
- **Budget seam.** `crates/core/src/budget.rs` declares an empty `RequestBudget` with `Default`; it
  meters nothing. M1-14 adds `charge_iter` and `reserve_bytes`, M1-28 threads it. The parameter
  keeps the signature stable for `OracleModSource` (M1-13), which can land before M1-14.
- **Implementors.** `tc-data::OracleModSource` (M1-13) and `tc-modparser::RustModParser` (M2-07);
  only the roots (`tc-wasm`, `tc-cli`, `tc-crosscheck`) name one. A parser cache uses interior
  mutability (M2-07's choice). `tc-core` gains no `tc-` dependency; deps-check is unchanged.

## 5. File layout and dependencies

```
crates/core/src/
  lib.rs            re-exports only
  error.rs          Error (shared with M0-06, §4)
  canon/            CanonValue, decode, encode, typed paths   (M0-06, not this task)
  model/mod.rs      re-exports
  model/modifier.rs Modifier, ModKind, canon conversions for the mod table
  model/mod_name.rs ModName, StatId, VarId (opaque until M1-03), OutputName
  model/tag/mod.rs  Tag, TagKind, RawTag, Fallback, the shared fields and the kind dispatch
  model/tag/fields.rs     reading a tag table into a payload exactly, and writing it back
  model/tag/payload.rs    M1 payloads, ActorLink, OneOrList, Amount, Limit, …
  model/flags.rs    ModFlags, KeywordFlags
  model/source.rs   Source
  model/value.rs    ModValue, LuaTable, TableKey, FnRef
  model/jewel.rs    JewelFunc, JewelFuncKind, JewelFuncStage
  modsource.rs      ModSource, ParseResult
  budget.rs         RequestBudget placeholder
```

New dependencies from M1-02: `thiserror` and `bitflags` 2 (MIT/Apache, WASM-safe); `proptest` as a
dev-dependency. `serde` and `serde_json` arrive with M0-06. No `smallvec` (§8).

## 6. Test plan

- **Unit tests**, next to each type: every `ModKind` string both ways and an unknown one rejected;
  every flag name and value against a table copied from `Data/Global.lua`, each mask equal to the
  union of its members, unknown bits retained, `2^53` accepted, `2^53+2`, `-1`, `-0`, `0.5` and NaN
  rejected; `Source::category` on `"Tree:1"`, `"Base"`, `":x"`, `""`, `"a::b"`; the `ModName` split
  on `Condition:X`, `Multiplier:X`, `Condition:`, `ConditionX`; per typed kind, the full payload of
  a case with every field and one fallback per rule; each malformed shared field; a strict nested
  `value.mod`, and `insert` refusing key `mod`; an empty table as `Empty`; a mixed table keeping its
  `#k` keys.
- **Property tests** (proptest, seeded, ≥ 1,000 cases): `from(to(m)) == m` for an arbitrary typed
  `Modifier`, nested mods and typed payloads included (floats by bits; generators include `-0`,
  `±inf`, NaN, subnormals, `±2^53`); for an arbitrary mod-shaped `CanonValue`, its tags drawn from
  the typed kinds and their field names, `TryFrom` either fails or re-encodes to an identical tree,
  and never panics.
- **Byte-level hand corpus**, `crates/core/tests/data/model_corpus.jsonl`, one canon mod per line,
  tested by `crates/core/tests/model_corpus.rs` (decode, convert, convert back, encode, assert
  byte equality and the expected fallback reason per line). It covers every `ModKind`, flag bit and
  mask; `source` absent and present; every leaf and marker, a nested mod and a `$fn`; each typed
  kind with all fields; each deferred kind; several tags in order; an unrecognised type with nested
  tables and markers; a known kind with an extra field. A non-canonical line cannot pass.
- **Dump acceptance.** The raw dump is not committed (ADR-0002), so `cargo xtask model-roundtrip
  --dump <dir>` (anyhow, about 60 lines) runs where the dump is produced. It finds every mod table
  at the paths M1-01's schema declares, runs the corpus test's function, fails on zero mods, any
  byte difference or any `UnexpectedShape` (`Deferred` is counted, not failed), checks `flags.rs`
  against the dump's flag tables both ways, and prints counts per `ModKind` and `TagKind`. The last
  M1-02 PR (or M1-01's, whichever lands second) pastes its output. M1-10's datagen then performs
  the same conversion through the public API on every `data regen` and nightly `data-drift`.

## 7. PR split (each about 600 changed lines or less, tests included)

PRs a and b landed as stacks of smaller PRs (§8):

1. **PR a, core model.** a1: the vocabularies (`flags`, `source`, `mod_name` with `OutputName`,
   `ModKind`). a2: `value` and `modifier` with their canon conversions and `InvalidMod`. a2b: the
   nested-mod slot of `LuaTable`. a3: `Tag` with its shared fields, `TagKind::Unknown(RawTag)` with
   the full `Fallback` enum, every known kind decoding as `Deferred`; `modsource`, `budget`; the
   hand corpus and its test. Unit and property tests in each. Unblocks M1-07 and M1-10.
2. **PR b, M1 tags.** b1: the tag field reader and writer, `ActorLink`, `OneOrList`, `Condition`
   and `ActorCondition`. b2: `Amount`, `Limit`, `Multiplier` and `MultiplierThreshold`. b3:
   `StatSet`, `StatAmount`, `PerStat`, `PercentStat` and `StatThreshold`. Each adds its corpus
   lines, fallback tests and full-payload tests. Unblocks M1-08.
3. **PR c, acceptance.** `xtask model-roundtrip`, run on the dump, with its output pasted.

## 8. Decisions (2026-12-09)

The vocabularies in §1 were checked at `0ed218c5` (types, flag tables, 25 + 2 tag types, the 21
`EvalMod` lines, the `createMod` argument handling at `ModTools.lua:57-73`).

- **Q1 · Where does the canon codec live?** In `tc_core::canon`, owned by M0-06, which becomes an
  implementation dependency of M1-02. Its consumers are `tc-data`, the engine projection (M1-15),
  `tc-crosscheck` and `tc-datagen`, and engine-side crates may not depend on `tc-crosscheck`. It is
  a module, not `model/wire.rs`, because the format covers more than mods, and not a new crate,
  because `tc-core` must depend on no `tc-` crate.
- **Q2 · Is `Tag` an enum or a struct?** A struct around `TagKind`, because PoB reads `globalLimit`
  and `unscalable` on every tag whatever its type. ADR-0001 §2 is amended.
- **Q3 · Opaque ids before M1-03, and a separate `OutputName`?** Yes to both. `OutputName` already
  has consumers (`PerStat`, `PercentStat`, `StatThreshold`), and reusing `StatId` would merge the
  mod-stat and output-stat namespaces. M1-03 resolves it to `OutStat`.
- **Q4 · Hand-written or generated flags?** Hand-written, checked against the dump both ways. Code
  names them, and the dump check removes the drift risk without codegen.
- **Q5 · Who owns the fail-closed cases?** `sourceSlot` and `sourceSlotNum` (read at
  `CalcSetup.lua:1519`, `:2191`) become an optional typed `Modifier` field in M2-30. `converted` is
  ModDb per-entry state (it changes what `ConvertMod` matches), owned by M1-07. Gapped tags were
  first thought to exist only in runtime-built mods. M2-29 found them in parsed mods too
  (amended 2026-12-15):
  - **Producers** (@ 868135ae): `ModParser.lua:3749-3751` (Doomfletch's "gain … as extra damage
    of each element", slot 1 empty), `:5625` (slots 1 and 2 empty), `:6166`, `:6169`. Runtime:
    `CalcActiveSkill.lua:928-929` and `CalcPerform.lua:1580`, `:1588`. Skill data goes through
    `makeSkillMod` (`Data.lua:58`), which takes the flags explicitly, so it has no gaps.
  - **Readers of the visible tags only** (`ipairs`, or `mod[1]` first): `EvalMod`
    (`ModStore.lua:495`), `calcLocal` (`Item.lua:2603`), the slot filter (`Item.lua:2630`),
    `ScaleAddMod` (`ModStore.lua:84`), `isGlobalEffect` (`CalcActiveSkill.lua:72`), `hasTag`
    (`ModTools.lua:302`) and the aura move (`ModParser.lua:7068`). These read `Modifier::tags`.
    `Item.lua:2718` sets `mod[1]`, which makes the slots up to the next gap visible
    (`Modifier::fill_first_slot`).
  - **Readers of `#mod`**: `compareModParams` (`ModTools.lua:145`, used by `MergeMod`,
    `mergeBuff` and the aura merges), the global-limit loop (`ModStore.lua:1072`), the tree's
    weapon-set loop (`CalcSetup.lua:342`), and `t_insert` (`Item.lua:2720`). The LuaJIT 2.1 of
    the harness image says `#` of a gapped tag list depends on the table's layout, not on its
    contents. Built by `createMod`, `{nil, A}` has length 0, `{nil, A, B}` 3, `{nil, nil, A}` 0
    and `{A, nil, B}` 1. A `pairs` copy of `{nil, A}` has length 2, and one of
    `{nil, nil, A, B}` has length 4. So `Modifier::lua_len` is `None` for a gapped mod. Each
    `#` reader fails closed on one: `MergeMod` and the global limits with `GappedTags`, and the
    tree with an `Unsupported` diagnostic (`tree.gapped_tags`). `unpack(mod)` reads `#mod`
    too: it re-adds a mod's tags in 62 places, each of which must fail closed on a gapped mod
    when ported. They are `CalcOffence.lua` (50: lines 1038-1540), `ModParser.lua:37`, `:40`,
    `:42`, `:7173`, `:7174` and `:7186`, `CalcDefence.lua:1119`, `:1126` and `:1133`,
    `CalcPerform.lua:2234` and `:3577`, and `CalcTriggers.lua:28`. `CalcActiveSkill.lua:421`
    appends with `t_insert` to a copied mod, so it reads `#` as well. Nil-valued stat-map
  templates are their own type in M3-03; `Modifier` never gets a nil value.
- **Q6 · How is the budget passed?** `&mut RequestBudget` on a `Send + Sync`, `&self` trait. Each
  request owns its budget; parallel callers (M6) use one per request.
- **How many tag kinds does M1-02 type?** Only the 7 that M1 evaluates; typing all 27 now is
  machinery ahead of need. The rest are `Deferred`, losslessly, and typed by their consumers: the 14
  `EvalMod` kinds in M2-35 (before M2-06; done, §11), `DisablesItem`, `InSlot` and `SlotNumber` in M2-30,
  `Global` in M2-29, `GlobalEffect` and `IgnoreCond` in M5-02.
- **Which new dependencies?** `thiserror` and `bitflags`. `smallvec` is dropped: tags never grow
  after setup, `Box<[Tag]>` costs nothing for the common tag-less mod, and inline tags would enlarge
  every `Modifier` on the ModDb hot path. It returns only with a criterion result (rust.md).
- **Where does the dump check live?** In `xtask model-roundtrip`: it needs the uncommitted raw dump
  and is dev tooling. Datagen runs the same public conversion, so no shared helper crate.
- **Canon API as landed (M0-06).** `canon::encode` returns `String`, because every value it can
  hold is encodable (crosscheck.md §3.1 escapes control characters), and `CanonKey::Int` holds an
  `IntKey`, an integer already checked to be within ±2^53.
- **What changed from this note during implementation?** PRs a and b became seven PRs (§7), each
  near the 600-line guard. The hand corpus and `model_corpus.rs` moved into PR a, so every PR
  extends it, leaving only the dump check for PR c. The tag module split into
  `tag/{mod,fields,payload}.rs` so the exact-or-fall-back field reader is shared by all payloads.
  The one-or-list enum is the generic `OneOrList<T>` (`One | List`), with `VarSet` and `StatSet` as
  aliases, instead of a separate `VarSet::{One, AnyOf}` and `StatSet`. A limit is the struct
  `Limit { amount, mode }` instead of a tuple. `PerStat` and `PercentStat` fall back on
  `limitNegTotal`, which PoB does not read for them (§2). `ModValue::Mod` is gone: a nested mod is
  the `LuaTable` slot for key `mod`, so a mod as a top-level value, a mod under another key and a
  non-mod under `mod` cannot be built (§2). Every numeric tag field
  (`div`, `base`, `limit`, `threshold`, `thresholdPercent`, `percent`) is a `Number`
  (`Value(f64) | Numeral(Numeral)`), not an `f64`, and `Amount` is `Number | Var`. PoB's parser
  converts only the first capture with `tonumber` (`ModParser.lua:6610`, `:6646`), so a field built
  from a later capture stays the captured Lua string, such as `percent = num` at
  `ModParser.lua:5291-5292`, `div` at `:3116` and `limit` at `:3173`. `EvalMod` converts the string
  where it does arithmetic on it (for example `percent / 100`, `Classes/ModStore.lua:671-672`). The
  dump check found 76 such `PercentStat` tags, which fell back with `UnexpectedShape` before the
  change. A `Numeral` keeps its text and accepts only ASCII digits with an optional fractional
  part, which Lua and Rust both convert, correctly rounded, to the same `f64`; any other string
  still falls back. `globalLimit` stays an `f64`: PoB always sets it from a literal or `tonumber`.
- **How are numeral strings used?** Ten mods at the dump's mod paths (five distinct mods, for
  example `Tree:42680` `FireDamageConvertToChaos` `BASE` `"100"`) have a numeral string as their
  `value`. The model keeps them as `ModValue::Str`, which round-trips. Consumers coerce a numeral
  `Str` mod value, and a `Numeral` tag field, with `Numeral` semantics wherever PoB does arithmetic
  on it, as `ModDBClass:SumInternal` does in `result + mod.value` (`Classes/ModDB.lua:152`, reached
  from `ModStoreClass:Sum`).
- **Is anything else ahead of need?** No. The empty `RequestBudget` keeps the `ModSource` signature
  stable and has no behaviour; `Source` stays a newtype until typed sources meet the rule of three.

## 9. Amendment: M1-03 (typed outputs and interning)

- **`outputs.toml`** (`crates/core/stats/outputs.toml`, schema `outputs.v1`) declares, by PoB
  output key, the scalar families (`actor` or `hand` scope, `numbers` and `flags`, `{dimension}`
  templates), the `SkillDPS` list (insertion order, identity `name`, `count`, `skillPart`,
  optional `trigger`, `skillPart`, `source`), the `MainHand`/`OffHand` keyed collection, the
  closed or open table prefixes (`Minion` included), and the `StatId`/`VarId` names that code
  names as constants. `cargo xtask codegen` writes `crates/core/src/stats/generated.rs`.
- **Ids.** `StatId`, `VarId` and `OutputName` are `usize` ids into one process-wide,
  thread-safe interning table each (`model/intern.rs`), not `u32`: a `usize` cannot run out
  before memory does, so interning never fails. Declared names have fixed ids and constants;
  any other name takes the next id when first seen. Ids are compared and hashed, never ordered.
  Every `OutStat` is the `OutputName` with its id, so `OutputName::out_stat` and
  `From<OutStat>` resolve tag stat names (Q3). `Modifier` shrinks from 120 to 112 bytes.
- **Projection.** `tc_core::stats::Projection` turns typed values into PoB's output table in
  canon form; the engine (M1-15) fills it from its stores. An unset stat is absent, an empty
  hand table or list is PoB's empty table, and a value of the wrong Lua type is
  `Error::OutputKind`.
- **SkillDPS identity is a label.** The identity is `name`, `count`, `trigger`, `skillPart`.
  PoB inserts one entry per Full DPS group, so two entries may share it (the same gem in two
  untriggered groups); entries are compared by index, never matched by identity.
- **Decisions (review of M1-03).**
  - Interning keeps one global table per namespace. Interned names are never freed, and
    `heap_bytes` counts each name's string as if it were new. Amended by note 0007 §5 (M2-07):
    the parser and user-text paths intern through the fallible `intern(name, budget)`, which
    charges the name's bytes to the `RequestBudget` on every call, new name or not. Each
    namespace has a process-wide cap of 2^20 names, and `Error::InternFull` is the one
    history-dependent error. Trusted names keep the infallible, uncharged `from_pob`.
  - M1-15 threads `&mut RequestBudget` through `Projection::set_skill_dps` and `to_canon`.
  - Flag stats (`LifeHasOverride`, `ChaosInoculation`, …) get a second small store,
    `BudgetedMap<OutStat, bool>`, in M1-15. Until then `StageCtx::set_stat` rejects a stat that
    is not a number (`CalcError::NotANumber`).

## 10. Amendment: `actor` on `Condition` tags (PoB pin bump to 1.0)

- **Where it comes from.** For text with "against you" (`actorEnemy`), `parseMod` wraps each mod
  in an `EnemyModifier` LIST and sets `actor = "enemy"` on the first tag of the wrapped mod,
  whatever that tag's type (`ModParser.lua:6999-7002` @ 0ed218c5, `:7100-7103` @ 868135ae4).
  No dump mod at 0ed218c5 has a `Condition` tag first in such a mod. At 868135ae4 one does:
  passive 25823's merged text "50% more Armour from Equipped Boots while you have a Totem Hits
  against you have …" gives `{"actor":"enemy","type":"Condition","var":"HaveTotem"}` as the
  first tag of the `EnemyModifier`'s mod (`Data/ModCache.lua:5283` @ 868135ae4). Before this
  amendment the tag fell back with `UnexpectedShape { field: "actor" }`, which the dump check
  (§6) rejects.
- **How PoB reads it.** `EvalMod`'s `Condition` branch never reads `tag.actor`
  (`Classes/ModStore.lua:742-772`, the same at both pins): the condition is read on the
  evaluating store through `GetCondition(self, …)`, as if `actor` were absent. The config-usage
  scan (`Modules/Calcs.lua:643`, `:704` @ 0ed218c5) ignores it too; only the breakdown label
  reads it (`Classes/CalcBreakdownControl.lua:492` @ 0ed218c5).
- **Decision.** `ConditionTag` gains `actor: Option<ActorLink>`, decoded and encoded under the §2
  rules: an actor string outside `ActorLink` still falls back with `UnexpectedShape`. The ModDb
  rule for `Condition` does not read it, which is PoB's result; this is not an unsupported
  semantic, so it raises no diagnostic. No result at 0ed218c5 changes, because no mod there
  carries the field. `size_of::<Tag>()` is unchanged.

## 11. Amendment: M2-35 (typed payloads for 14 more tag kinds)

M2-35 types `SkillType`, `SkillName`, `SkillId`, `SkillPart`, `SlotName`, `GemTag`, `MonsterTag`,
`BaseFlag`, `ModFlagOr`, `KeywordFlagAnd`, `SocketedIn`, `ItemCondition`, `Limit` and `DistanceRamp`
under the §2 rules. Only `Global` and `GlobalEffect` stay `Deferred` (§8). The code is split into
`tag/skill.rs`, `tag/gear.rs` and `tag/scale.rs`; the hand corpus lines of these kinds are typed.

- **nil `skillType` / `skillId`.** A tag whose table lacks the field leaves PoB's field nil, so no
  skill matches. The payload keeps this as `None`; it is not a fallback.
- **`SkillName` matching.** `NameMatch` (`Exact`, `Partial`, `Transfigured`) replaces the
  `partialMatch` and `includeTransfigured` switches. PoB reads only `includeTransfigured` when both
  are set, so that shape falls back instead of being given a meaning.
- **`AnyOfTag<T>`.** `SkillPart`, `SlotName`, `GemTag` and `MonsterTag` share one payload: a list of
  items and `neg`.
- **Flags.** `ModFlagOr` and `KeywordFlagAnd` read `flags` with the same integer check as the mod
  flags (a whole number in `[0, 2^53]`); anything else falls back.
- **`Limit` and `DistanceRamp`.** `Limit` is an `Amount` (`limit` or `limitVar`) plus `neg`.
  `DistanceRamp` keeps PoB's point order; the ramp is non-empty and each point is exactly two
  numbers, otherwise it falls back.
- **`Sockets`.** `SocketedIn.sockets` is `All` (`"all"`), `Numbered` (a list of socket numbers) or
  `Fewer` (a number: fewer gems of the tag's colour than it are socketed).
- **`ItemCondition` fallbacks.** `allSlots` together with `bothSlots` falls back (`ItemSlots` is
  `One`, `Both` or `All`). `excludeSelf` without `searchCond` falls back, because
  `ItemSearch` owns both. `corruptedCond` is a switch: PoB tests it with `if tag.corruptedCond`
  (`Classes/ModStore.lua:835` @ 868135ae), so `false` means the same as an absent field and falls
  back like any other switch set to `false`.

## 12. Amendment: M2-29 (`Global`)

`Global` (`{ type = "Global" }`, `ModParser.lua` `modTagList["global"]` and the "maximum energy
shield" forms @ 868135ae) carries no field, and no PoB code reads it by type. It matters only
because it is a tag: `Item.lua`'s `calcLocal` takes an item mod as local only when it has no tag
but `InSlot`, so a `Global` tag keeps a mod such as "10% increased Global Physical Damage" off the
item's local values. The payload is `TagKind::Global`, with no data: a `Global` tag with any other
field falls back with `UnexpectedShape`. `EvalMod` has no branch for it, so the ModDb leaves the
mod's value as it is, as before.
