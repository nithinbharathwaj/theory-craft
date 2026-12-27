# 0003 · Setup stages: character, tree, config and custom mods (M1-17)

- Status: accepted (Q1 to Q6 decided, §10).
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

`SetupStages::push` appends these steps to the open pass of a caller's `Schedule`, as
`PerformStages::push` does for perform: a request has one schedule, whose occurrence counts span
setup and perform. `SetupStages::schedule` wraps it in a pass of its own for setup alone.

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
integer keys. `env.allocNodes` is `copyTable(spec.allocNodes, true)` (`:1152`,
`Common.lua:495-505`), so the order follows the allocation history of `spec.allocNodes`. The goldens
evaluate the build loaded from the committed `build.xml` (Q2), so that history is the load path,
`ImportFromNodeList` (`PassiveSpec.lua:386-440`):

1. `ResetNodes` stores nil for every spec node that is not a start node (`:884-892`). In LuaJIT a
   nil store to an absent key creates the key.
2. `SelectClass` and `SelectAscendClass` store nil for the old start nodes (`:694`, `:721`, `:758`)
   and allocate the new ones.
3. The saved node list is allocated in its order (`:416-423`).

**Determinism.** At LuaJIT 2.1 `2460b3ff` (the image's), a number key's main position is
`hashrot` of its double's bits (`lj_tab.h:18-45`) with no seed. `LUAJIT_SECURITY_STRHASH` seeds
only string hashes (`lj_str.c:98-150`). Step 1's order is still not fixed: `spec.nodes` is filled
from `pairs(tree.nodes)`, and `tree.nodes` also has a string key, so its layout depends on the
per-process seed. In 12 container runs over two fixtures, 3 runs had another step 1 order. The
resulting order of `spec.allocNodes` and `env.allocNodes` was identical in all 12. It cannot depend
on step 1's order: the table holds one live key during step 1, and each rehash sizes it from the
live keys alone (`rehashtab`, `lj_tab.c:357-369`). After step 1 it therefore has two slots, one
live key and at most one dead key, and the inserts that follow land in the same slots whichever key
is dead. This assumes every node id is at least 3: a smaller key can land in the array part when
the table rehashes, and the argument does not cover that. The pinned tree has no ids 0 to 2, and a
`tc-data` test fails if one appears. A model of `lj_tab.c` reproduced the 12 runs exactly and gave
the same order for every possible dead key on 88 node lists (the 48 L4 fixtures and 40 random
lists). A `lua_table` unit test checks every last reset key of a 1500-key reset, ascendancy start
included.

**Decision (Q3).** `tc_core::calc::pob_math::lua_table` models LuaJIT 2.1's table for integer keys:
the array and hash parts, the main position, free slots taken from the top, the rehash and resize,
nil stores that create keys, `pairs` order, and `copyTable`. `resolve` replays steps 1 to 3, with
step 1 in ascending node id, followed by the prune's nil stores (§4), and `setup.tree` merges nodes
in the copy's `pairs` order. Within a node, mods keep `ProcessStats` order followed by the
`ConnectedTo` flags. An L0 corpus checks the model against the image's LuaJIT (§6).

## 4. Resolution and rejection

`setup::resolve(build, data, budget) -> Result<Setup<'_>, CalcError>` runs before the schedule is
built and does no ModDB work; it charges an iteration per inactive spec and per saved node. A
rejection is `CalcError::InvalidBuild(InvalidBuild)`, a new `#[non_exhaustive]` enum that, like
every `CalcError` variant, carries no input text. `tc-build` stays data-free (architecture.md), so
these are not `BuildError`s.

| Rule | PoB | Variant |
|---|---|---|
| The active spec's tree version is `GameData`'s tree version | data loaded per version | `TreeUnavailable { version }` |
| The active `ClassId` is a class id of the tree | `PassiveSpec.lua:700` indexes nil and aborts the load | `UnknownClass { class }` |
| The active ascendancy internal id is one of that class's ascendancies; an id of another class is rejected too, where PoB would select the same index of the current class (`:726-744`) | `:195-202` | `UnknownAscendancy` |
| Each `inactive_spec_classes` entry on a `0_5` spec resolves to a class of the tree, unless `LegacyId` makes PoB skip it | `:700` | `InactiveSpecClass { index }` |
| An inactive spec on `0_1`–`0_4` that PoB does not certainly skip | no tc-data for that tree | `InactiveSpecTree { index }` |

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
- **Prune.** `ImportFromNodeList` ends with `BuildAllDependsAndPaths` (`:438`), and `PostLoad`
  runs it again. Each run deallocates every allocated node with no path to a class or ascendancy
  start through allocated nodes (`:1868-2036`): a node's search may pass only nodes it can path
  through (`CanPathThroughAllocMode`, `:897-901`: nodes for both weapon sets, or for its own
  set), and a search does not count a path that leaves an ascendancy (`FindStartFromNode`,
  `:1109-1139`). The nodes a failed search visited are pruned with the node. A node the tree
  marks `isFreeAllocate` (8415, 9988, 28254) needs no path (`:1874`), but it ends no other node's
  search, so it falls with a node whose only path runs through it. A node listed in another's
  `unlockConstraint.nodes` depends on it from the start (`:1621-1628`): the node does not search
  through it, and its prune deallocates it, connected or not. `resolve` replays both runs over
  the spec table's `pairs` order (`setup/prune.rs`), and each deallocation stores nil in the table
  model (§3.3). The pruned ids are reported once, in deallocation order, as
  `DiagnosticKind::PrunedNodes`. The `tree-orphan-*`, `tree-weapon-set-*-witch-l50` and
  `tree-unlock-constraint-witch-l50` fixtures check it against PoB (`tree.raw`, crosscheck.md
  §4). No fixture checks a free node: none changes PoB's outputs alone without items or skills,
  which the mechanic check needs, so unit and resolve tests cover the rule.
- Two prune rules are not modelled, and each gets an `Unsupported` diagnostic; the pruned nodes
  are then not PoB's. An allocated ascendancy node with an `AllocateFromNodeRadius` mod (Entwined
  Realities, 32905) exempts nodes near keystones from the prune (`:1524-1531`, `:2010-2033`):
  `tree.allocate_from_radius`, which M5-20 models. A prune that deallocates a node with no key in
  the table, an unallocated node another node's constraint lists (The Unseen Path, 5571, lists
  some 200), creates the key while PoB iterates the table, and PoB orders those nodes by
  `pairs(self.nodes)`, which varies with the string seed: `tree.unlock_constraint`.
- PoB's searches follow `linked` order, which varies with the string seed; the model follows
  ascending id. The pruned set can differ only where an ascendancy node links to the main tree,
  so the golden test compares it as a set.
- The notable counts are the second run's, taken before its prune, so notables the first run
  pruned do not count; `tree-orphan-notable-warrior-l50` confirms it.
- `Multiplier:AllocatedNotable` counts allocated `Notable` nodes (`:1860`).
  `Multiplier:AllocatedConnectedNotable` counts those with `applyToArmour`, which `Node` gains (12
  records at the pin).
- `Multiplier:AllocatedMastery*` is absent: the pinned tree has no mastery nodes.
- `ExtraSkill`, `CanExplode` or `SmallPassiveSkillEffect` in an allocated node records an
  `Unsupported` diagnostic (`tree.granted_skills`, `tree.explode`,
  `tree.small_passive_effect`): their effects are applied in `perform` or by scaling that M1 does
  not implement. `PassiveSkillHasNoEffect`, `AllocatedPassiveSkillHasNoEffect`,
  `PassiveSkillEffect` and `PassiveSkillHasOtherEffect` (`CalcSetup.lua:244-322`) record
  `tree.node_effects`. Each mechanic is recorded once. The mods themselves are added.
- A keystone node adds only its `keystoneMod`; `perform` merges the keystone's mods (design note
  0018).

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

`walk(ctx, source, stats) -> Walk`, either `Mods(mods)` or `NotInSource(line)`, replays
`ProcessStats` (`PassiveTree.lua:476-540`):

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

- **Goldens (Q2).** The engine's input is the committed `build.xml`, so the golden producer
  evaluates the build PoB loads from that file: `golden.lua` saves the scenario's build, loads the
  saved XML into a fresh build through PoB's normal load path, and computes every golden from the
  loaded build. Fixtures whose loaded build differs from the scenario's are regenerated: custom
  mods (source `Custom:Default`, not `Custom`) and tree node order (§3.3).
- **Acceptance: setup-mods records (Q4).** Slice `M1-17` has no output keys, so its acceptance is
  `setup-mods`. The record for `player` covers every actor of `mods.json`, the enemy included. It
  passes iff, for each actor, the layer count matches and every name's list is byte-identical in
  canon, order included. There is no normalisation. crosscheck.md §5.2 and §9.5 define it. The
  comparator lives in `tc-crosscheck` (`setup_mods::compare`) so that M1-21's `l4-oracle` kind
  reuses it. `tc-moddb` gains a read-only `World::buckets(store)` and the engine gains
  `State::mods_snapshot(actor)` in the `golden-mods.v1` shape.
- **Table order (Q3).** `gen_numerics` records the `pairs` order of tables built by seeded random
  insert and nil-store sequences of integer keys, sized like the node tables (up to about 300 live
  keys, and sequences with a `ResetNodes`-sized run of nil stores), together with the order of
  their `copyTable` copy. `l0-numerics` scores `lua_table` against them; acceptance is 100% on
  native and on wasm32.
- **Testable now.** An integration test reads each slice fixture's committed `build.xml`, `data/`
  and the oracle table, runs `resolve`, `new_state` and the setup schedule, and compares with
  `mods.json` as the record does. A data-wide test walks every node and option through
  `OracleModSource` and gets each record's `modList` byte for byte (the L2 content, which data
  already holds), with zero `NotInSource`.
- **What waits (Q5).** The gate run (M1-21) and `SetupModDb` instances. Under `trace.v1`,
  `initEnv.exit` has no instance (crosscheck.md §7.1), and it gets no `checkpoint_map` row until
  trace v2 captures state (M3-01). M1-17 emits the checkpoint steps, which M1-14's schedule
  already supports, and tests them in the schedule. M1 exit criterion 2 reads that way: the
  `SetupModDb` instances are emitted and schedule-tested, and the setup state is verified by the
  setup-mods records.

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
  charges a `ParsedLines` per lookup and reserves its clones (design note 0005 §6). Setup makes
  no ModDB queries in M1.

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
- **Table order:** `lua_table` unit tests for the main position, a collision moved out of its
  main slot, a rehash into the array part, a shrink, and a nil store that creates a key; a
  proptest that the order after a `ResetNodes`-style run does not depend on that run's order; and
  the L0 corpus (§6).
- **Budget:** 10,000 custom lines, and every node allocated, each return `BudgetExceeded` before
  the work; a counting-allocator bound on the combination strings.
- **Determinism:** two runs give identical snapshots and diagnostics.

## 9. Branches (each at most 1000 changed lines, tests included; generated data and goldens exempt)

1. **`m1-17a-setup-note`:** this note, and the PLAN and crosscheck.md text for Q1, Q4 and Q5.
2. **`m1-17b-data`:**
   - `dump_data.lua`: the default-config snapshot and each option's `id`;
   - datagen: `config_defaults`;
   - `tc-data`: `ConfigDefaults`, `Ascendancy::internal_id`, `NodeOption::id`,
     `Node::apply_to_armour`;
   - a data regen.
3. **`m1-17c-loaded-goldens`** (Q2): the golden producer evaluates the build loaded from the saved
   `build.xml`; the affected goldens and traces are regenerated through the producers and checked
   with `crosscheck repro --runs 2` (inventory approval).
4. **`m1-17t-lua-table`** (Q3): `pob_math::lua_table` and its `gen_numerics` corpus.
5. **`m1-17d-resolve`:** `InvalidBuild`, `resolve`, `ModLine` diagnostics, `StageCtx::parse`,
   `CalcError::ModSource`, and their unit tests.
6. **`m1-17e-character`**, in three branches to stay under the size limit:
   - **`m1-17e1-mods-snapshot`:** `World::buckets`, `mods_snapshot`, the `setup_mods` comparator;
   - **`m1-17e2-base-mods`:** stages 1–3 and 5–7, `new_state`, the setup schedule, and the golden
     test on the enemy of the 24 `empty-*` fixtures;
   - **`m1-17e3-character`:** stage 4, and the part of stage 9 that needs no node mods (the
     allocated counts and `Condition:WeaponSet<n>`); the golden test covers both actors of the
     24 `empty-*` fixtures.
7. **`m1-17f-custom-mods`:** `setup.custom_mods`, the 15 custom-mod fixtures
   (`resist-penalty-witch-l50` among them, since its golden has a custom mod), and the budget
   test for lines.
8. **`m1-17g-tree`:** `walk` and the data-wide walk test, which move here because only
   `setup.tree` calls the walk; the node mods of `setup.tree` on `lua_table`; the 7 tree
   fixtures, and the slice at 100% locally.

Order: b, c, t and d run in parallel. e needs b and c. f needs d and e. g needs t, d and e. The
branches are stacked in the order a, t, c, b, d, e1, e2, e3, f, g.

## 10. Decisions

- **Q1 · Config defaults in M1-17.** Every fixture's setup ModDB holds about 74 config-tab mods,
  and the M1-19 and M1-20 outputs depend on them (quest Life, Spirit and resistances). Decided:
  `setup.config` from a datagen snapshot (§5.3), with a `config.options` diagnostic for any
  non-default config. PLAN M1-17 is amended, and M5-22/23 note that the snapshot exists.
- **Q2 · Custom-mod source.** The scenario's goldens said `Custom`, because `scenario.lua` sets
  `input.customMods` and PoB takes the headless fallback (`ConfigTab.lua:1280-1292`). Loading the
  committed `build.xml` moves that text into the `Default` block (`ConfigTab.lua:988-1000`), which
  gives `Custom:Default`. Decided: the oracle and the engine see the same input, so the goldens
  are computed from the loaded `build.xml` (§6).
- **Q3 · Tree node order.** Decided: PoB's exact order, from the `lua_table` model replaying the
  load path (§3.3), checked by an L0 corpus. The order is deterministic (§3.3).
- **Q4 · `setup-mods` semantics.** Decided: the `player` record covers both actors' ModDBs, with
  byte-exact lists, order included (§6).
- **Q5 · `SetupModDb` instance rule.** Decided: no `initEnv.exit` row until trace v2; exit
  criterion 2 is reworded (§6). Noted under M1-15 and M3-01.
- **Q6 · Base mods.** Decided: the tables are written out, reading data values by key. The
  character block is parameterised (class, level, resist penalty) and has no PoB function to call,
  and all 46 slice fixtures verify every entry.
