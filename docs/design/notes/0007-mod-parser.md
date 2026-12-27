# 0007 · Mod-line parser: rule engine and handler framework (M2-07, M2-08)

- Status: proposed (revised after review: ties, prefilter, binding drift, globals, retry and
  return details, purity, ModCache, parallel groups, web size, branch split)
- Tasks: PLAN M2-07 and M2-08, with the dump M2-05 must produce for them (§3); consumed by M2-09,
  M2-10, the handler groups M2-11 to M2-23, M2-24, M2-25, M2-29 (parser mode) and M2-34
- Requires: M2-01 (`tc-luapat`), M1-28 (request budget threading), M2-26 (the shared functions
  file and the gems and skills files of `data/`); the L1 runner and acceptance also need M2-03 and
  M2-04
- Binding: ADR-0001 §6, §7 and §8, ADR-0002 §1, §4 and §5, ADR-0003 §6, design note 0001 (§4
  `ModSource`, §9 interning), design note 0005 §4 (size budget), `docs/design/crosscheck.md`
  §8.3, §8.4 (amended here), §9.7 and §15, `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae, `Modules/ModParser.lua`)

- **Entry** (`:7477-7496`). `parseMod(line, 1)`; if it returns a list **and** an `extra` (any
  string, whitespace-only included), the answer is `parseMod(line, 2)`, whatever it is. PoB caches
  by exact line and preloads `Data/ModCache.lua` (`Modules/Main.lua:130`); our cold path has
  neither.
- **`scan(line, list, plain)`** (`:6652-6674`). Lowers the line (LuaJIT `string.lower`, ASCII
  only), runs `lineLower:find(pattern, 1, plain)` for every entry in `pairs()` order, and keeps a
  candidate that starts earlier, or starts equal and ends later, or also ends equal and has a
  longer pattern (`#pattern`, bytes). A full tie keeps whichever `pairs()` visits first, which is
  random per process (crosscheck §15); it can only happen in a pattern-scanned table. It returns
  the value, the line with the match cut out of the **original-case** line, and the first five
  captures, which come from the lowered line.
- **`parseMod`** (`:6679-7110`), in order:
  1. `jewelFuncList`: a capturing pattern that matches, or an exact lowered key, gives a
     `JewelFunc` mod holding a fresh closure;
  2. `unsupportedModList[lineLower]` gives `{}` and the line;
  3. `specialModList`: if the best candidate leaves nothing, a function entry returns
     `f(tonumber(cap[1]), cap[1..5])` (all its return values), a static entry a copy of its list;
  4. `^Added Small Passive Skills also grant: (.+)$` on the original line gives
     `AddToClusterJewelNode`;
  5. a space is appended. `preFlagList` (a function entry is called with the captures);
     `preSkillNameList`; `formList` (no form: `nil` and the line); `modTagList`, and a second
     `modTagList` scan only when the first result, after calling a function entry, is truthy (a
     function entry gets `tonumber(cap[1])` when `cap[1]` holds a digit, else `cap[1]`, then the
     captures); `skillNameList` here for order 2. Then by form: `PEN`, `BASECOST` and `TOTALCOST`
     scan `penTypes`, `baseCostTypes` or `costTypes` (plain; a miss gives `{}` and the line; a hit
     also scans `modNameList`, whose value is discarded but whose match is cut out); `FLAG` scans
     `flagTypes` (patterns) into `formCap[1]` (a miss gives `nil` and the line), then
     `modNameList`; any other form scans `modNameList` (plain). `skillNameList` here for order 1;
     `modFlagList` (plain);
  6. the form's value logic (`:6795-6992`), with early `{}`/`nil` returns;
  7. assembly (`:6994-7108`): flags, keyword flags, tags and `misc` merged from
     `{modName, preFlag, modFlag, modTag, modTag2, skillTag, modExtraTags}` in index order (a
     constructor's array part; later entries win in `misc`), one mod per name, then the
     `addToAura`, `newAura`, `addToMinion`, `addToSkill` and `applyToEnemy` wrappers.
- **Returns.** Every early return after step 5 gives the raw remaining line as `extra`,
  appended space included, even when it is only whitespace (986 of the 998 `extra`s in the
  committed oracle table end in a space). Only the final return applies `line:match("%S") and
  line` (C `isspace`: space, `\t`, `\n`, `\v`, `\f`, `\r`).
- **Mutation.** `DOUBLED` writes `modName[2]` into the `modNameList` entry it matched
  (`:6974-6983`), so PoB's tables can change between lines.
- **Tables** (built at load; counts from the dump at the pin): `formList` `:62` (96 entries, 30
  form names), `modNameList` `:162` (788), `modFlagList` `:982` (209), `preFlagList` `:1199`
  (221, 9 functions), `modTagList` `:1450` (714, 159 functions), `specialModList` `:2322-6389`
  (2,721), wrapped in `^…$` at `:6417-6421` after the keystone loop `:6390`; `suffixTypes`
  `:6429`, `dmgTypes` `:6472`, `penTypes` `:6479`, `resourceTypes` and its regen, degen and cost
  forms `:6487-6532`, `flagTypes` `:6533`, `statusToEffectMap` `:6563`, and the gem-driven
  `skillNameList` (524), `preSkillNameList` (2,248) and `specialModList` entries `:6586-6648`,
  added **after** the wrap (some unanchored, some closures over `skillName`). In all, 7,874
  entries and 1,678 functions. Function bodies read module locals (`gemIdLookup`, `dmgTypes`, …),
  helpers (`mod`, `flag`, `explodeFunc`, `grantedExtraSkill`, `extraSupport`, …, `:2197-2320`) and
  globals (`data.nonDamagingAilmentTypeList`, `data.gemForBaseName`, `data.skills`,
  `data.gems`). `data.nonDamagingAilment` is read 12 times, but only in static table values,
  which are evaluated when the module loads and dumped as values, not in function bodies.

## 2. Crates and dependencies

| Crate | Gains |
|---|---|
| `tc-luapat` | `analyse(pattern, search) -> Result<Shape, PatError>`: the static syntax check, a static depth bound and the pattern's literal runs, built on the matcher's own item parser (§4.2) |
| `tc-core` | budgeted interning (`StatId`/`VarId`/`OutputName::intern(name, budget)`), a per-namespace cap and `Error::InternFull` (note 0001 §9 assigns this to M2-07) |
| `tc-data` | `parser` module: the typed parser tables, locals and globals (§3.2) and `ParserTables::load`; calculates nothing |
| `tc-modparser` | the rule engine, `RustModParser`, `ParseCache`, the handler registry and combinators, and behind feature `oracle-fallback` the `OracleFallback` source |
| roots | parser-mode wiring (§6); `tc-crosscheck` gains the `l1-parser` runner |

`tc-modparser` depends on `tc-core`, `tc-data`, `tc-luapat`, `thiserror` and `aho-corasick`
(§4.2). `cargo xtask deps-check` gains `InternalDepsOnly("tc-modparser", ["tc-core", "tc-canon",
"tc-data", "tc-luapat"])`, so the parser can never reach `tc-moddb` or `tc-engine`; the existing
rules are unchanged. CI gains a step that runs clippy and the tests of `tc-modparser` with
`--features oracle-fallback`, since no workspace build enables it (§6).

## 3. Parser data

### 3.1 What M2-05 dumps (`harness/lua/dump_parser.lua`)

It reaches `parseMod` and `scan` through `debug.getupvalue`, as `gen_l1.lua` does, and writes,
canon nested form, under `.cache/harness/dump_parser/`:

1. **`patterns.jsonl`**, one record `{"list": …, "pattern": …, "value": …}` per entry,
   ascending by list name and then pattern bytes, for: `formList`, `modNameList`, `modFlagList`,
   `preFlagList`, `modTagList`, `specialModList`, `preSkillNameList`, `skillNameList`,
   `suffixTypes`, `penTypes`, `costTypes`, `baseCostTypes`, `flagTypes`, `jewelFuncList`,
   `regenTypes`, `degenTypes`, `dmgTypes`, `statusToEffectMap`, `unsupportedModList`. Patterns
   are the tables' final keys (after the `^…$` wrap and the gem loops). A function value is the
   marker `{"$fn":"Modules/ModParser.lua:<linedefined>","key":"parser:<list>/<pattern>[/<path>]"}`,
   with the pattern and path segments escaped as canon keys (crosscheck §3.2: `~` as `~0`, `/` as
   `~1`), the path naming a function nested in the value (`jewelFuncList`'s `func`).
2. **Function records** (`functions.jsonl`) joining M2-26's functions file, each
   `{key, site, last_line, source_digest, upvalues}`: `last_line` is `lastlinedefined`;
   **`source_digest`** is the first 16 hex digits of the SHA-256 of its source lines
   `linedefined..last_line` with every whitespace run collapsed to one space and the ends trimmed;
   **`upvalues`** are in index order:
   - a string, number or boolean, or a table the closure captured (its name holds other tables in
     other closures), as `{"name": …, "value": …}`, for example `skillName = "Fireball"`;
   - a Lua function as `{"name": …, "value": <$fn marker>}`, the marker of the function's own
     record. A helper every closure shares (the name holds one function wherever it is captured:
     `extraSupport`, `explodeFunc`, `getThreshold`, `mod`, `flag`, …) is keyed
     `local:<name>` and recorded once; any other closure is keyed `<owner key>/upvalue:<name>`,
     such as the `jewelOtherFuncs` entry each radius jewel function wraps as `v`, whose record
     carries its `getSimpleConv` arguments. Records recurse the same way;
   - `nil` as `{"name": …, "nil": true}`;
   - a module local, a dumped list or a C function as `{"name": …}` only.

   At the pin: 1,728 records, the 1,678 functions of the tables, 30 jewel closures and 20 shared
   helpers.
3. **`locals.json`**: every table upvalue of a dumped function that is not itself a dumped table,
   by name (`gemIdLookup`, `triggeredGemIdLookup`, `conquerorList`, …). A local that cannot be
   encoded fails the dump.
4. **`globals.json`** `{"data": …, "reads": …}`: the dump scans the source span of every recorded
   function for `data.<field>` reads. `reads` lists each field with where it is: `dumped` (in
   `data`: `gemForBaseName` and `nonDamagingAilmentTypeList` at the pin), `data_dump` (an M2-26
   file: `gems`, `skills`) or `absent` (a field of a local named `data`, such as a radius jewel
   function's parameter). The detection is **textual**: it would miss `local d = data` or
   `data["x"]`, so the dump fails when a recorded function uses the `data` token other than as
   `data.<field>`, unless its site is on a reviewed list of the sites that declare a `data` of
   their own (a parameter, loop variable or local; 20 at the pin), so a new one fails closed
   (crosscheck §16).

   `gemForBaseName` is filtered to the `… support` names. PoB fills it in `pairs()` order over
   the gems, and two gems may claim one name, so the full table is not reproducible across runs
   (crosscheck §15, PoB nondeterminism); the parser's functions only look up support names. The
   dump keeps those keys and asserts each is claimed by exactly one gem, by `setupGem`'s rule
   (the gem's name, plus ` Support` when its granted effect is a support other than
   `SupportBarrage`, and its `baseTypeName`).
5. **Counts** per list in the dump manifest (`dump-parser-manifest.v0`: `counts` and `files`).

Datagen (M2-05) checks entries ascend without repeats, every `$fn` key names its own list,
pattern and path, every site is in `Modules/ModParser.lua`, every function marker (in the
patterns, the locals and the records' upvalues) matches exactly one record and every record one
marker, every read is where `reads` says (`data_dump` and `absent` fields on reviewed lists), and
the static values decode into the §3.2 types: only `specialModList`, `modTagList` and
`preFlagList` entries may be functions (a `jewelFuncList` entry holds one in its `func`). It
writes the patterns, locals and globals files to `data/pob-<sha8>/parser/` under
content-addressed names and adds the function records to the functions file. The manifest lists
them apart from `files`, in a **`parser`** section `{counts, files}` (`counts` per list), so the
web fetch set, which is `files`, and `GameData::load` skip them until M2-25 switches the web build
to parser mode (§6). The fragment
decoder fails closed on any key outside the ones `parseMod` reads (`flags`, `keywordFlags`,
`tag`, `tagList`, per-mod `[i].tag`/`[i].tagList`, `modSuffix`, `addToAura`, `onlyAddToBanners`,
`newAura`, `newAuraOnlyAllies`, `addToMinion`, `playerTag`, `addToMinionTag`, `playerTagList`,
`addToSkill`, `applyToEnemy`, `actorEnemy`) and an explicit list of inert keys, so a pin bump that
adds a key is reviewed.

**Size.** `patterns.jsonl` is 1,435,025 bytes, 120,903 gzipped; the three parser files are
143,270 bytes gzipped. They carry manifest names with the prefix `parser_`.

### 3.2 Types (`tc_data::parser`)

- `PatternTable<V>`: entries `(Box<str>, V)` ascending by key bytes.
- `Entry<V> = Static(V) | Function(HandlerRef)`;
  `HandlerRef { key, site, last_line, source_digest, upvalues: Box<[Upvalue]> }`,
  `Upvalue { name, value: Captured }`, `Captured = Value(CanonValue) | Nil | Named` (a value or
  function marker, `nil`, or named only). A special whose mod has tags not numbered `1..n`, as
  `mod(name, type, value, nil, tag)` builds (one at the pin,
  `^tornado shot fires an additional secondary projectile$`), loads as a `Static` entry like any
  other: the `Modifier` keeps its tag slots, the empty ones included, as hidden tag slots.
- `Fragment { flags, keyword_flags, tags: TagSpec, misc: Misc }` where
  `TagSpec = None | One(Tag) | List(Box<[Tag]>) | PerMod(Box<[Box<[Tag]>]>)` and `Misc` holds the
  read keys as `Option`s (`Some(false)` kept, because a later `false` overrides an earlier
  `true`). An empty table is `Fragment::default()`, which is still a value (`modTag` truthy).
- `Form`: the 30 form names, a closed enum; an unknown name fails datagen.
- `NameEntry { names: OneOrList<ModName>, fragment: Fragment }` (`modNameList`, `penTypes`, …);
  `FlagType = Name(ModName) | Mod { name, kind, value }`.
- `ParserTables`, one field per list, with `specials: PatternTable<Entry<Box<[Modifier]>>>`,
  `pre_flags` and `mod_tags: PatternTable<Entry<Fragment>>`, lookups as `BTreeMap`, and every
  local and global **typed up front** (`gem_id_lookup`, `non_damaging_ailment_types`, …), and
  `functions`, the parser's function records by key (the table functions, the closures they
  capture and the `local:` helpers), so
  handler groups never edit `tc-data`. `ParserTables::load(manifest, file)` is separate from
  `GameData::load`; it checks per-list counts against `manifest.parser.counts`, binds every
  function marker (entries and upvalues) to its record, and fails closed otherwise.

## 4. Rule engine (`tc-modparser`, M2-07)

### 4.1 Layout

```
src/lib.rs        RustModParser (ModSource), Rules, re-exports      src/error.rs  Error
src/line.rs       LineBuf: original and lowered bytes, spliced together
src/table.rs      CompiledTable<V>: entries, shapes, prefilter automaton
src/scan.rs       scan: candidates, selection, tie rule, captures
src/pipeline.rs   parse_mod(order): steps 1-5 of §1, every early return
src/assemble.rs   fragment merge, mod generation, misc wrappers (step 7)
src/forms/        value logic per Form (step 6): one match over the closed enum
src/driver.rs     the order-1/order-2 retry, budget stage, answer mapping (§4.6)
src/cache.rs      ParseCache (§6)
src/handlers/     framework, combinators, one module per group (§7)
src/fallback.rs   #[cfg(feature = "oracle-fallback")] OracleFallback
```

`Rules::compile(&ParserTables) -> Result<(Rules, BindingReport), Error>` runs once at load: it
analyses every pattern, builds the prefilters and binds every function entry (§7.3). Until the
driver branch makes it public, `Rules` is crate-private in `lib.rs`: one `CompiledTable` per table
`parseMod` scans, each compiled plain or as patterns exactly as PoB's `scan` call reads it, plus
the truthy keys of `unsupportedModList`.
`RustModParser<'a> { rules: &'a Rules, game: &'a GameData, cache: Option<&'a ParseCache> }` is a
borrowed view that roots build per request; `Rules` and the cache are owned by the root.

### 4.2 `analyse` and the prefilter (exact)

`analyse` walks the pattern with the item parser `tc-luapat`'s matcher uses (its set and class
end, escapes and quantifiers are the same code, shared, not re-implemented) and returns:

- **Literal runs.** A Lua pattern has no alternation, so an item without `*`, `-` or `?` must
  appear in every match, and captures are zero-width. A run collects consecutive mandatory
  single-byte literals (a `%x` escape of a non-alphanumeric is its byte); a `^` that is not
  first and a `$` that is not last are literals. A set, a class, `.`, `%b`, `%f` and a
  back-reference end the run; an optional item (`*`, `-`, `?`) ends it and the bytes on either
  side are **never joined**; an item quantified `+` contributes its first byte and ends the run.
  The longest run is the pattern's literal.
- **Depth bound.** The matcher nests one call per recursing item (a capture open or close, an
  item quantified `*`, `+`, `-` or `?`) along any path, so its depth is at most 1 + the number of
  recursing items. `Rules::compile` rejects a pattern whose bound exceeds `MAX_DEPTH`, so `find`
  cannot raise "too complex" at request time.
- **Syntax.** Every statically malformed pattern is rejected, which covers every lazy error Lua
  5.1 can raise; `Rules::compile` fails on one, so `find` cannot raise at request time.

A pattern can only match a line that contains its literal. Each `CompiledTable` holds one
`aho-corasick` automaton over its **unique** literals (plain tables: the whole key), built with
`MatchKind::Standard` and read with `find_overlapping_iter`, so every occurrence of every literal is
reported, nested and overlapping ones included. Each literal maps to the list of patterns that
have it; their indexes go into a bit set, and patterns without a literal are always in it. The
set, read in index order, is exactly the candidate set `scan` would find.

### 4.3 `scan`

Charge, run the automaton over the lowered line, then `find` each candidate in index order (key
order) and keep the best by (start ascending, end descending, pattern length descending). **Tie
rule:** on a full tie the lowest pattern bytes win, and the hit reports `tied`. Crosscheck §8.4
(as amended by this note) scores every such line against the results computed from its full
candidate set. Captures (at most 5, text or position) are copied out before `LineBuf` splices the
match out of both copies; lowering is per byte, so offsets agree. A position capture holds the
number Lua gives, the 1-based position (the matcher's 0-based offset plus one), so a hit's
captures are exactly PoB's `bestCaps`. `select` gives the hit and the span it covers without
cutting (the special-mod step needs "the match covers the whole line"); `scan` is `select` and
the cut. Work is on bytes: a capture or
result that is not UTF-8 is unrepresentable (§4.6), never a panic.

### 4.4 Pipeline, assembly and purity

`parse_mod(line, order)` follows §1 step by step on one `LineBuf`. Each step is a small function,
and the early returns are an enum `Stop { Early(ParseResult) | Unanswered | Failed(Error) }`, every
`Early` carrying the raw remaining line as its `extra`, so every PoB return point is explicit and a whitespace-only
`extra` still triggers the retry. Only the final return trims to `None` by C `isspace`. Assembly
merges fragments in index order exactly as §1.7 and reproduces PoB's truthiness: `modSuffix or
misc.modSuffix or ""` lets an empty `modSuffix` (the `DEGEN` form) hide `misc.modSuffix`, and
`type(t) == "table" and t[i] or t` falls back to the whole table when the element is `nil` or
`false`. Names are interned with the budget. Forms dispatch through one `match` on the closed
`Form` enum: a form PoB fixes is not an extension point. M2-07 lands the pipeline with every form
unanswered (§4.6); M2-09 and M2-10 fill the arms.

**Formed.** Each arm hands assembly a `Formed`: PoB's `modName`, `modType`, `modValue`,
`modSuffix` and `modExtraTags` after the form's branch. `names` borrows the table's list, or owns
a built one (`DOUBLED`); `name_fragment` is the `modName` table's own fields, merged first (`None`
for a string name); `suffix` is `None` for "no suffix", so an empty `DEGEN` suffix still hides
`misc.modSuffix`; `extra_tags` merges last; `default_mod_flag` is what `modFlag or { … }` gives
when no flag phrase matched (the damage and thorns forms). `kinds` and `values` are
`PerMod::All(x)`, one value for every mod, or `PerMod::Each(list)`, PoB's per-mod tables;
`PerMod::at(i)` is `None` where `type(t) == "table" and t[i] or t` would fall back to the whole
table, and such a line is unanswered: no mod holds a table as its type or value. A `nil` value
(`None`, for every mod or for one) leaves the line unanswered too.

`addToAura` with `onlyAddToBanners` tags each `ExtraAuraEffect` mod `{ type = "SkillType",
skillType = SkillType.Banner }`, read from the dumped `SkillType` enum as handlers read it
(`skillType` left out when the enum lacks `Banner`).

**Deferred.** One wrapper case stays unanswered until the model holds it: `applyToEnemy` with
`actorEnemy` when the first tag's type has no `actor` field in the model (PoB writes
`actor = "enemy"` onto any tag table).

**Purity.** `Rules` is shared and immutable: `DOUBLED` builds a new name list instead of writing
into the table entry. The parser therefore answers every line as PoB does with unchanged tables,
which is what the L1 generators record (crosscheck §8.3, "Pure tables").

### 4.5 Values

Static special entries are `Box<[Modifier]>` decoded at load and cloned per answer. Lua number
semantics come from `tc_core::calc::pob_math::lua` (`tonumber`, `floor`); negation is IEEE `-x`
(Lua's unary minus, so `-0` stays `-0`), never `0 - x`. A capture PoB stores unconverted stays a
string (`ModValue::Str`, or a `Numeral` tag field, note 0001 §8).

### 4.6 Answers

| Situation | `parse` returns |
|---|---|
| PoB's answer reproduced, including `nil` lists and `extra` | `Ok(Some(ParseResult))` |
| the chosen entry is an unbound function or a handler whose source changed (§7.3); a `jewelFuncList` line two capturing patterns match, or whose capturing pattern is unbound (§7.6); a form or construct not implemented; a value the model cannot hold (a `nil` mod value, a mod type that is not a string, non-UTF-8 text) | `Ok(None)`: no answer, which callers already turn into a diagnostic (M1-13, M1-17) |
| a point where PoB raises: `tagCap[1]:match` on a `nil` or position capture; `t_insert(modList[i], unpack(modTagList[i]))` with other than exactly one per-mod tag; unary minus or `..` on a value Lua cannot coerce; a Lua runtime error inside a handler | `Ok(None)` |
| budget exhausted; intern namespace full | `Err(tc_core::Error)` |

Selection never skips an unbound candidate: picking another one would be a wrong answer, not a
missing one. PoB raising inside `parseMod` (no `pcall` around any caller) aborts its whole
calculation; answering `None` instead is deliberate, and no L1 record can contain such a line.

## 5. Budget and memory

- `parse` enters stage `"parse"` (restored on return), charges one `ParsedLines` before any work,
  and reserves the `LineBuf` (two copies of the line plus the appended space) once per call.
- Every `scan` charges `Iterations` for the automaton pass (line length) before it starts, one per
  reported literal occurrence, and one per candidate before its `find`; `tc-luapat` charges its
  own steps. Without the prefilter a parse costs about 7,900 patterns × the line length, which no
  default budget could meter; with it, measured in M2-07, a line costs a few thousand steps.
- Each output `Modifier` reserves `size_of` plus `heap_bytes` before it is pushed; `extra` and
  copied captures reserve their bytes. A luapat `Found` is bounded by `MAX_CAPTURES` per call.
- **Interning.** Names built from captures or suffixes go through `intern(name, budget)`, which
  charges the name's bytes on **every** call, new or not, so a request's cost never depends on
  what earlier requests interned (refining note 0001 §9). The namespace cap (2^20 names,
  `Error::InternFull`) is process-wide and is the **one history-dependent exception**: reaching
  it takes a million distinct names across a process's life, each charged to some request, and a
  root that hits it recreates its worker.
- Budget tests parse all 3,348 lines of the committed oracle parse table within
  `BudgetLimits::default()`, natively and on `wasm32-wasip1`, assert the peak memory, and with
  lowered limits assert `BudgetExceeded` in stage `parse` for each counter. If the defaults do not
  hold that corpus with tenfold headroom, the PR raises them and states the measurement.

## 6. Cold path, cache and parser modes

- **Cold.** `RustModParser` with `cache: None` parses every line from the tables. Nothing in
  `tc-modparser` reads oracle data except `OracleFallback`.
- **ModCache.** PoB answers from `ModCache.lua` first; we parse first (ADR-0001 §8). Lines whose
  cached and parsed answers differ (`summary.json` `cache_differs`) carry the parsed answer as
  `uncached` and score `DIVERGENCE` in parser mode when we match it (crosscheck §8.3). At the
  pin the one such line is `5% of Physical Damage from Hits taken as Damage of a Random
  Element`: PoB's `writeLuaTable` saved `num / 3` with `tostring` (14 significant digits). The
  committed oracle has no `uncached`, so its test accepts an answer that equals the oracle after
  that rounding (`testing::through_modcache`) and pins how many lines need it.
- **`ParseCache`** (separately tested): `Mutex<BTreeMap<Box<str>, Cached>>`, capped at 2^16 lines
  and 64 MiB, insert-only (when full it stops inserting, so it never evicts). `Cached` keeps the
  answer, `None` included, and the cold parse's **cost**: what it charged per counter. A hit checks
  that the request can afford the whole cost, charges it, then clones; so a request passes or
  exhausts its budget the same way whether the cache is warm or cold (the reported counter may
  differ). Poisoning is ignored (`PoisonError::into_inner`).
- **`OracleFallback`** (feature `oracle-fallback`): the parser first; when its answer is missing,
  has no list or leaves `extra`, the oracle's answer if it has one, counted in a per-request
  counter that the root turns into one diagnostic (ADR-0001 §8). `tc_modparser::ORACLE_FALLBACK`
  is `cfg!(feature = "oracle-fallback")`.
- **Roots.** `tc-cli` gains `--mods oracle|parser` (default `oracle`); `tc-crosscheck` wires
  `Mode::Parser` to a cold parser and never enables the feature; `tc-wasm` takes a mod-source
  option and keeps `oracle` as default until M2-25. No root enables `oracle-fallback` by default,
  so workspace builds never unify it in; the web build asks for it explicitly when it switches,
  and the same change adds the `parser_` files to its fetch set. Production-mode crosscheck runs
  are out of scope here.
- **Self-test.** A parser-mode L1 run over an injected oracle-only line (in the oracle table only,
  answered by our parser as PoB's "no form") is `FAIL`, and the runner refuses to start when
  `ORACLE_FALLBACK` is true.

## 7. Handler framework (M2-08)

### 7.1 Traits and arguments

```rust
pub trait SpecialHandler: Send + Sync {   // specialModList functions: a whole line to mods
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError>;
}
pub trait FragmentHandler: Send + Sync {  // preFlagList and modTagList functions
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>)
        -> Result<Option<Fragment>, HandlerError>;
}
```

Both have blanket impls for closures, so most handlers are combinator values or short closures.
`Args` holds `first: Arg` (`Nil`, `Number` or `Text`), the function's first parameter as PoB
passes it: `tonumber(cap1)` for specials; for mod tags `tonumber(cap1)` when `cap1` holds a digit,
else its text, and no call at all where `tagCap[1]:match` raises (a `nil` or position capture),
which leaves the line unanswered; `cap1` itself for pre-flags, which PoB calls with
`unpack(cap)` alone. `cap(n)` is the n-th capture as PoB numbers them (a position capture is its
1-based number), so a PoB parameter list `function(num, _, limit)` reads `first()`, `cap(2)`.
The handler returns `ParseResult` itself, which keeps every return shape (`nil`, `nil, name`, a
list); a fragment handler's `None` is `nil`, so no second tag scan follows a `nil` first tag.
`HandlerCx` gives the budget, `&ParserTables` (lookups, locals and globals, typed) and `&GemData`:
`data.skills` and `data.gems` by id, as `Data.lua` leaves them (an additional `Command: {0} `
skill renamed `Command`), which `extraSupport` reads.
`HandlerError::{Request(Error), Lua, Unrepresentable}`: `Request` (the budget, an interning cap)
ends the request, the others leave the line unanswered.

### 7.2 Combinators (`handlers/combinators/`)

M2-08 ships the combinators PLAN names, on a small mod builder:

- **Values:** `num()`, `cap(n)`, `cap_num(n)` with `.neg() .mul(x) .div(x) .floor()`, evaluated
  against `Args`.
- **Mods:** `stat(name)` with `.base/.inc/.more/.max/.chance/.flag/.flag_value/.override/.list`
  `(value)`, `.flags`, `.keyword`, `.source(text)`, `.tag` and `.tags` (more tags after it),
  `.inside_with(wrapper, tags)` (a tagged `LIST` wrapper); `flag(name)` (PoB's `flag`). A value is `num()`, `cap(n)`, `lit(x)` or
  `field(Field)`, a tag field's value, as `0.01 * num` or `firstToUpper(name)` computes it.
- **Tags:** `while_(var)` and `.neg()` (`Condition`), `per(var)` with `.div`, `.limit`,
  `.limit_total` (`Multiplier`).
- **Tag tables:** `Tags::One(fields)` and `Tags::List(&[fields, …])`, a `modTagList` or
  `preFlagList` function returning `{ tag = { … } }` or `{ tagList = { … } }`, each field a `Field`:
  a literal (`Str`, `Strs`, `Num`, `Bool`), the parameter as passed (`Arg(First | Cap(n))`, `nil`
  left out), `Times(x, k)` (Lua arithmetic coercion, raising on `nil`), `ToNumber(x)`,
  `Upper(prefix, x, suffix)` (`prefix .. firstToUpper(x) .. suffix`), `SkillType(name)` or
  `SkillTypeUpper(x)` (`SkillType[firstToUpper(x)]`). The last two read the dumped global
  (`ParserTables::enums`); a name it lacks is `nil`, so the field is left out, as Lua's table
  constructor leaves it out. A mod's one tag can be `skill_type(name)`, the same table.
  `OnEnemy { tags, mod_suffix }` is a tag function's fragment with `applyToEnemy = true` and
  an optional `modSuffix`, as the `^enemies (%a+) by …` preFlags return. `Over(k, x)` is
  `k / x`, `Div(x, k)` is `x / k` and `Quotient(x, y)` is `x / y` of two sources, all with
  the same coercion (a non-finite quotient is unanswered), and `List(&[field, …])` a list constructor of fields, as
  `varList = { "Using" .. firstToUpper(gear) }` builds; the model holds no `nil` element, so one
  leaves the line unanswered. `Concat(&[field, …])` is `..` of string fields (a number is
  unanswered, since Lua's number formatting is not modelled), `Camel(x)` the
  `gsub("^%l", …):gsub(" %l", …):gsub(" ", "")` chain of the buildup functions and `Combine(x)`
  PoB's `combineToUpper`; `stat_field(field)` names a mod from a string field.
  `OverTimes(k, x, y)` is `k / x * y` in that float order (the burst regen's
  `1 / interval * duration`, which `Quotient` would round differently) and `Title(x)` is
  `gsub(" " .. x, "%W%l", upper):sub(2)`, the capitalised curse name. `Stat::wrapper_flags`
  puts flags on an outer wrapper mod, as `mod("EnemyModifier", …, nil, ModFlag.Hit, …)` does.
  `stat_between(a, infix, b)` names a mod `firstToUpper(a) .. infix .. firstToUpper(b)` (as
  `convert` and the conversions build it). `Stat::gapped()` is `mod(name, type, value, nil, tags…)`:
  tag slot 1 stays empty and the tags sit behind it; it is valid only with no source, flags or
  keyword flags, since a numeric flags argument moves `tagStart` and removes the gap.
- **Computed payloads:** `fields([(key, Option<ModValue>)])` (a table literal, `nil` left out),
  `sequence(items)` and `list_mod(name, table, tags, cx)` (a `LIST` mod, charged).
- **Domain:** `convert(from, to, pct)`, `gain_as(from, to, pct)`, `extra_skill(name, level)` (PoB's
  `grantedExtraSkill`, through the typed `gemIdLookup`).

Everything else a group needs (minion and enemy wrappers, PoB's `firstToUpper` and
`combineToUpper`, `explodeFunc`, …) starts as a helper **local to the group's module**, with its
own behaviour reference. M2-24 promotes helpers that several groups grew into `combinators/`,
one family at a time, so no two parallel PRs edit the shared library.

### 7.3 Binding

A handler binds to its PoB key and the fingerprint it was written against: each group module
lists `const BINDINGS: &[Binding]`, built by `Binding::special("^…$", "3f2a…", &handler)`,
`Binding::pre_flag` or `Binding::mod_tag` (the key is `parser:<list>/<pattern>`, the pattern escaped
as in §3.1), so a pattern two lists share needs a binding per list. Closures the gem loop
makes share one site, one digest and differ only by upvalue, so they bind as a **family**:
`g.special_family("^{skillName} fires (%d+) additional arrows?", "…", handler)`, where each `{name}`
is the ASCII-lowered string upvalue `name` of the entry, and the handler receives the upvalues
as the family's instance. At `Rules::compile`, a function entry binds if exactly one key or one
family instantiation equals its key; two matches are `Error::DuplicateBinding`; none leaves it
**unbound**. A binding whose key is absent from the data is **stale**; one whose fingerprint
differs from the data's is **changed** and answers `Ok(None)` until reviewed.

The **fingerprint** of a function is the first 16 hex digits of the sha256 over the canonical
encoding (crosscheck §3.1) of `{ key, source_digest, upvalues }` of every record it reaches
through function upvalues, itself included, one per line in key order (`ParserTables::functions`
holds the `parser:` and `local:` records). Sites and lines stay out, so moving code changes
nothing, while an edit to a shared helper (`local:mod` reaches 175 bindings at the pin) or to a
captured closure or value marks every binding that reaches it changed; a reached record that is
missing does too. A **family fingerprint** hashes the same records with each `{name}` upvalue's
value left out (its name stays): the key pattern with its `{name}` placeholders, the source
digest, every upvalue name and the values of the other upvalues, so the instances differ only by
what becomes their instance and one digest covers them all.

The globals `ModFlag`, `KeywordFlag` and `SkillType` are not upvalues, so no record holds what a
function reads from them. Every binding is written against one more fingerprint, `GLOBALS` in
`handlers/mod.rs`: the first 16 hex digits of the sha256 of every constant of the three tables
(`ParserTables::enums`, from `enums.json`), one `<table>.<name>=<value>` line each in name order.
When it differs, every binding is changed, whichever constants its function reads. A
committed-data test also asserts that `tc_core`'s `ModFlags` and `KeywordFlags` equal the dumped
tables both ways, masks included, since handlers build flags from those constants.

Covered: a function's own source, its upvalue values, every record it reaches through function
upvalues, and the three enum tables. Not covered: other globals (`data`, whose fields the parser
reads are dumped and typed in §3.2 and compared by the committed-data tests, and the Lua and PoB
libraries: `string`, `math`, `table`, `tonumber`, `pairs`), and functions a body reaches other
than through an upvalue (a global function such as `copyTable`); a pin bump that changes them is
caught only by the L1 and oracle comparisons.

`BindingReport` lists unbound, stale and changed keys; the committed-data test fails on any stale
or changed key, so a pin bump that edits a handler's Lua is reviewed like a removed one. Sites
(line numbers) never bind; they only assign sections (§7.5).

### 7.4 Groups, and how they work in parallel

`handlers/mod.rs` holds one static list, `GROUPS`, created complete by M2-08 with an empty
module per group. Each group claims a contiguous range of `parser_sections.toml` sections by the
**index** of its first and last section (titles repeat: "Chronomancer" appears twice), stating
the expected titles at both ends; a test checks the titles and that the claims tile every section
once.

| Task | Module | Sections at the pin (indexes from 0) |
|---|---|---|
| M2-10 | `fragments` | `preFlagList` and `modTagList` functions |
| M2-11 | `explode_keystones` | 0–2: Explode mods … Legacy support |
| M2-12 | `masteries` | 3–7: Masteries … Leech Related |
| M2-13 | `ascendancy_a` | 8–19: Amazon … Elementalist |
| M2-14 | `ascendancy_b` | 20–36: Three Dragons … Warrior - Smith of Kitava |
| M2-15 | `ascendancy_c` | 37–51: Silks of Veneration … Druid -- Oracle |
| M2-16 | `item_skill` | 52–58: Item local modifiers … Self hit dmg |
| M2-17 | `extra_skill_conversion_crit` | 59–61: Extra skill/support … Crit |
| M2-18 | `ailments` | 62–63: Generic Ailments … Elemental Ailments |
| M2-19 | `bleed_poison_deflection` | 64–68: Bleed … Suppression / deflection |
| M2-20 | `buffs` | 69: Buffs/debuffs |
| M2-21 | `traps_minions` | 70–74: Traps, Mines … Minions |
| M2-22 | `projectiles_defences` | 75–78: Projectiles … Defences |
| M2-23 | `remaining` | 79–91: Knockback … handled in item parsing, and functions defined after the table |

A group PR touches only its module, its tests and its report file (§7.5). It never edits
`known-divergences.toml`: ties and ModCache differences are scored from the records themselves
(crosscheck §8.3, §8.4), and any other divergence entry is added by the closure waves M2-24 and
M2-25 only, one PR at a time.

### 7.5 Unbound-key report

As built, the files hold counts instead of key lists, and `--list` prints the keys; see note
0017 §2.

`cargo xtask parser-handlers [--check]` (through `tc_crosscheck::parser_coverage`) writes
`tests/crosscheck/meta/parser_handlers/<module>.toml` (schema `parser-handlers.v1`): the group's
sections and its bound, unbound and changed function keys, each with its digest. A function
belongs to the section whose line range holds its **site** (`linedefined`); a site outside every
section belongs to `remaining`. The `parser:` keys of the shared functions file are accounted for
here, not in M3-03's `known-unported.toml`, which covers the `skill:` keys. One file per group
keeps parallel PRs free of conflicts; `--check` runs with the other freshness checks. A group's
slice is the L1 records whose `special_pattern` is one of its function entries; static special
entries are M2-07's acceptance.

### 7.6 Radius jewel functions (`jewel.rs`, `handlers/radius_jewels.rs`)

`parseMod` first tries every `jewelFuncList` pattern in `pairs()` order and takes the first that
matches with a capture, answering `{ mod("JewelFunc", "LIST", { func = f(cap1, …, cap5), type })
}`; failing that, an entry whose key is the lowered line answers with the entry itself, `func`
uncalled. The parser answers with `ModValue::JewelFunc { kind, stage, entry, site }` (note 0001):
`stage` is `Entry`, or `Called` with the five arguments PoB passed (`nil` past the pattern's
captures). A line two capturing patterns match is unanswered, since PoB's choice depends on
`pairs()` order.

- **Entry.** Nothing runs, so the site is the dumped function's and no binding is needed.
- **Called.** PoB runs the entry's function at parse time, so a `Binding::jewel(pattern, digest,
  returns)` states that it returns a closure defined at `returns` without raising for any capture
  of its pattern; the digest covers the function and what it reaches (§7.3). An unbound or changed
  function leaves the line unanswered; so does a capture the model cannot pass (a position, text
  that is not UTF-8). At the pin 23 of the 24 capturing entries are bound: the 17 `Other` ones,
  whose wrapper returns the closure at line 7456, and six `Threshold` ones, which return
  `getThreshold`'s closure at line 7358. The seventh `Threshold` entry multiplies a `[%d%.]+`
  capture, which raises on text like `1.2.3`, and stays unbound.
- **Comparison.** Crosscheck §9.3 compares the closure by site and `type`; the captures are
  invisible to L1, so each site has a unit test pinning them against a trace of PoB, and M5-20's
  L2/L3 check owes the rest. `bindings` L1 lines (crosscheck §8.3) reach every bound function.

## 8. WASM, size and determinism

`Rules`, the cache and handlers are `Send + Sync`, use no time, randomness, threads or I/O, and
build from bytes. Registries and lookups are `BTreeMap`s; table order is key order. Compile time
and the size of `Rules` are measured on `wasm32` in M2-07. `tc-wasm` already links
`tc-modparser`, so the engine and every handler count against the CI budget of 3,000,000 bytes
gzipped for `tc_wasm.wasm` (note 0005 §4); each PR from the roots branch on states the gzipped
size in its description. The parser data stays out of the web fetch set until M2-25 (§3.1). A
fuzz target (`modparser_parse`) feeds arbitrary lines to the committed rules under a small
budget: no panic, bounded work.

## 9. Tests (none needs PoB)

- **Unit.** `analyse` per construct (each run-ending rule, no joining across optional items,
  mid-pattern `^` and non-final `$` as literals, the depth bound); `LineBuf` splicing and
  lowering; `scan` selection on hand tables, each rule and the tie rule; each pipeline step and
  early return with its raw `extra`; the `PEN`/`BASECOST`/`TOTALCOST` and `FLAG` paths; the
  second tag scan; fragment merge order, `misc` overrides and the truthiness idioms; each
  wrapper; the retry rule, whitespace-only `extra` included; every row of §4.6; purity (tables
  unchanged after a `DOUBLED` line); binding (key, family, duplicate, stale, changed); each
  combinator against the PoB code it replaces.
- **Hand tables.** `crates/modparser/tests/data/tables/*.jsonl`: a few entries per list in the
  §3.1 schema, with expectations derived from the behaviour reference.
- **Property** (seeded, ≥ 1,000 cases): prefiltered `scan` equals an unfiltered reference scan,
  on lines built from table literals (overlapping and nested ones included) and noise; a pattern
  that matches contains its literal; cached and cold parsers give equal answers and equal budget
  outcomes over interleaved repeats.
- **Committed data.** `Rules::compile` succeeds, counts equal the manifest, zero stale or changed
  bindings; every bound function runs, in the pass that answers, on at least one oracle line the
  parser answers as PoB does with a non-empty mod list, so its result is in the answer (`bindings` lines, crosscheck §8.3, cover those no other line
  reaches), save an allowlist that gives each exception its reason.
- **Budget** (§5) native and WASM; **coverage** floors of 90% on `driver.rs` and `scan.rs`
  (`coverage_check` gains per-file floors).
- **L1.** `cargo xtask crosscheck run --kind l1-parser [--target wasm32]` scores the M2-03 and
  M2-04 records overall, by form, by group slice and by synthetic case, applying `tie_results` and
  `uncached`. Joining the gate's kinds is a separate step.

## 10. Branches (each under 600 changed lines; generated data exempt; names indicative)

| # | Branch | Deps | Content |
|---|---|---|---|
| 1 | `m2-05a-dump-parser` | — | `dump_parser.lua` (§3.1: patterns, upvalues, digests, locals, `data` reads), docker test |
| 2 | `m2-05b-parser-datagen` | 1, M2-26 | datagen checks and files, functions records, manifest, regenerated `data/` |
| 3 | `m2-05c-parser-fragments` | 2 | `Fragment`, `TagSpec`, `Misc`, `Form`, `NameEntry`, `FlagType` and their decoders |
| 4 | `m2-05d-parser-tables` | 3 | `ParserTables::load`, every local and global typed, committed test |
| 5 | `m2-07a-intern-budget` | — | budgeted interning, caps, `Error::InternFull` |
| 6 | `m2-07b-luapat-analyse` | M2-01 | `analyse` on the shared item parser, its unit and property tests |
| 7 | `m2-07c-scan` | 6 | `LineBuf`, `CompiledTable`, `aho-corasick`, `scan`, reference-scan property |
| 8 | `m2-07d-pipeline` | 4, 5, 7 | `pipeline`: steps 1-5, early returns, `forms` skeleton, hand tables |
| 8b | `m2-07d2-retry` | 8 | the order-1/order-2 retry (`driver::parse_line`), the committed oracle-equivalence test |
| 9 | `m2-07e-assemble` | 8b | `assemble`: merge, idioms, generation, purity, the numeric and cost forms |
| 9a | `m2-09a-forms-suffix` | 9 | the suffix, regen, degen and flag forms |
| 9b | `m2-07e2-wrappers` | 9a | the `misc` wrappers (`addToAura`, `newAura`, minion, skill and enemy mods) |
| 9c | `m2-09b-forms-damage` | 9b | the damage, thorns and doubled forms |
| 9d | `m2-09c-forms-immune` | 9c | the `IMMUNE` form |
| 10 | `m2-07f-driver` | 9 | budget stage, `RustModParser`, `Rules::compile` (all functions unbound), answers, deps rule |
| 11 | `m2-07g-budget` | 10 | native budget tests, fuzz target, per-file coverage floors |
| 12 | `m2-07h-cache` | 10 | `ParseCache`, cost replay, equivalence property |
| 13 | `m2-07i-roots` | 10 | root wiring, `oracle-fallback`, `OracleFallback`, feature CI step, `parser_` fetch filter, self-test |
| 14 | `m2-07j-l1-runner` | 13, M2-03, M2-04 | `l1-parser` runner with `tie_results` and `uncached`, WASM budget run |
| 15 | `m2-08a-handlers` | 9d | traits, `Args`, `HandlerCx`, registry, binding with digests, `GROUPS` with every module, the handler calls in the pipeline |
| 15b | `m2-08a2-first-handlers` | 15 | `grants skill`, the first `PerStat` tags; special handlers charge their mods |
| 16 | `m2-08b-combinators-core` | 15b | `num`, `stat`, `while_`, `global` and `Mods`, with the 55 `function(num) return { mod(…) } end` specials the oracle reaches (`flag` and `per` follow with their first users) |
| 16a | `m2-10a-fragments-tags` | 16 | `Tags` and `Field`, with the 38 tag-table `preFlagList` and `modTagList` functions the oracle reaches |
| 16b | `m2-08c-helper-digests` | 16a | `ParserTables::functions` and `enums`, fingerprints over the reached records and the globals |
| 16c | `m2-08d-combinators-domain` | 16b | `stat_upper`, `.inside` wrappers, the `Upper` tag field; 29 more bindings |
| 16d | `m2-24a-todo-report` | 16c | ignored test: L1 answered/agree totals, `.cache/parser-todo/todo.jsonl` ranked by blocking function and group |
| 16e | `m2-08e-skill-types` | 16d | `SkillType` tag fields from the dumped enums; 15 specials and 1 `modTagList` binding |
| 16f | `m2-10b-enemy-preflags` | 16e | `OnEnemy` and the four `^enemies … ` preFlags; `parseLeechRateMod` and its four specials |
| 16g | `m2-10c-fragment-modtags` | 16f | `Over` and `List` tag fields; the 29 `modTagList` functions the L1 corpus reaches |
| 16h | `m2-12a-leech-masteries` | 16g | `.max`, `.chance`, `.flag` on a mod name; 11 leech, armour-defence and inversion specials |
| 16i | `m2-13a-ascendancies` | 16h | `.tags`, `.inside_with`, `.flag_value`, `.list`, `field(…)`, the `Div` field; 17 M2-13/14/15 specials |
| 16j | `m2-18a-ailments-minions` | 16i | `.keyword`, `stat_field`, the `Concat`, `Camel` and `Combine` fields; 23 M2-18/19/21 specials and one M2-14 |
| 16k | `m2-12b-armour-sources` | 16j | `.source` on a mod; the two armour-mastery specials that carry one |
| 16l | `m2-24b-lua-coercion` | 16k | `Arg::to_number`, the one `tonumber` coercion every field and value shares; no answer changes |
| 16m | `m2-24c-binding-lines` | 16l, M2-04 | `bindings` L1 lines for the bound functions no oracle line reached, checked in PoB; the committed test that every bound function runs on an oracle line answered as PoB does |
| 16n | `m2-14b-unholy-might` | 16m | the Unholy Might special through a local `WrapperEntry` (a wrapper table's extra entry) |
| 16o | `m2-24c-modcache-divergence` | 16n | the random-element special; the oracle test scores its ModCache rounding |
| 16p | `m2-24d-banner-auras` | 16o | `onlyAddToBanners` tags its `ExtraAuraEffect` mods with `SkillType.Banner` |
| 16q | `m2-24e-jewel-value` | 16p | `ModValue::JewelFunc`, its canon projection and heap bound |
| 16r | `m2-24f-merge-binding-lines` | 16q | the binding-line oracle under the stack; both tests accept a ModCache-rounded answer |
| 16s | `m2-24g-jewel-bindings` | 16r | `JewelFunc` answers (§7.6) and 23 `Binding::jewel`s; L1 scoring compares a closure by site (crosscheck §9.3) |
| 16t | `m2-24h-jewel-binding-lines` | 16s | `bindings` L1 lines for the 23 jewel functions, checked in PoB; the reach test and the oracle test over `JewelFunc` answers |
| 16u | `m2-17a-granted-skills` | 16t | `fields`, `sequence`, `list_mod`; `grants skill: level n`, `GemProperty`; `bindings` lines for it and `extraSupport` |
| 16v | `m2-17b-extra-support` | 16u | `GemData` in `HandlerCx`; `extraSupport` (socketed, equipped) |
| 16w | `m2-24i-remaining-binding-lines` | 16v | `bindings` L1 lines for the 117 M2-23, M2-22, M2-20 and M2-11 specials no oracle line reached, checked in PoB |
| 16x | `m2-23c-remaining-bindings` | 16w | the `Table` and `GemId` fields, a list or table field as a mod value, `.inside_table` (a wrapper with fields); 48 M2-23 specials |
| 16y | `m2-23d-remaining-custom` | 16x | the computed M2-23 specials: conquered jewels, cooldown uses by skill type, poise, reserved resources, empowered attacks, Facebreaker |
| 16z | `m2-22b-projectiles-defences` | 16y | 33 M2-22 projectile, recovery and defence specials, the arrow `DistanceRamp` among them |
| 16aa | `m2-20b-buffs` | 16z | 25 M2-20 buff and debuff specials: abyssal wasting, exposure, resource thresholds, allied auras, lucky damage |
| 16ab | `m2-11b-explode-keystones` | 16aa | 28 M2-11 explode and keystone specials (`explodeFunc`, conversions, base durations); the storm and plant special's `skillTypeList` |
| 17 | `m2-08c-combinators-domain` | 16 | `convert`, `gain_as`, `extra_skill` |
| 18 | `m2-08d-report` | 15, 14 | `parser-handlers` report, per-group files, group slices in the runner |

Parallel: 1, 5 and 6 start together; 7 runs beside 2 to 4; after 10, branches 11, 12, 13 and 15
run beside each other; 16 and 17 follow 15; 18 follows 14 and 15. M2-09 starts after 10. M2-10
starts after M2-09, 17 and 18; the 13 groups start after 17 and 18, all in parallel.

## 11. Decisions

- **Where do the typed tables live?** In `tc-data` (ADR-0002: data through `tc-data`), all locals
  and globals typed up front; semantics in `tc-modparser`.
- **How are closures with captured data bound?** By key, or as a family checked against the dumped
  upvalues, each with the source digest it was written against; line numbers never bind.
- **What does an unimplemented, changed or raising entry answer?** `Ok(None)`: the port's "no
  answer", so the walk, diagnostics and the fallback work unchanged, and parser mode counts it as
  a failure.
- **Why a prefilter and a new crate?** Unfiltered scans cannot be metered within any sane budget
  (§5); the filter is exact by construction; `aho-corasick` is mature, permissively licensed and
  WASM-safe. Rejected: per-pattern substring search (unmetered O(patterns × length)), a custom
  n-gram index (re-implements the crate), leftmost-first matching (misses overlapping literals).
- **Ties.** Lowest pattern bytes win; every full-tie line is a known divergence with allowed
  results computed from its candidate set (crosscheck §8.4, amended here). Observing PoB over a
  few runs is rejected: its choice is random per process.
- **Purity.** The parser never mutates its tables; PoB's in-place `DOUBLED` write is excluded from
  the corpus by the generators' snapshot check.
- **ModCache.** Parser first, as ADR-0001 §8 ships; lines where PoB's cache differs from its own
  parse score `DIVERGENCE` against `uncached`.
- **Acceptance split.** M2-07's synthetic acceptance counts no-match cases and ties among static
  entries; retry and form-dependent synthetic cases are measured from M2-09 on and meet their
  target in M2-25 (PLAN amended). Retry and ties are unit-tested on hand tables in M2-07.
- **Interning cost.** Charged on every call (§5); the cache replays costs; the process-wide intern
  cap is the one documented history-dependent exception.
- **Default mod source.** Oracle in every root until M2-25 reaches its L1 targets; then the web
  build switches to parser with `oracle-fallback` and fetches the `parser_` files.
- **Deferred.** Running `JewelFunc` closures in the tree pass, and the L2/L3 check of their
  captures (M5-20); production-mode crosscheck runs; `l1-parser` in the gate's kinds.
