# 0007 · Mod-line parser: rule engine and handler framework (M2-07, M2-08)

- Status: proposed
- Tasks: PLAN M2-07 and M2-08, with the dump M2-05 must produce for them (§3); consumed by M2-09,
  M2-10, the handler groups M2-11 to M2-23, M2-24, M2-25, M2-29 (parser mode) and M2-34
- Requires: M2-01 (`tc-luapat`), M1-28 (request budget threading), M2-26 (the shared functions
  file of `data/`)
- Binding: ADR-0001 §6, §7 and §8, ADR-0002 §1, §4 and §5, ADR-0003 §6, design note 0001 (§4
  `ModSource`, §9 interning), `docs/design/crosscheck.md` §8.3, §8.4, §9.7 and §15,
  `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae, `Modules/ModParser.lua`)

- **Entry** (`:7477-7496`). `parseMod(line, 1)`; if it returns a list **and** an `extra`, the
  answer is `parseMod(line, 2)`, whatever it is. PoB caches by exact line and preloads
  `Data/ModCache.lua` (`Modules/Main.lua:130`); our cold path has neither.
- **`scan(line, list, plain)`** (`:6652-6674`). Lowers the line (LuaJIT `string.lower`, ASCII
  only), runs `lineLower:find(pattern, 1, plain)` for every entry in `pairs()` order, and keeps a
  candidate that starts earlier, or starts equal and ends later, or also ends equal and has a
  longer pattern (`#pattern`, bytes). A full tie keeps whichever `pairs()` visits first, which
  varies between processes (crosscheck §15). It returns the value, the line with the match cut
  out of the **original-case** line, and the first five captures, which come from the lowered line.
- **`parseMod`** (`:6679-7110`), in order:
  1. `jewelFuncList`: a capturing pattern that matches, or an exact lowered key, gives a
     `JewelFunc` mod holding a fresh closure;
  2. `unsupportedModList[lineLower]` gives `{}` and the line;
  3. `specialModList`: if the best candidate leaves nothing, a function entry returns
     `f(tonumber(cap[1]), cap[1..5])` (all its return values), a static entry a copy of its list;
  4. `^Added Small Passive Skills also grant: (.+)$` on the original line gives
     `AddToClusterJewelNode`;
  5. a space is appended; `preFlagList` (a function entry is called with the captures);
     `preSkillNameList`; `formList` (no form: `nil` and the line); `modTagList` twice (a function
     entry gets `tonumber(cap[1])` when `cap[1]` holds a digit, else `cap[1]`, then the captures);
     `skillNameList` here for order 2; `modNameList` (plain), or the form's own table (`penTypes`,
     `baseCostTypes`, `costTypes`, `flagTypes`); `skillNameList` here for order 1; `modFlagList`
     (plain);
  6. the form's value logic (`:6795-6992`), with early `{}`/`nil` returns;
  7. assembly (`:6994-7108`): flags, keyword flags, tags and `misc` merged from
     `{modName, preFlag, modFlag, modTag, modTag2, skillTag, modExtraTags}` in index order (a
     constructor's array part; later entries win in `misc`), one mod per name, then the
     `addToAura`, `newAura`, `addToMinion`, `addToSkill` and `applyToEnemy` wrappers;
     `extra` is the remainder if it has a non-space byte.
- **Tables** (built at load): `formList` `:62` (30 form names), `modNameList` `:162`,
  `modFlagList` `:982`, `preFlagList` `:1199` (9 functions), `modTagList` `:1450` (159
  functions), `specialModList` `:2322-6389` (about 1,050 functions), wrapped in `^…$` at
  `:6417-6421` after the keystone loop `:6390`; `suffixTypes` `:6429`, `dmgTypes` `:6472`,
  `penTypes` `:6479`, `resourceTypes` and its regen, degen and cost forms `:6487-6532`,
  `flagTypes` `:6533`, `statusToEffectMap` `:6563`, and the gem-driven `skillNameList`,
  `preSkillNameList` and `specialModList` entries `:6586-6648`, added **after** the wrap (some
  unanchored, some closures over `skillName`). Function entries read module locals
  (`gemIdLookup`, `dmgTypes`, …) and helpers (`mod`, `flag`, `explodeFunc`,
  `grantedExtraSkill`, …, `:2197-2320`).

## 2. Crates and dependencies

| Crate | Gains |
|---|---|
| `tc-luapat` | `analyse(pattern, search) -> Result<Shape, PatError>`: the static syntax check and the pattern's shape (anchored, longest mandatory literal), §4.2 |
| `tc-core` | budgeted interning (`StatId`/`VarId`/`OutputName::intern(name, budget)`), a per-namespace cap and `Error::InternFull` (note 0001 §9 assigns this to M2-07) |
| `tc-data` | `parser` module: the typed parser tables (§3.2) and `ParserTables::load`; calculates nothing |
| `tc-modparser` | the rule engine, `RustModParser`, `ParseCache`, the handler registry and combinators, and behind feature `oracle-fallback` the `OracleFallback` source |
| roots | parser-mode wiring (§6); `tc-crosscheck` gains the `l1-parser` runner |

`tc-modparser` depends on `tc-core`, `tc-data`, `tc-luapat`, `thiserror` and `aho-corasick`
(§4.2). `cargo xtask deps-check` gains `InternalDepsOnly("tc-modparser", ["tc-core", "tc-canon",
"tc-data", "tc-luapat"])`, so the parser can never reach `tc-moddb` or `tc-engine`; the existing
rules (`OnlyUsedBy` for `tc-modparser` and `tc-luapat`, engine and item never reach the parser)
are unchanged.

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
   marker
   `{"$fn":"Modules/ModParser.lua:<linedefined>","key":"parser:<list>/<pattern>[/<path>]"}`, the
   path naming a function nested in the value (`jewelFuncList`'s `func`). No pattern contains `/`
   at the pin; datagen rejects one that does, so keys stay unambiguous.
2. **Function records** joining M2-26's functions file, each with its **upvalues**: a string,
   number or boolean upvalue as `{"name": …, "value": …}`, a table or function upvalue as
   `{"name": …}` only (for example `skillName = "Fireball"`, then `mod`).
3. **`locals.json`**: every table upvalue of a dumped function that is not itself a dumped
   table, by name (`gemIdLookup`, `triggeredGemIdLookup`, `conquerorList`, …). A local that cannot
   be encoded fails the dump.
4. **Counts** per table in the dump manifest (`specialModList` 2,542 at the pin).

Datagen (M2-05) checks entries ascend without repeats, every `$fn` key names its own list,
pattern and path, every site is in `Modules/ModParser.lua`, and the static values decode into the
§3.2 types; it writes the patterns and locals files to `data/pob-<sha8>/` under content-addressed
names and lists them, with per-list counts, in the manifest. The fragment decoder fails closed on
any key outside the ones `parseMod` reads (`flags`, `keywordFlags`, `tag`, `tagList`, per-mod
`[i].tag`/`[i].tagList`, `modSuffix`, `addToAura`, `onlyAddToBanners`, `newAura`,
`newAuraOnlyAllies`, `addToMinion`, `playerTag`, `addToMinionTag`, `playerTagList`, `addToSkill`,
`applyToEnemy`, `actorEnemy`) and an explicit list of inert keys, so a pin bump that adds a key is
reviewed.

### 3.2 Types (`tc_data::parser`)

- `PatternTable<V>`: entries `(Box<str>, V)` ascending by key bytes.
- `Entry<V> = Static(V) | Function(HandlerRef)`; `HandlerRef { key: FnKey, site: Site,
  upvalues: Box<[Upvalue]> }`.
- `Fragment { flags, keyword_flags, tags: TagSpec, misc: Misc }` where
  `TagSpec = None | One(Tag) | List(Box<[Tag]>) | PerMod(Box<[Box<[Tag]>]>)` and `Misc` holds the
  read keys as `Option`s (`Some(false)` kept, because a later `false` overrides an earlier
  `true`). An empty table is `Fragment::default()`, which is still a value (`modTag` truthy).
- `Form`: the 30 form names, a closed enum; an unknown name fails datagen.
- `NameEntry { names: OneOrList<ModName>, fragment: Fragment }` (`modNameList`, `penTypes`, …);
  `FlagType = Name(ModName) | Mod { name, kind, value }`.
- `ParserTables`, one field per table, with `specials: PatternTable<Entry<Box<[Modifier]>>>`,
  `pre_flags` and `mod_tags: PatternTable<Entry<Fragment>>`, lookups as `BTreeMap`, and `locals`
  as canon values until a handler group types the one it reads (note 0001's rule).
  `ParserTables::load(manifest, file)` is separate from `GameData::load`, so oracle-only roots do
  not pay for it.

## 4. Rule engine (`tc-modparser`, M2-07)

### 4.1 Layout

```
src/lib.rs        RustModParser (ModSource), Rules, re-exports      src/error.rs  Error
src/line.rs       LineBuf: original and lowered bytes, spliced together
src/table.rs      CompiledTable<V>: entries, shapes, prefilter automaton
src/scan.rs       scan: candidates, selection, tie rule, captures
src/pipeline.rs   parse_mod(order): steps 1-5 of §1
src/assemble.rs   fragment merge, mod generation, misc wrappers (step 7)
src/forms/        value logic per Form (step 6): one match over the closed enum
src/driver.rs     the order-1/order-2 retry, budget stage, answer mapping (§4.6)
src/cache.rs      ParseCache (§6)
src/handlers/     framework, combinators, one module per group (§7)
src/fallback.rs   #[cfg(feature = "oracle-fallback")] OracleFallback
```

`Rules::compile(&ParserTables) -> Result<(Rules, BindingReport), Error>` runs once at load: it
analyses every pattern, builds the prefilters and binds every function entry (§7.3).
`RustModParser<'a> { rules: &'a Rules, game: &'a GameData, cache: Option<&'a ParseCache> }` is a
borrowed view that roots build per request; `Rules` and the cache are owned by the root.

### 4.2 Prefilter (exact)

A Lua pattern has no alternation, and only `*`, `-` and `?` make an item optional, so every
single-character item without those quantifiers is mandatory and captures are zero-width.
`tc_luapat::analyse` returns the longest run of consecutive mandatory literal bytes (escapes
`%x` of non-alphanumerics unescaped; a set, a class, `.`, `%b`, `%f` or a back-reference ends a
run; an item quantified `+` ends a run after its first byte) and whether the pattern is anchored.
A pattern can only match a line that contains its literal, so filtering candidates by literal
gives exactly the candidate set `scan` would find. Each `CompiledTable` holds one
`aho-corasick` automaton over its literals (plain tables: the whole key) and an "always" list of
patterns without a literal. `analyse` also rejects every statically malformed pattern, which is
all Lua 5.1 lazy errors can be; `Rules::compile` fails on one, so `find` cannot raise at request
time.

### 4.3 `scan`

Charge, run the automaton over the lowered line, then `find` each candidate (ascending table
order, which is key order) and keep the best by (start ascending, end descending, pattern length
descending). **Tie rule:** on a full tie the first in key order wins (lowest key bytes). PoB's
choice there is per-process (crosscheck §8.4); L1 records it as `order_dependent` or a known
divergence, and the scanner reports `tied` on the hit so tests and the L1 runner can count them.
Captures (at most 5, text or position) are copied out before `LineBuf` splices the match out of
both copies; lowering is per byte, so offsets agree. Work is on bytes: a capture or result that is
not UTF-8 is unrepresentable (§4.6), never a panic.

### 4.4 Pipeline and assembly

`parse_mod(line, order)` follows §1 step by step on one `LineBuf`; each step is a small function,
and the early returns are an enum `Early { NoList(extra) | Empty(extra) | Mods(..) }` so every
PoB return point is explicit. Assembly merges fragments in index order exactly as §1.7, then
builds `Modifier`s (`name .. suffix` interned with the budget) and applies the first matching
`misc` wrapper. Forms dispatch through one `match` on the closed `Form` enum: a form PoB fixes is
not an extension point. M2-07 lands the pipeline with every form answering "unrepresentable"
(§4.6); M2-09 and M2-10 fill the arms.

### 4.5 Values

Static special entries are `Box<[Modifier]>` decoded at load and cloned per answer. Lua number
semantics come from `tc_core::calc::pob_math::lua` (`tonumber`, `floor`); negation is IEEE `-x`
(Lua's unary minus, so `-0` stays `-0`), never `0 - x`. A capture PoB stores unconverted stays a
string (`ModValue::Str`, or a `Numeral` tag field, note 0001 §8).

### 4.6 Answers

| Situation | `parse` returns |
|---|---|
| PoB's answer reproduced, including `nil` lists and `extra` | `Ok(Some(ParseResult))` |
| the chosen entry is an unbound function; a `jewelFuncList` line (radius jewels, M5-20); a form or construct not implemented; a value the model cannot hold (a `nil` mod value, gapped tags, non-UTF-8 text); a handler that would raise a Lua error | `Ok(None)`: no answer, which callers already turn into a diagnostic (M1-13, M1-17) |
| budget exhausted; intern namespace full | `Err(tc_core::Error)` |

Selection never skips an unbound candidate: picking another one would be a wrong answer, not a
missing one. PoB raising inside `parseMod` (no `pcall` around any caller) would abort its whole
calculation; answering `None` instead is deliberate, and no L1 record can contain such a line.

## 5. Budget and memory

- `parse` enters stage `"parse"` (restored on return), charges one `ParsedLines` before any work,
  and reserves the `LineBuf` (two copies of the line plus the appended space) once per call.
- Every `scan` charges `Iterations` for the automaton pass (line length) and one per candidate
  before its `find`; `tc-luapat` charges its own steps. Without the prefilter a scan costs
  patterns × line length (about 10,000 × 40 bytes per line), which no default budget could
  meter; with it, measured in M2-07, a line costs a few thousand steps.
- Each output `Modifier` reserves `size_of` plus `heap_bytes` before it is pushed; `extra` and
  copied captures reserve their bytes. A luapat `Found` is bounded by `MAX_CAPTURES` per call.
- **Interning.** Names built from captures or suffixes go through `intern(name, budget)`, which
  charges the name's bytes on **every** call, new or not, so a request's cost never depends on
  what earlier requests interned; a namespace past its cap (2^20 names) gives
  `Error::InternFull`. This refines note 0001 §9 ("charges new names' bytes").
- Budget tests parse all 3,348 lines of the committed oracle parse table within
  `BudgetLimits::default()`, natively and on `wasm32-wasip1`, assert the peak memory, and with
  lowered limits assert `BudgetExceeded` in stage `parse` for each counter. If the defaults do not
  hold that corpus with tenfold headroom, the PR raises them and states the measurement.

## 6. Cold path, cache and parser modes

- **Cold.** `RustModParser` with `cache: None` parses every line from the tables. Nothing in
  `tc-modparser` reads oracle data except `OracleFallback`.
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
  so workspace builds never unify it in; the web build asks for it explicitly when it switches.
  Production-mode crosscheck runs are out of scope here.
- **Self-test.** A parser-mode L1 run over an injected oracle-only line (in the oracle table only,
  answered by our parser as PoB's "no form") is `FAIL`, and the runner refuses to start when
  `ORACLE_FALLBACK` is true.

## 7. Handler framework (M2-08)

### 7.1 Traits and arguments

```rust
pub trait SpecialHandler: Send + Sync {   // specialModList functions: a whole line to mods
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<LineOutcome, HandlerError>;
}
pub trait FragmentHandler: Send + Sync {  // preFlagList and modTagList functions
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>)
        -> Result<Option<Fragment>, HandlerError>;
}
```

Both have blanket impls for closures, so most handlers are combinator values or short closures.
`Args` holds `first: ArgValue` (per table: `tonumber(cap1)` for specials; for mod tags
`tonumber(cap1)` when `cap1` holds a digit, else its text; none for pre-flags) and `cap(n)`, the
n-th capture as PoB numbers them, so a PoB parameter list `function(num, _, limit)` reads
`a.num()`, `a.cap(2)`. `ArgValue` arithmetic uses Lua coercion and fails with `HandlerError::Lua`
where Lua would raise. `LineOutcome { mods: Option<ModList>, extra: Option<Box<str>> }` keeps
every return shape (`nil`, `nil, name`, a list).
`HandlerCx` gives the budget, `&ParserTables` (lookups and locals) and `&GameData` (gems and skills
for M2-17). `HandlerError::{Budget, Lua, Unrepresentable}`: `Budget` ends the request, the others
give `Ok(None)`.

### 7.2 Combinators (`handlers/combinators/`)

Values: `num()`, `cap(n)`, `cap_num(n)` and `.neg() .mul(x) .div(x) .floor()`, evaluated against
`Args`. Mods: `stat(name)` with `.base/.inc/.more/.flag/.override/.list(value)`, `.flags`,
`.keyword`, `.tag`; `flag(name)` (PoB's `flag`). Tags: `while_(var)` and `.neg()` (`Condition`),
`actor_while(actor, var)` (`ActorCondition`), `per(var)` with `.div`, `.limit`, `.limit_total`
(`Multiplier`), `per_stat(stat)` (`PerStat`), `skill_name(name)`. Wrappers: `minion(..)`,
`enemy(..)`, `skill_mod(tag, ..)`, `aura(..)`. Domain: `convert(from, to, pct)`,
`gain_as(from, to, pct)`, `extra_skill(name, level)` (PoB's `grantedExtraSkill`, through
`gemIdLookup` from `locals`). PoB's string helpers (`firstToUpper`, `combineToUpper`) are
functions with their own behaviour references. A combinator is added only when two groups need
it; until then a helper stays in its group's module.

### 7.3 Binding

A handler binds to its PoB key: `g.special("^…$", handler)`, `g.fragment(table, "…", handler)`.
Closures the gem loop makes share one site and differ only by upvalue, so they bind as a
**family**: `g.special_family("^{skillName} fires (%d+) additional arrows?", handler)`, where each
`{name}` is the ASCII-lowered string upvalue `name` of the entry, and the handler receives the
upvalues. At `Rules::compile`, a function entry binds if exactly one key or one family
instantiation equals its key; two matches are `Error::DuplicateBinding`; none leaves it
**unbound** (§4.6). Bindings whose key is absent from the data are **stale**. `BindingReport`
lists unbound and stale keys; tests require zero stale keys, and duplicates fail compile.

### 7.4 Groups, and how they work in parallel

`handlers/mod.rs` holds one static list, `GROUPS`, created complete by M2-08 with an empty
module per group. Each group claims a contiguous range of `parser_sections.toml` sections by its
first and last title; a test checks that the claims tile every section once.

| Task | Module | Sections at the pin |
|---|---|---|
| M2-10 | `fragments` | `preFlagList` and `modTagList` functions |
| M2-11 | `explode_keystones` | Explode mods … Legacy support |
| M2-12 | `masteries` | Masteries … Leech Related |
| M2-13 | `ascendancy_a` | Amazon … Elementalist |
| M2-14 | `ascendancy_b` | Three Dragons … Warrior - Smith of Kitava |
| M2-15 | `ascendancy_c` | Silks of Veneration … Druid -- Oracle |
| M2-16 | `item_skill` | Item local modifiers … Self hit dmg |
| M2-17 | `extra_skill_conversion_crit` | Extra skill/support … Crit |
| M2-18 | `ailments` | Generic Ailments … Elemental Ailments |
| M2-19 | `bleed_poison_deflection` | Bleed … Suppression / deflection |
| M2-20 | `buffs` | Buffs/debuffs |
| M2-21 | `traps_minions` | Traps, Mines … Minions |
| M2-22 | `projectiles_defences` | Projectiles … Defences |
| M2-23 | `remaining` | Knockback … handled in item parsing, and the keys added after the table |

A group PR touches only its module, its tests, its report file (§7.5) and, for a shared
combinator, a new file under `combinators/`. Nothing else is central.

### 7.5 Unbound-key report

`cargo xtask parser-handlers [--check]` (through `tc_crosscheck::parser_coverage`) writes
`tests/crosscheck/meta/parser_handlers/<module>.toml` (schema `parser-handlers.v1`): the group's
sections, its static keys, and its bound and unbound function keys. Keys map to sections by the
`parser-sections` lexer (source keys, normalised to the dumped `^…$` form); keys absent from the
source are "added after the table". The `parser:` keys of the shared functions file are accounted
for here, not in M3-03's `known-unported.toml`, which covers the `skill:` keys. One file per group
keeps parallel PRs free of conflicts; `--check` runs with the other freshness checks. The L1
runner uses the same files to build each group's slice (L1 records by `special_pattern`).

## 8. WASM and determinism

`Rules`, the cache and handlers are `Send + Sync`, use no time, randomness, threads or I/O, and
build from bytes. Registries and lookups are `BTreeMap`s; table order is key order. Compile time
and the size of `Rules` are measured on `wasm32` in M2-07; the parser tables load only in parser
mode. luapat's depth limit (200) bounds recursion. A fuzz target (`modparser_parse`) feeds
arbitrary lines to the committed rules under a small budget: no panic, bounded work.

## 9. Tests (none needs PoB)

- **Unit.** `analyse` per pattern construct; `LineBuf` splicing and lowering; `scan` selection
  on hand tables, each rule and the tie rule; each pipeline step and early return; fragment merge
  order and `misc` overrides; each wrapper; the retry rule; every row of §4.6; binding (key,
  family, duplicate, stale); each combinator against the PoB code it replaces.
- **Hand tables.** `crates/modparser/tests/data/tables/*.jsonl`: a few entries per table in the
  §3.1 schema, with expectations derived from the behaviour reference.
- **Property** (seeded, ≥ 1,000 cases): prefiltered `scan` equals an unfiltered reference scan,
  on lines built from table literals and noise; a pattern that matches contains its literal;
  cached and cold parsers give equal answers and equal budget outcomes over interleaved repeats.
- **Committed data.** `Rules::compile` succeeds, counts equal the manifest, zero stale bindings.
- **Budget** (§5) native and WASM; **coverage** floors of 90% on `driver.rs` and `scan.rs`
  (`coverage_check` gains per-file floors).
- **L1.** `cargo xtask crosscheck run --kind l1-parser [--target wasm32]` scores
  `.cache/harness/gen_l1` and `gen_l1_synth` records overall, by form, by group slice and by
  synthetic case. Joining the gate's kinds is a separate step.

## 10. Branches (each under 600 changed lines; generated data exempt)

| # | Branch | Deps | Content |
|---|---|---|---|
| 1 | `m2-05a-dump-parser` | — | `dump_parser.lua`, script entry, docker test (§3.1) |
| 2 | `m2-05b-parser-datagen` | 1, M2-26 | datagen checks and files, functions upvalues, manifest, regenerated `data/` |
| 3 | `m2-05c-parser-types` | 2 | `tc_data::parser` types, decoders, `ParserTables::load`, committed test |
| 4 | `m2-07a-intern-budget` | — | budgeted interning, caps, `Error::InternFull` |
| 5 | `m2-07b-luapat-analyse` | M2-01 | `analyse`, its unit and property tests |
| 6 | `m2-07c-scan` | 5 | `LineBuf`, `CompiledTable`, `aho-corasick`, `scan`, reference-scan property |
| 7 | `m2-07d-pipeline` | 3, 4, 6 | `pipeline`, `assemble`, `forms` skeleton, hand tables |
| 8 | `m2-07e-driver` | 7 | `driver`, `RustModParser`, `Rules::compile` (all functions unbound), answers, deps rule, budget tests, fuzz target, coverage floors |
| 9 | `m2-07f-cache` | 8 | `ParseCache`, cost replay, equivalence property |
| 10 | `m2-07g-roots` | 8 | root wiring, `oracle-fallback`, `OracleFallback`, self-test |
| 11 | `m2-07h-l1-runner` | 10 | `l1-parser` runner, WASM budget run |
| 12 | `m2-08a-handlers` | 8 | traits, `Args`, `HandlerCx`, registry, binding, families, `GROUPS` with empty modules |
| 13 | `m2-08b-combinators` | 12 | the §7.2 library and its unit tests |
| 14 | `m2-08c-report` | 12, 11 | `parser-handlers` report, per-group files, group slices in the runner |

Parallel: 1, 4 and 5 start together; 6 runs beside 2 and 3; 9, 10 and 12 run beside each other
after 8; 13 and 14 after 12. M2-09 starts after 8; M2-10 and the 13 groups after 13 and 14, all in
parallel.

## 11. Decisions

- **Where do the typed tables live?** In `tc-data` (ADR-0002: data through `tc-data`); semantics
  in `tc-modparser`.
- **How are closures with captured data bound?** By key, or as a family checked against the dumped
  upvalues; sites (line numbers) never bind, because they move with every pin. Sites only assign
  sections.
- **What does an unimplemented entry answer?** `Ok(None)`: the port's "no answer", so the walk,
  diagnostics and the fallback work unchanged, and parser mode counts it as a failure.
- **Why a prefilter and a new crate?** Unfiltered scans cannot be metered within any sane budget
  (§5); the filter is exact by construction; `aho-corasick` is mature, permissively licensed and
  WASM-safe. Rejected: per-pattern substring search (unmetered O(patterns × length)), a custom
  n-gram index (re-implements the crate).
- **Tie rule.** Lowest key wins; no per-line override. A line PoB answers stably but differently
  becomes a known divergence (crosscheck §8.4).
- **Acceptance split.** M2-07's synthetic acceptance counts cases answered without a form or by a
  static special entry; the retry and form-dependent synthetic cases are met by M2-09 and M2-10
  (their gate dependency on M2-04 already covers them). Retry and ties are unit-tested on hand
  tables in M2-07.
- **Interning cost.** Charged on every call, not only for new names (§5), so budget outcomes do not
  depend on process history; the cache replays costs for the same reason.
- **Default mod source.** Oracle in every root until M2-25 reaches its L1 targets; then the web
  build switches to parser with `oracle-fallback`.
- **Deferred.** `JewelFunc` lines (M5-20, which also decides how a closure's captures are
  modelled); production-mode crosscheck runs; `l1-parser` in the gate's kinds.
