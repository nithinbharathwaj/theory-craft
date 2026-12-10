# 0003 · Setup stages: character, tree, config and custom mods (M1-17)

- Status: proposed (phase 1 of M1-17; implementation starts once approved).
- Task: PLAN M1-17 (consumed by M1-15, M1-18 to M1-21, M1-28)
- Binding: ADR-0001 §1, §4, §5 and §8, ADR-0002, `docs/standards/{rust,architecture}.md`,
  design notes 0001 and 0002, `docs/design/crosscheck.md` §5.2, §6, §7 and §9.5

## 1. Behaviour reference (PoB @ 0ed218c5)

Setup is everything `calcs.initEnv` puts into the player and enemy ModDBs before `calcs.perform`
(`CalcPerform.lua:1193`) runs, which starts with `mergeKeystones` (`:1200`) and only then creates
the outputs (`:1214`). The state this note must reproduce is `mods.json` (crosscheck.md §5.2): one
layer per actor, each name's mods in insertion order. At the pin every M1 fixture has 208 player
and 110 enemy mods with no tree or custom mods, 53 and 21 of which come from the config tab.

| Step | PoB | Actor |
|---|---|---|
| Actors, links, enemy level | `CalcSetup.lua:896-912` (`enemyLevel = configTab.enemyLevel or min(MaxEnemyLevel, level)`) | both |
| Buff-mode conditions | `:950-967` (`MAIN` is `EFFECTIVE`: all three true), written at `:114-116` | both |
| Class attributes | `:973`, `:977-979`: `Str`/`Dex`/`Int` `BASE` from the class, source `Base` | player |
| Level multiplier | `:980`: `Multiplier:Level = max(1, min(100, level))` | player |
| Common constants | `calcs.initModDB`, `:26-117` | both |
| Per-level pools | `:982-983` `Life`/`Mana`, `:990` `Accuracy`, each with a `Multiplier` `Level` tag | player |
| Character constants | `:984-1045`, resist penalty at `:993-995` (`configInput.resistancePenalty or -60`) | player |
| Enemy constants | `:1049-1051`: `initModDB`, `Accuracy` from `monsterAccuracyTable[enemyLevel]`, `Condition:AgainstDamageOverTime` | enemy |
| Config tab | `:1054-1055`, built by `ConfigTab.lua:1225-1297`: option mods in `varList` order (`:1233-1254`), then custom mods (`:1256-1295`) | both |
| Party tab | `:1058` (enemy list) | enemy |
| Allocated counts | `:1166-1181` (`Multiplier:AllocatedNotable` etc., no source) | player |
| Weapon set | `:1183`: `Condition:WeaponSet<n>`, source `Weapon Set` | player |
| Items | `:1186-1790`, merged at `:1790` | player |
| Tree | `:1822`: `buildModListForNodeList(env, allocNodes, true)` (`:418-467`, per node `:203-414`) | player |

Node mods come from `PassiveTree:ProcessStats` (`PassiveTree.lua:467-544`) plus, for `Normal`
nodes next to a class start, `Condition:ConnectedTo<Class>Start` (`:428-436`). The spec replaces a
switchable node by its class or ascendancy option (`PassiveSpec.lua:1547-1554`) and an overridden
attribute node by its option, re-parsed under the node's own id (`:2781-2793`, reapplied at
`:1633`). `buildModListForNode` adds only `keystoneMod` for a keystone (`CalcSetup.lua:207-215`),
rewrites `WeaponSet` condition tags from the node's `allocMode` (`:346-366`), and scales by
`SmallPassiveSkillEffect` (`:399-413`). Minions get a ModDB only inside `perform`, so setup has no
minion actor.

## 2. Stages

All run in the `main` pass on `PassEnv::Main`, with `Scope::actor(actor)` (skill and hand `-`,
occurrence 1). None writes an output family (`writes() = &[]`); they mutate only ModDb mods,
conditions and multipliers. `setup::new_state` adds the player and enemy and links them as at
`:899-912` before the schedule runs: a stage cannot add actors.

| # | Invocation | Writes |
|---|---|---|
| 1 | `setup.class_attributes\|player` | `Str`, `Dex`, `Int` |
| 2 | `setup.base_mods\|player` | `initModDB` mods; conditions `Buffed`, `Combat`, `Effective` |
| 3 | `setup.level\|player` | multiplier `Level`; `Life`, `Mana`, `Accuracy` per level |
| 4 | `setup.character\|player` | the rest of `:984-1045`, resist penalty included |
| 5 | `setup.base_mods\|enemy` | as 2 |
| 6 | `setup.enemy\|enemy` | `Accuracy` by enemy level, `Condition:AgainstDamageOverTime` |
| 7 | `setup.config\|player`, then `\|enemy` | the default-config mods (§5.3) |
| 8 | `setup.custom_mods\|player` | custom mods (§5.1) |
| 9 | `setup.tree\|player` | allocated counts, `Condition:WeaponSet<n>`, node mods (§3.3) |
| – | checkpoint `SetupModDb\|player`, then `\|enemy` | – |

Stages 3 and 4 split PoB's one block; this keeps each name's order because `Life`, `Mana` and
`Accuracy` occur once in the block and in no earlier step. Stage 1 runs before 2 as in PoB.
Items, skills and the party tab are not set up in M1: a non-empty `Items` or `Skills` element, or
party mods, gets an `Unsupported` diagnostic (`items`, `skills`, `party`), and the weapon set is 1
unless the active item set has `useSecondWeaponSet` (`SkillsTab.lua:1398-1405`, no socket group).

Code: `crates/engine/src/stages/setup/{mod,resolve,character,config,custom_mods,tree,walk}.rs`.
The tables in `character.rs` are written out; every value PoB reads from `data.*` is read from
`GameData` by its PoB key (architecture.md "Dependency and data rules"), and literals stay
literals. `tc-engine` gains `tc-build` and `tc-data` dependencies (allowed by deps-check).

## 3. Mod order and source strings

### 3.1 Sources

`Base`; `Faerie Fire` (`:85`), `Physical Damage` and `Melee Damage` (`:1019-1020`); none for
`ColdCannotHeavyStun` (`:107`) and the allocated counts; `Weapon Set`; `Custom:<title>`; the
config snapshot's own; `Tree:<id>` for node mods, where `<id>` is the switchable option's own id
(the option record's source, `Tree:56845` on node 64299) or the node id for an attribute option;
and `Tree<id>`, without a colon, for `keystoneMod` (`PassiveTree.lua:542`). `setSource` also sets
`value.mod.source` on a nested mod (`ModTools.lua:277-283`). Values keep PoB's Lua type:
`Condition:Empowered` is `FLAG` with the number `1` (`:1045`).

### 3.2 Order

ModDB order matters per name only (ADR-0001 §3). Stages append through `StageCtx::add_mod` in the
order of their PoB statements, and §2's order keeps every name's order.

### 3.3 Tree node order

PoB merges nodes in `pairs(env.allocNodes)` order (`:427`, `:437`), a LuaJIT hash order over
integer keys. `env.allocNodes` is `copyTable(spec.allocNodes, true)` (`:1152`), so the order
follows the allocation history of `spec.allocNodes`. A model of LuaJIT's hash part (main position
from the key's double, free slots taken from the top, rehash on full) reproduces the order of all
7 tree fixtures from the scenario's history: start node, then the listed nodes, then one copy.
Loading the same `build.xml` has a different history: `ResetNodes` assigns nil to every spec node
(`PassiveSpec.lua:884-895`), which in LuaJIT creates keys, and then the saved ascending list is
inserted. The model gives another order for 4 of the 7 fixtures. The goldens' cross-node order is
therefore not a function of `build.xml`, so the engine cannot reproduce it from its input.

Decision (Q3): `setup.tree` merges nodes in ascending node id. Within a node, mods keep
`ProcessStats` order followed by the `ConnectedTo` flags. The setup-mods comparison (§6) ignores
the order between node groups. The residual risk is order-sensitive arithmetic over mods from two
or more nodes: `OVERRIDE` (16 node mods at the pin), `LIST`, `MORE` with three or more factors,
and non-integer `BASE` values (13 names, for example `LifeRegenPercent`). An output slice catches
any such difference as an output FAIL.

## 4. Resolution and rejection

`setup::resolve(build, data) -> Result<Setup<'_>, CalcError>` runs before the schedule is built
and does no ModDB work. A rejection is `CalcError::InvalidBuild(InvalidBuild)`, a new
`#[non_exhaustive]` enum. `tc-build` stays data-free (architecture.md), so these are not
`BuildError`s.

| Rule | PoB | Variant |
|---|---|---|
| The active spec's tree version is `GameData`'s tree version | data loaded per version | `TreeUnavailable { version }` |
| The active `ClassId` is a class id of the tree | `PassiveSpec.lua:700` indexes nil and aborts the load | `UnknownClass { class }` |
| The active ascendancy internal id is one of that class's ascendancies; an id of another class is rejected too, where PoB would select the same index of the current class (`:726-744`) | `:195-202` | `UnknownAscendancy { id }` |
| Each `inactive_spec_classes` entry on a `0_5` spec resolves to a class of the tree, unless `LegacyId` makes PoB skip it | `:700` | `InactiveSpecClass { index }` |
| An inactive spec on `0_1`–`0_4` that PoB does not certainly skip | no tc-data for that tree | `InactiveSpecTree { index, version }` |

`Ascendancy` in `tc-data` gains `internal_id`, which is in the classes file but not read today.
Classes are taken from `tree.classes`, because the pinned tree has no `characterData` (`:973`).
Node handling, in PoB's order:

- The allocated set is the class start, the ascendancy start (if it has one) and the saved nodes.
  A saved id with no tree node becomes a subgraph id in PoB (`ImportFromNodeList`, `:386-440`),
  which only cluster jewels use. `tc-build` rejects jewel sockets, so the id is ignored, with an
  `Unsupported` diagnostic (`tree.cluster_nodes`).
- A switchable node takes `Node::switched_to(class, ascendancy)`.
- An attribute override takes `Choices[0..3]` for Str/Dex/Int (`:224-243`). It is ignored on a
  node that is not an attribute node, as `SwitchAttributeNode` does.
- `allocMode` comes from `weapon_sets` restricted to allocated nodes.
- `Multiplier:AllocatedNotable` counts allocated `Notable` nodes (`:1860`).
  `Multiplier:AllocatedConnectedNotable` counts those with `applyToArmour`, which `Node` gains (12
  records at the pin).
- `Multiplier:AllocatedMastery*` is absent: the pinned tree has no mastery nodes.
- A keystone, `ExtraSkill`, `CanExplode` or `SmallPassiveSkillEffect` in an allocated node
  records an `Unsupported` diagnostic (`tree.keystones`, `tree.granted_skills`, `tree.explode`,
  `tree.small_passive_effect`): their effects are applied in `perform` or by scaling that M1 does
  not implement. The `keystoneMod` itself is added.

## 5. Mod lines and diagnostics

### 5.1 Custom mods

The lines are `CustomModBlock::lines()` from `tc-build`, which already does what
`ConfigTab.lua:1264` does: it strips escapes as `StripEscapes` does, trims Lua's `%s` set and
skips blank lines. Blocks are taken in order, and a block that is disabled or empty is skipped
(`:1261`). Each line goes through `StageCtx::parse(source, line)`:

- **`Ok(Some)` with mods and no `extra`:** each mod gets `setSource(mod, "Custom:" + title)` and is
  added (`:1265-1275`).
- **`mods: None` or `extra: Some`:** PoB drops the line too. Add nothing and record
  `ModLine { problem: NotParsed | PartlyParsed }`.
- **`Ok(None)`:** record `ModLine { problem: NotInSource }` and add nothing. The results are then
  not PoB's, and the diagnostic says so. An empty answer is never read as "no mods".
- **`Err`:** ends the request with `CalcError::ModSource { stage, source }`.

### 5.2 Tree stat lines

`walk(stats, source) -> Walk { mods, unparsed }` replays `ProcessStats` (`PassiveTree.lua:476-540`):

1. Split each entry at `\n` in place.
2. Parse line `i`. If it gives no list, or an `extra`, try `line .. " " .. sd[i+1] .. … sd[endI]`
   for `endI = i+1, i+2, …`. The first full parse marks lines `i+1..endI` as combined, and they
   are skipped.
3. When every combination fails, the line keeps the last combination's answer, as PoB does. Its
   mods are not added either way.
4. Mods of fully parsed entries are added in entry order, with source `Tree:<source id>`.

A `NotInSource` answer anywhere in a node's walk drops that node's mods and records
`ModLine { origin: TreeNode, problem: NotInSource }`. Lines PoB leaves unparsed are PoB's
behaviour and are not diagnosed. `ParseMod`'s second argument only gates logging
(`ModParser.lua:7376-7393`), so one oracle answer per string is exact.

### 5.3 Config defaults (Q1)

The config tab's option mods come from about 520 `apply` functions in `ConfigOptions.lua` (quest
rewards `:55-104`, the default boss `Pinnacle` `:2064-2100`), which PLAN schedules for M5-22/23.
For M1, datagen dumps one **default-config snapshot**:

- the player and enemy lists that `configTab:BuildModList()` builds for a new build with no custom
  mods;
- `configTab.enemyLevel` (82);
- the default inputs and placeholders.

`setup.config` adds those lists in order. The snapshot is the same for every M1 fixture (checked:
levels 1, 50 and 90 and `resistancePenalty = 0` all give identical config mods). Any input
other than `resistancePenalty` (read by `setup.character`) and the moved custom mods that differs
from its default, and any placeholder that differs from the snapshot, records
`Unsupported { mechanic: "config.options" }`. `M5-23` later replaces the snapshot with the
declarative options.

### 5.4 Diagnostics

`DiagnosticKind` loses `Copy` and gains
`ModLine { origin: LineOrigin, line: Box<str>, problem: LineProblem }`, where
`LineOrigin = Custom { block: u32 } | TreeNode { node: u32 }`. Diagnostics are recorded in schedule
order through `StageCtx::diagnose` and returned with the result (design note 0002 §6). Only
`InvalidBuild`, `ModSource` and `BudgetExceeded` end a request.

## 6. Crosscheck

- **Acceptance: setup-mods records.** Slice `M1-17` has no output keys, so its acceptance is
  `setup-mods`, whose semantics crosscheck.md does not define yet (Q4). Proposed: the record for
  `player` passes iff, for both actors in `mods.json`, the layer count matches and every name's
  list is byte-identical in canon after one normalisation on both sides: each maximal run of mods
  with a `Tree:<id>` or `Tree<id>` source is cut into groups of consecutive equal source, and the
  groups are ordered by node id (§3.3). The comparator lives in `tc-crosscheck`
  (`setup_mods::compare`) so that M1-21's `l4-oracle` kind reuses it. `tc-moddb` gains a read-only
  `World::buckets(store)` and the engine gains `State::mods_snapshot(actor)` in the
  `golden-mods.v1` shape.
- **Testable now.** An integration test reads each slice fixture's committed `build.xml`, `data/`
  and the oracle table, runs `resolve`, `new_state` and the setup schedule, and compares with
  `mods.json`. It also checks the stricter exact `sorted` multiset. A data-wide test walks every
  node and option through `OracleModSource` and gets each record's `modList` byte for byte (the L2
  content, which data already holds), with zero `NotInSource`.
- **What waits.** The gate run (M1-21) and `SetupModDb` instances. Under `trace.v1`,
  `initEnv.exit` has no instance (crosscheck.md §7.1). M1-17 emits the checkpoint steps, which
  M1-14's schedule already supports, and needs nothing else from M1-15. Proposed instance rule
  (Q5): no `checkpoint_map` row for `initEnv.exit` until trace v2 captures state (M3-01). Exit
  criterion 2's "SetupModDb instances" then reads as "emitted and schedule-tested".

## 7. Request budget

Setup charges before it works (design note 0002 §5):

- `Iterations`, once before each loop: one per custom-mod line and one per block; one per
  allocated node; one per string the walk will parse, including each combination attempt (`O(k²)`
  for a node with `k` lines); one per snapshot mod.
- `Memory`:
  - `add_mod` reserves each mod's heap and slot;
  - `reserve_bytes(len)` before building each combined line;
  - the resolved node list and the diagnostics reserve before growth.
- `ScheduleSteps`: one per invocation and checkpoint (10 + 2).
- `ModSource::parse` receives the request budget through `StageCtx::parse`. `OracleModSource`
  charges its lookups and clones from M1-28. Setup makes no ModDB queries in M1.

## 8. Test plan

- **Unit tests:**
  - each stage on a fresh state: exact mods, sources, tags and per-name order against hand-written
    expectations;
  - `resolve`: one case per `InvalidBuild` variant and its passing neighbour;
  - switchable and attribute replacement, `weapon_sets`, the allocated counts.
- **Walk:** with a fake `ModSource`, an embedded `\n`, a combination at 2 and at 3 lines, a failed
  combination keeping the last answer, `NotInSource` mid-walk, and `Err`. A proptest checks that
  arbitrary tables never panic and charge before parsing.
- **Custom mods:** disabled and empty blocks, `Custom:<title>`, nested `value.mod` source, each
  `LineProblem`.
- **Data and goldens:** the data-wide walk test and the golden integration test (§6).
- **Budget:** 10,000 custom lines, and every node allocated, each return `BudgetExceeded` before
  the work; a counting-allocator bound on the combination strings.
- **Determinism:** two runs give identical snapshots and diagnostics.

## 9. Branches (each at most 1000 changed lines, tests included)

1. **`m1-17a-setup-note`:** this note.
2. **`m1-17b-data`:**
   - `dump_data.lua`: the default-config snapshot and each option's `id`;
   - datagen: `config_defaults`;
   - `tc-data`: `ConfigDefaults`, `Ascendancy::internal_id`, `NodeOption::id`,
     `Node::apply_to_armour`;
   - a data regen (maintainer).
3. **`m1-17c-harness-custom`** (Q2): `scenario.lua` writes custom mods into the Default block.
   Goldens and traces of the 15 custom-mod fixtures are regenerated by a maintainer (inventory
   approval).
4. **`m1-17d-resolve`:** `InvalidBuild`, `resolve`, `ModLine` diagnostics, `StageCtx::parse`,
   `CalcError::ModSource`, and their unit tests.
5. **`m1-17e-character`:**
   - stages 1–7, `new_state`, the setup schedule;
   - `World::buckets`, `mods_snapshot`, the `setup_mods` comparator;
   - the golden test on the 24 `empty-*` fixtures and `resist-penalty-witch-l50`.
6. **`m1-17f-walk-custom`:** `walk`, `setup.custom_mods`, the data-wide walk test, the 15
   custom-mod fixtures, and the budget tests for lines.
7. **`m1-17g-tree`:** `setup.tree`, the 7 tree fixtures, and the slice at 100% locally; it adds
   the PLAN and crosscheck.md text for Q1, Q4 and Q5.

Order: b and c (maintainer regen) can land in parallel with d. e needs b. f and g need d and e.

## 10. Open questions

- **Q1 · Config defaults in M1-17?** Every fixture's setup ModDB holds about 74 config-tab mods,
  and the M1-19 and M1-20 outputs depend on them (quest Life, Spirit and resistances). PLAN has
  config options in M5-22/23. *Recommendation:* add `setup.config` from a datagen snapshot (§5.3),
  with a `config.options` diagnostic for any non-default config, and amend PLAN M1-17.
- **Q2 · Which custom-mod source?** The goldens say `Custom`, because `scenario.lua` sets
  `input.customMods` and PoB takes the headless fallback (`ConfigTab.lua:1280-1292`). Loading the
  committed `build.xml` moves that text into the `Default` block (`ConfigTab.lua:988-1000`; tc-build
  models it), which gives `Custom:Default`. This affects 15 fixtures. *Recommendation:* the
  scenario writes the Default block's text, so that the goldens match what `build.xml` encodes
  (branch c). Recomputing goldens from a reloaded `build.xml` would fix it as well, but it would
  bring the load-history node order of §3.3 into `mods.json`, which may not be reproducible.
- **Q3 · Tree node order.** *Recommendation:* ascending node id plus the group-insensitive
  comparison (§3.3, §6), with the residual risk recorded.
  - *Alternative:* emulate LuaJIT's table over PoB's full load history, with L0 records for table
    order. That history includes `ResetNodes` iterating `spec.nodes`, a table built from the
    decoded tree, whose order may depend on the per-process string seed (crosscheck.md §15). It
    is high cost, and its reproducibility is unproven.
- **Q4 · `setup-mods` semantics and the enemy.** `slice.v1` actors are `player` and `minion` only,
  but the enemy ModDB is setup state too. *Recommendation:* the `player` record covers every actor
  of `mods.json`, as defined in §6. Add the definition to crosscheck.md §5.2 and §9.5 in branch g.
- **Q5 · `SetupModDb` instance rule (M1-15).** *Recommendation:* no map row until trace v2, as in
  §6. The alternative, null-output instances for env actors, would match trivially and test nothing.
- **Q6 · Base mods hand-written or dumped?** `initModDB` could also be snapshotted by datagen.
  *Recommendation:* write the tables, reading data values by key. The character block is
  parameterised (class, level, resist penalty) and has no PoB function to call. One form for
  both is clearer. All 46 slice fixtures verify every entry.
