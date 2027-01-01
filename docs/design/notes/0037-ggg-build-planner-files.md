# 0037 · GGG BuildPlanner `.build` files: import and export (M7-05)

- Status: proposed; research part of M7-05. Implemented by the tasks of §9.
- Task: PLAN M7-05; consumes M4-08 (library, export code)
- Requires: **PB-00**, the bump to PoB 0.28.1 (`60e8e7c4b`), for both live checks and the slot
  data, since PoB's `.build` import does not exist at `868135ae` (§1.4). PB-00 is defined in the
  PLAN section "PB: Pin bump to PoB 0.28.1", added by branch `docs-pin-bump-0281`. That branch
  merges before this note; until it does, PB-00 is defined only there.
- Binding: ADR-0001 §1 (PoB-exact results), ADR-0002 (data from the PoB dump), design notes 0003 §4
  (the resolve prune), 0006 §6, 0019, `docs/standards/{architecture,rust,typescript}.md`

Claims are marked **[verified]** (read in GGG's documentation or in PoB's code and spec at
`60e8e7c4b`), **[code-read]** (follows from reading PoB's code, not run), or **[unverified]** (third
party, or inferred). Unmarked statements are decisions of this note.

**Rule: reproduce PoB everywhere.** Where PoB's result is a state we do not model, we refuse with
a typed error, never approximate (ADR-0001).

## 1. Sources

### 1.1 GGG

`https://www.pathofexile.com/developer/docs/game#buildplanner`, read 2026-12-30:

- A `.build` file is JSON holding one `Build` object. The game watches
  `Documents/My Games/Path of Exile 2/BuildPlanner` (Windows; a Proton path for Steam Deck) and lists
  every `*.build` file there. The game cannot create or edit builds. **[verified]**
- Format version 1, labelled "Experimental". The page has no changelog. **[verified]**
- The site lets players upload `.build` files and subscribe to builds. **[verified]** How the
  upload works is not documented. **[unverified]**
- Console clients do not read the files. **[unverified, third party]**
- The format arrived with patch 0.5. **[unverified, third party]**

### 1.2 Schema (GGG, version 1) **[verified]**

`?` marks an optional field.

| Object | Field | Type | Meaning |
|---|---|---|---|
| `Build` | `name` | string | required |
| | `author`, `link`, `description` | ?string | |
| | `ascendancy` | ?string | ascendancy id (PoB's `internalId`, such as `Monk3`) |
| | `passives` | ?array of string or `BuildPassive` | |
| | `skills` | ?array of string or `BuildSkill` | |
| | `inventory_slots` | ?array of `BuildInventorySlot` | |
| `BuildPassive` | `id` | string | `PassiveSkills` id, such as `strength89` |
| | `level_interval` | ?array of uint, or uint | "a level range", example `[0, 100]` |
| | `weapon_set` | ?uint | "a weapon set index between 0 and 2 (inclusive)" |
| | `additional_text` | ?string | hover text |
| `BuildSkill` | `id` | string | `BaseItemTypes` id, such as `Metadata/Items/Gems/SkillGemEarthquake` |
| | `level_interval`, `additional_text` | as above | |
| | `support_skills` | ?array of string or `BuildSupport` | meta gems are not supported |
| `BuildSupport` | `id`, `level_interval`, `additional_text` | as above | |
| `BuildInventorySlot` | `inventory_id` | string | `Inventories` id, such as `Weapon1` |
| | `slot_x`, `slot_y` | ?uint, default 0 | |
| | `level_interval`, `additional_text` | as above | |
| | `unique_name` | ?string | a `Words` unique name, such as `Kalandra's Touch` |

Text markup in `additional_text`: `<tag>{ text }`, nestable. Font tags `r b i u s m l`. Colour
tags `red orange yellow green blue indigo violet black white grey bronze silver gold unique` and
`rgb(r, g, b)`. **[verified]**

Not stated anywhere: what a single-uint `level_interval` means, whether the bounds are inclusive,
what `weapon_set` 0, 1 and 2 mean, the file encoding (UTF-8, BOM), unknown keys, size limits.
**[unverified]** GGG's example build uses no `level_interval`, `weapon_set`, `slot_x` or
`slot_y`. **[verified]**

### 1.3 Third-party tools

poe.ninja exports characters as `.build` files, and a community editor
(`poe2-tools/poe2-build-planner`, MIT) claims lossless round trips that keep unknown fields.
Validator sites list charm slots and unsupported supports as common failures without saying more.
None of them documents semantics beyond GGG's page. **[unverified]**

### 1.4 PoB PoE2 @ `60e8e7c4b`

| What | Where |
|---|---|
| Export of one loadout (spec, skill set, item set) to a `Build` table, then dkjson | `Modules/BuildExportPoE2.lua` `BuildTable` `:292`, `Export` `:311` |
| Passives, skills, items | `buildPassives` `:72`, `buildSkills` `:139`, `gemAdditionalText` `:107`, `activeSkillGems` `:124`, `buildItems` `:236`, `ItemAdditionalText` `:209` |
| Import of the tree and of skills (two separate buttons; items never imported) | `ReadFile` `:388`, `ImportTree` `:460`, `ImportSkills` `:533`, `finalEntries` `:415`, `inferClassId` `:441`, `recommendedAttribute` `:406`, `stripMarkup` `:400`, `importGem` `:512` |
| JSON decoding: the plain-Lua scanner (no `lpeg` is shipped in `runtime/`) | `runtime/lua/dkjson.lua` `scanwhite` `:418`, `scanvalue`, arrays `:564-566`, `null` `:603`, `json.decode` `:618`, `pcall(json.use_lpeg)` `:732-734` |
| UI: metadata, file list, "Import Tree" adds a spec, "Import Skills" adds a skill set | `Classes/ImportTab.lua` `:354-499`, `:505-576` |
| Allocation and attribute switch | `PassiveSpec.lua` `ImportFromNodeList` `:445-500`, `SwitchAttributeNode` `:2958-2993`, `GetAttributeIndexForNodeId` `:2995` |
| Save: every `hashOverrides` entry and every `nodeNotes` entry | `PassiveSpec.lua` `Save` `:393-424`, `:427-437` |
| Slot map from PoB slot to `(inventory_id, slot_x)`, generated from GGG's `BuildPlannerInventories` DAT | `Data/InventorySlots.lua`, `Export/Scripts/buildplanner.lua`, `data.buildFileInventorySlotMap` (`Modules/Data.lua:788`) |
| Notes saved in build XML: node `<Notes><Note nodeId>text</Note>`, gem `note`, item slot `note` | `PassiveSpec.lua:160-171`; `SkillsTab.lua:363`, `:545`; `ItemsTab.lua:1409`, `:1511` |
| Spec | `spec/System/TestBuildExportPoE2_spec.lua` |

History **[verified]**: export landed in #2432 and #2436, weapon set 3 in #2684 (all before
`868135ae`). After `868135ae` came the import (#2814), "Allocate <attribute>" hints (#2913) and
charms 4 to 6 (#2661). So **parity can only be checked from PB-00 on.**

## 2. Behaviour (PoB @ `60e8e7c4b`)

### 2.1 Import

- **Decoding.** dkjson's plain-Lua scanner. **[code-read]** The release ships no `lpeg`, so
  `use_lpeg` fails inside its `pcall`. Whether PoB's test image has `lpeg` is **[unverified]**, and
  the live check settles it.
  - The scanner treats a UTF-8 BOM, `//` comments and `/* */` comments as whitespace, at any
    point.
  - `json.decode` returns after the first value, so trailing data is ignored.
  - An empty or invalid document fails.
  - A repeated object key keeps the last value.
  - `null` decodes to `nil`. An object member that is `null` is therefore absent. In an array,
    `null` leaves a hole at its index: the array is filled with `tbl[n] = val`, and `ipairs` stops
    at the first hole, so **every entry after a `null` is ignored**.
- **Root.** `ReadFile` accepts any Lua table, so a top-level array is a build with no fields.
  Every other root (a string, a number, `true`, `null`) is "Invalid .build file". **[code-read]**
- **Entries (`finalEntries`).** The function walks `ipairs(list)`, and a `list` that is not a
  table (missing or `null`) gives no entries. An object used as a list gives none either, because
  it has no index 1. A string entry `s` becomes `{id = s}`. **Every table entry is kept**,
  including nested arrays and objects with no `id`. Numbers and booleans are dropped without a
  warning. **[code-read: `BuildExportPoE2.lua:419-422`]**
  - The list is then reduced on its own. An entry's level is `tonumber(level_interval[2])` when
    `level_interval` is a table, else infinity. That covers a missing interval, a single uint, a
    missing second element and a non-numeric one; Lua's `tonumber(nil)` is nil.
  - `maxLevel` is the largest finite level, or 0 if there is none. Only entries whose level is at
    least `maxLevel` are kept: the plan's final stage.
  - Lower bounds are ignored. A negative upper bound is dropped, even when it is the only finite
    one.
  - **[code-read; the spec covers `{1, 100}`, `{1, 40}` and `{"1", "40"}`]**
- **Passives.** Kept entries are walked in file order.
  - **Lookup.** `nodeIdByStringId[entry.id]` finds the node. A miss puts `tostring(entry.id)` in
    the unknown list: `"nil"` for an entry with no `id`, Lua number text for a number, a table
    address for a table. **[code-read: `:475`]**
  - **Order.** A hit is appended to `hashList`, so `hashList` is in file order with repeats.
  - **Weapon set.** `weaponSets[id] = tonumber(weapon_set) or 0`, used as `allocMode` as is.
  - **Note.** `notes[id]` is a string `additional_text`, else nil. A later entry for the same node
    overwrites the weapon set and the note, and if it has no text it clears the note.
  - **[code-read]**
- **Class.** If `ascendancy` is a string found in `internalAscendNameMap`, it gives the class and
  the ascendancy.
  - Otherwise the class is inferred. For each resolved node in `hashList` order, for each linked
    `ClassStart` node, for each name in its `classesStart` list, PoB takes the first class found,
    unless some match is the spec's current class, which wins.
  - Without a match, the current class stays. The current class is the build's: the UI selects it on
    the new spec before `ImportTree` (`ImportTab.lua:533`). In a new build it is
    `constants.classes.DexClass`.
  - The UI warns "class was guessed" when the ascendancy is missing or unknown.
  - **[code-read; the spec covers both branches]**
- **Allocation.** `ImportFromNodeList(nil, class, ascendancy, 0, hashList, weaponSets, {}, {})`
  runs on a fresh spec.
  - No variant overrides and no masteries are passed.
  - It inserts `allocNodes[id]` in `hashList` order, so a repeated node is allocated once, and
    allocates each node with `allocMode = weaponSets[id] or 0`.
  - It then runs **one** `BuildAllDependsAndPaths`. That pass's prune depends on the order of
    `allocNodes`, as LuaJIT's `pairs` walks it (design note 0003 §4). A load runs three passes.
    File order changes the `pairs` order. `ResetNodes` (`PassiveSpec.lua:976-988`) stores nil
    for every non-start node, but a rehash drops those dead keys, so the order in which the
    allocated nodes are inserted shapes the layout (property
    `load_order_depends_on_the_reset_order_only_through_reused_dead_keys` in
    `crates/core/src/calc/pob_math/lua_table.rs`). So the allocation order, and the order
    `initEnv` merges the nodes in, follow the file order. The pruned set has not changed with file
    order in any permutation tried on the real tree. **[measured, not proven]**
  - The UI reports, as "disconnected", the resolved nodes that are not in `allocNodes` afterwards.
  - **[code-read: `PassiveSpec.lua:486-499`]**
- **Attribute choices and notes.** Both apply to **every noted resolved node, allocated or not**.
  **[code-read: `BuildExportPoE2.lua:487-497`]**
  - For each `(id, note)` in `notes`, `recommendedAttribute(note)` comes first. It is the colour of
    the first `<rgb(...)>` tag, mapped through `{200, 103, 110 → Strength; 134, 189, 163 →
    Dexterity; 162, 207, 251 → Intelligence}`. Failing that, it is the first of the lower-case words
    `strength`, `dexterity` and `intelligence` found in the lower-cased text.
  - `GetAttributeIndexForNodeId` compares option `dn` case-sensitively, so **only the colour path
    finds an index**. With an index, `SwitchAttributeNode(id, index)` runs. It does nothing for a
    node that is not an attribute node, an index outside the node's options, or an option whose
    `unlockedBy` nodes are all unallocated. Otherwise it sets `hashOverrides[id]` and replaces the
    node, whether the node is allocated or not. **[code-read: `PassiveSpec.lua:2958-2993`]**
  - The note is stored in `nodeNotes[id]` after clean-up: `\r` removed, every `<…>{` (with no
    `<>{}` inside) removed, every `{` and `}` removed. It is skipped when it equals `"Allocate " ..
    attribute`. That comparison can only match the lower-case form, so it never matches PoB's own
    hints.
  - Then, for each resolved node (`:498-508`): if it is allocated, is an attribute node and has no
    override, `SwitchAttributeNode(id, 1)` (Strength). Every node with an override is replaced.
  - Save writes every `hashOverrides` entry and every `nodeNotes` entry, pruned nodes included
    (`PassiveSpec.lua:393-424`, `:427-437`).
  - As a result, PoB's own "Allocate Dexterity" hint does not survive a round trip: the node
    becomes Strength and keeps the hint as a note. **[code-read, not run]** The spec tests only the
    colour path.
- **Skills.** Kept skills are walked in order.
  - **Matching.** An entry whose `id` is a gem `gameId` becomes a new socket group: label `""`,
    enabled, main active skill 1. Its kept `support_skills` follow in order. An active gem may be
    listed as a support (Spell Totem with Arc in the spec).
  - **Unknown gems.** Any other entry (unknown id, or no `id` at all) drops the whole group and
    lists `tostring(id)`. Its supports are not looked at. An unknown support lists
    `tostring(id)`. **[code-read: `:544`, `:550`]**
  - **Gem fields** come from the skills tab defaults:
    - level `ProcessGemLevel`, which is `naturalMaxLevel` under the new-build default
      `normalMaximum`;
    - quality `defaultGemQuality`, from the user setting `main.defaultGemQuality` (**[unverified]**
      default 0);
    - count 1, enabled, both globals on.
  - Gem `additional_text` is ignored. **[code-read; spec]**
  - At both pins no `gameId` has more than one variant, so `next()` on `gemsByGameId` is
    deterministic. **[verified in data]**
- **Ignored entirely.** `author`, `link`, `description`, `inventory_slots` (and so `unique_name`
  and slot notes), `slot_y`, skill and support `additional_text`. **[code-read]**

### 2.2 Export

- **Selection.** One spec, one skill set and one item set per file. "Export All Loadouts" writes
  one file per loadout. The file name is the cleaned-up name plus ` [<tree version with '.'>]` and
  `.build`, with `\/:*?"<>|` and control characters becoming `-`. **[verified]**
- **Root.** `name` (metadata, else the build name, else `"Unnamed"`), then `ascendancy` (the
  `internalId`, when an ascendancy is set), `author`, `description`, `passives`, `skills` and
  `inventory_slots`. PoB never writes `link`. The UI defaults an empty author to `"Author"`.
  **[verified]**
- **Passives.** Every allocated node with a `stringId` and an id below 65536, which leaves out
  cluster subgraph nodes.
  - Each is written as an object `{id, weapon_set = allocMode}` with 0 to 3, so `weapon_set` is
    always present, 0 included. **[verified; the spec asserts `weapon_set` 3]**
  - `additional_text` is the node note, else `"Allocate " .. dn` for a switched attribute node.
  - The order is `pairs(allocNodes)` order, which carries no meaning.
  - PoB's 0 to 3 conflicts with GGG's documented range of 0 to 2. Whether the game accepts 3, and
    whether it reads 0 as "both sets" or as "set 1", is **[unverified]**.
- **Skills.** Groups are walked in set order; each group that is not disabled and has gems is
  written.
  - **Active gem.** It is the gem at `mainActiveSkill` among the group's active-skill gems. For
    the active skill set that list is the calculated `displaySkillList`. For other sets it is
    `activeSkillGems`: enabled gems, one entry per non-support granted effect, excluding
    `hideFromSideBar` effects, and a global-effect skill only when its `enableGlobal<i>` is set. No
    PoE2 skill sets `hideFromSideBar` at either pin. **[verified in data]**
  - The group is skipped if that gem has no `gameId`.
  - **Supports** are every other enabled gem whose granted effect is a support, in gem order.
  - **Text.** The gem note, else `"Level N"` or `"Level N, Q% Quality"` (Lua `tostring` numbers),
    else nothing. For supports, Level 1 at 0% quality is suppressed, and a support with no text is
    written as a bare id string.
  - Other active gems in a group are not written. **[verified]**
- **Inventory slots.** The slot map covers Weapon 1 and 2 (with their Swap and Set 3 slots),
  Helmet, Body Armour, Gloves, Boots, Amulet, Ring 1 to 3, Belt, Trinket, and Flask 1 and 2 with
  Charm 1 to 6, all eight as `Flask1` with `slot_x` 0 to 7.
  - For each slot, PoB writes `{inventory_id, slot_x, additional_text}` when the slot note is
    non-empty, or when an item is equipped and "generated text" is on (the default).
  - The text is the note, else `ItemAdditionalText`: a header coloured by rarity
    (`<rgb(..)>{<b>{name}}`, with `, ` turned into new lines), then the enchant, rune, implicit and
    explicit lines, each `<rgb(..)>{line}` with braces stripped and repeated per variant count.
  - `unique_name` and `slot_y` are never written. **[verified]**
- **JSON.** dkjson with indentation. Key and array order follow `pairs`, so **PoB's output is not
  byte-stable, and comparisons are structural** (§8). **[code-read]**

## 3. Ownership and shape

- **`tc-build` owns the format** in a new module `planner` (`crates/build/src/planner.rs`, with
  `planner/{json,read,import,export}.rs`).
  - It owns decoding, Lua coercions, entry reduction, id resolution against `tc-data`, class
    inference, the attribute and note rules, and JSON writing. All of these need only `tc-data`,
    which `tc-build` already depends on. The crate calculates nothing.
- **`tc-engine` owns allocation.** The prune that matches PoB is the engine's `pub(super) fn prune`
  (`crates/engine/src/stages/setup/prune.rs`). It runs with the LuaJIT `pairs`-order replay in
  `resolve.rs` (`Load::replay`, `loaded_table`). `tc-engine` depends on `tc-build`, so `tc-build`
  cannot call it.
  - **Import:** a new small public entry point, `tc_engine::setup::import_tree` (§4 step 3). It is
    the same replay with PoB's import table history and **one** rebuild pass instead of a load's
    three.
  - **Export:** the existing public `tc_engine::setup::resolve` (load semantics: three passes,
    `displaySkillList`) supplies the allocated set, attribute choices and main active gems.
- **The composition root wires the phases** in a native function in `crates/wasm/src/planner.rs`
  (`tc_wasm::import_planner` and `tc_wasm::export_planner`), as `tc_wasm::calculate` already does.
  The JS methods `Engine.importPlanner(json)` and `Engine.exportPlanner(xml, options)` call those
  functions, and so does the live check (`xtask` gains a native `tc-wasm` dependency). The path
  that is checked is the path that ships.
- **The web owns build XML** (`newBuildXml`, `replaceCharacter`). Rust answers a typed import
  result, and TS writes the PoB XML in `apps/web/src/lib/planner/plannerXml.ts`. `BuildText` is
  unchanged: an imported file becomes XML at once and is stored like any build.
- Chosen over the alternatives:
  - **Orchestration in the engine** (`tc_engine` calling `tc_build::planner` end to end) would put
    a file format in the calculation crate.
  - **Orchestration only in `crates/wasm`, with the live check wiring the phases again** would
    check a copy instead of the shipped path.
  - **Reusing `resolve` for import** would run three passes and need a whole `Build` and a
    `ModSource`, where PoB's import runs one pass.
  - Also rejected: XML writing in Rust (there is no XML writer, and TS writes the build
    documents), a `tc-planner` crate (no ownership or trust boundary of its own), and storing
    `.build` text in the library (two sources of truth).

## 4. Import design

Three phases, wired by `tc_wasm::import_planner(data, bytes, budget)`. The budget stage is
`import.planner`.

1. **Decode** (`planner/json.rs`, `tc-build`). A bounded scanner with dkjson's plain-Lua grammar
   (§2.1): BOM and comments as whitespace, trailing data ignored, the last repeated key wins.
   - It produces a Lua-shaped value: tables with string keys and array indices, where `null` is
     absent and leaves an array hole.
   - A root that is not a table fails with `PlannerFault::NotABuild`; a document that does not
     decode fails with `PlannerFault::NotJson`.
   - It is bounded by new `Limits` fields: `max_planner_bytes` (default `max_xml_bytes`),
     `max_planner_entries`, a nesting depth (`max_depth`), and `max_text_bytes` per string.
   - We do not reuse `serde_json`, because it rejects what dkjson accepts.
   - Behaviour references are to `runtime/lua/dkjson.lua @ 60e8e7c4b`.
2. **Draft** (`planner/read.rs` and `planner/import.rs`, `tc-build`). `planner::draft(&value,
   &GameData, budget) -> Draft`.
   - **Entries.** `ipairs` up to the first hole, then `finalEntries` exactly as in §2.1, keeping
     table entries without an `id`. `tonumber` and `tostring` follow Lua
     (`tc_core::calc::pob_math::lua`).
   - **Passives.** Resolved by `stringId` (`tc-data` gains `Node::string_id`). Unknown ids go into
     the warnings as PoB's `tostring` text, with `"table"` standing in for an address.
   - **Weapon sets.** A `weapon_set` that `tonumber` reads as nil or 0 means no set, and 1, 2 or 3
     map to `WeaponSet`. Any other value fails with `PlannerFault::WeaponSet`: PoB would keep an
     `allocMode` we do not model, so we refuse rather than approximate.
   - **Notes.** The last entry for a node sets its weapon set and note, as in §2.1.
   - **Class** as in §2.1 (`tc-data` gains each class start's ordered `classesStart`). Decision:
     our import always creates a new build, so the current class is
     `constants.classes.DexClass`. Importing into an existing build of another class is not
     modelled.
   - **Skills** as in §2.1. `GameData` gains a `gameId` index. Gems get `level = naturalMaxLevel`,
     `quality = 0` and the other defaults.
   - The `Draft` holds a `PassiveSpec` (class, ascendancy, nodes in **file order, first
     occurrence**, weapon sets, no overrides), the notes, the colour recommendation per noted node,
     the skills and the warnings.
3. **Allocate** (`tc-engine`).
   `tc_engine::setup::import_tree(&GameData, &PassiveSpec, budget)` returns an `ImportedTree`:
   `allocated()` (with alloc modes, in the order `initEnv` merges them: `pairs` over its copy of
   the spec's node table after the import),
   `pruned()`, `variants()` and `unsupported()` (prune rules the engine does not model).
   - It reuses `Load::replay`, `loaded_table` and `prune` with a pass count of 1, and the variant
     handling of `RestoreVariantsFromAllocations` as `resolve` does. The spec's nodes must be in
     file order, first occurrence: the order shapes the allocation order (§2.1). The spec has no
     variant or attribute overrides, since PoB's import passes none.
   - The unsupported-feature refusals of `resolve` apply unchanged.
   - If PB-00 shows a fresh spec's table history before `ImportFromNodeList` differs from
     `Load`'s, `import_tree` models the difference; the live check is the gate.
4. **Finish** (`tc-build`). `Draft::finish` returns a `PlannerImport`. `tc-build` cannot name
   `ImportedTree` (`tc-engine` depends on `tc-build`), so it takes plain inputs: the allocated ids
   and the variants. The composition root in `crates/wasm` passes them from the `ImportedTree`.
   - **Weapon sets** are the draft's. `ImportFromNodeList` sets `allocMode = weaponSets[id] or 0`,
     so an allocated node's alloc mode is the draft spec's weapon set. Pruned ids are not needed:
     the disconnected nodes are the resolved nodes missing from the allocated ids.
   - **Colour choices** are applied to every noted resolved node, with `SwitchAttributeNode`'s
     checks: an attribute node with an option whose `dn` is the attribute, and `unlockedBy`
     against `allocated`.
     - `tc-data` reads neither an option's `dn` nor its `unlockedBy`. The committed data has no
       `unlockedBy` at all. At `60e8e7c4b` every attribute node lists Strength, Dexterity and
       Intelligence first, and only options 4 to 6 (Damage, Defences, Cost Efficiency) have
       `unlockedBy`. The import never picks those options.
     - So `finish` takes options 1 to 3 as Strength, Dexterity and Intelligence, as the engine
       already does for overrides, and skips the `unlockedBy` check.
     - A test on the committed tree pins that the three come first with no `unlockedBy`. If a
       later pin breaks it, the fix is to read `dn` and `unlockedBy` into `tc-data`.
   - **Strength** is then given to allocated attribute nodes left without an override.
   - **Notes** are kept for every noted resolved node, pruned or not (unless equal to `"Allocate "
     .. attribute`, §2.1).
   - **Disconnected** is the resolved nodes that are not allocated.

`PlannerImport` is serialised by WASM as `planner-import.v1` JSON. It holds:

- `name`, `class` and `ascendancy`;
- `nodes`: the allocated set as PoB's `Save` writes it (`PassiveSpec.lua:299-310`): ascending
  id (`table.sort`), without the nodes that are both `isGrantedPassive` and `isFreeAllocate`
  (an import grants none). The writer sorts; it does not keep the `allocated()` order;
- `weapon_sets`;
- `attribute_overrides` and `notes`, for every node PoB keeps one for, pruned nodes included;
- `variant_overrides`: the variants inferred from the allocation, which PoB's `Save` writes as
  `VariantOverride` (`PassiveSpec.lua:411-415`);
- `groups`: gems with `gem_id`, `variant_id`, `skill_id`, `name_spec`, `level` and `quality`;
- `warnings`: `unknown_passives`, `unknown_gems`, `ascendancy` (`missing`, `unknown` or `null`)
  and `disconnected`.

TS writes one `Spec` with the nodes in that order:

- the tree version from the data;
- `WeaponSet1..3`;
- `Overrides/AttributeOverride strNodes/dexNodes/intNodes`;
- `Overrides/VariantOverride nodeId/effectId`;
- `Notes/Note`.

It also writes one `SkillSet`. The build is at character level 1 (§10 Q2), with empty items and
config, laid out exactly as `newBuildXml` does.

## 5. Export design

Wired by `tc_wasm::export_planner(data, source, xml, options, budget)`. The budget stage is
`export.planner`.

1. **Model.** `Build::from_xml`, with additive fields (`#[non_exhaustive]` structs):
   - `PassiveSpec::notes: BTreeMap<NodeId, String>` (`Notes/Note`, body text else `text`);
   - `SavedGem::note: Option<String>`;
   - slot notes, read from the `Items` element of the active item set (`Slot@note`) through a small
     typed accessor. The element stays untyped otherwise.
2. **View** (`tc-engine`). `tc_engine::setup::resolve(build, data, source, budget)`, the loaded
   state PoB exports from:
   - `allocated()` with each node's `allocMode`;
   - the chosen attribute of each allocated attribute node;
   - each group's active skills in `displaySkillList` order, for the active skill set.

   `Setup` gains additive accessors where one is missing (E2a). The root turns this into a
   `planner::ExportView`. Non-active sets use the `activeSkillGems` rule (§2.2), which
   `tc-build` implements over `tc-data`. Only the active set is exported for now.
3. **Write** (`tc-build`). `planner::export(&Build, &ExportView, &GameData, &ExportOptions) ->
   String`. `ExportOptions` holds `name`, `author: Option`, `description: Option` and
   `generated_item_text: bool`.
   - **Passives.** Allocated nodes with a `string_id` and an id below 65536, as `{id, weapon_set}`
     plus text as in §2.2, in ascending id. PoB's `pairs` order follows the table's history
     (§2.1) and carries no meaning (§2.2).
   - **Skills** as in §2.2.
   - **Inventory slots.** The slot map comes from the PoB dump (ADR-0002): a new data file
     `planner_slots.json` from `data.buildFileInventorySlotMap`, in DAT order and then `slot_x`.
     With generated text off, only slot notes are written. Generated item text is task E5.
   - **JSON.** Pretty, with a two-space indent and keys in the order of §2.2. Empty arrays are
     written as `[]`. Author and description are left out when empty; PoB writes `"Author"`, but
     that is metadata, not a result.
   - **File name** as PoB builds it (§2.2). The web downloads a Blob.

## 6. What is lossy

| Direction | Lost | Why |
|---|---|---|
| Import | items, slot notes, `unique_name`, `slot_y` | PoB ignores `inventory_slots` |
| Import | levelling stages | only the final `level_interval` stage is kept, lower bounds ignored |
| Import | entries after a `null` in any list | dkjson leaves a hole and `ipairs` stops there |
| Import | gem levels and quality, gem notes | the format has no gem level; defaults apply |
| Import | Dexterity and Intelligence choices given in words, PoB's own "Allocate X" hints | case-sensitive match (§2.1; §10 Q1) |
| Import | class among classes sharing a start, without ascendancy | inferred, with DexClass preferred |
| Import | `author`, `link`, `description`, character level | not read; level 1 |
| Import | `weapon_set` values other than 0 to 3 | refused (not modelled) |
| Export | items themselves (only text), jewels, cluster nodes, config, level, variant choices, masteries | not in the format |
| Export | gem level and quality (hint text only), non-main active gems, disabled gems and groups, item-granted skills | format and PoB rules |
| Export | weapon-set skill restrictions, inactive loadouts | not in the format; one loadout per file |

A round trip (export, then import) keeps the allocated nodes, weapon sets, ascendancy, node notes
(stripped of markup) and the main skills and supports. It loses everything else above.

## 7. Trust and failure

- A `.build` file is untrusted.
  - Decoding is bounded (`Limits`, `RequestBudget`) and never panics.
  - It fails with a typed `BuildError::InvalidPlanner(PlannerFault)`: `NotJson`, `NotABuild`,
    `TooLarge`, `TooDeep`, `TooManyEntries` or `WeaponSet`.
  - Allocation failures are the engine's `CalcError`s (unsupported tree features, budget).
  - No error message includes input text.
  - Unknown ids are warnings, not errors, as in PoB.
- The text that is kept (name, notes) goes into XML only through the TS attribute and text
  escaping. Notes are shown as plain text, never as markup.
- Export writes only what the build holds plus the user's metadata. There is no network access.

## 8. Tests and fixtures

Fixtures are our own and synthetic, under `crates/build/tests/data/planner/`. GGG's example build
is not copied.

**`json` (dkjson grammar).**

- A BOM at the start and between tokens; `//` and `/* */` comments.
- Trailing data after the value; an empty file.
- A repeated key (last wins); `null` as a member value.
- `null` in the middle of `passives`, `skills` and `support_skills` (later entries ignored).
- Deep nesting; an oversize file; too many entries.
- Invalid UTF-8 inside strings and invalid escapes, as dkjson treats them.
- Root `[]`, `"x"`, `1` and `null`.

**`read` (draft).**

- `{}`, and a file with only a name.
- Bare and object entries.
- As entries: numbers and booleans (dropped); nested arrays and objects without `id`, and with a
  number or object `id` (kept, unknown `"nil"`, `"5"` or `"table"`).
- An object where a list is expected.
- `level_interval` values `[1,100]`, `[1,40]`, `["1","40"]`, `[5]`, `40`, `[]`, `[1,null]` and
  `[1,-5]`, including on id-less entries.
- `weapon_set` values `0`, `"1"`, `3`, `4`, `1.5`, `true` and `null`.
- A non-string `additional_text`.

**`import` (real tree, through `tc_wasm::import_planner`).**

- Every class start; an ascendancy for each class; an unknown ascendancy.
- Ranger and Huntress sharing a start, without an ascendancy.
- Disconnected islands.
- The same passives in another order give the same pruned set, and an allocation order that
  follows the file order.
- A repeated node with and without text, and a repeat whose first occurrence sets the order.
- Colour notes on allocated, pruned and non-attribute nodes, and on an option locked by
  `unlockedBy`.
- Word notes, markup stripping, notes on pruned nodes.
- Skills with bare and object supports, an unknown support, an unknown or id-less active, an
  active as support, and staged skills.

**`export`.**

- A build with node, gem and slot notes.
- Overrides for all three attributes; weapon sets 1 to 3.
- A support at Level 1 and 0% quality, and one at 20/20.
- A disabled group; a group of two actives with `mainActiveSkill` 2; an item-granted group.
- Flask, Charm 1 to 6 and Set 3 slot notes.
- No ascendancy.
- Every L4 fixture build.

**Properties.** No input panics, and export then import keeps the round-trip set of §6.

**Web.** A `plannerXml` vitest. A WASM round trip: import, write XML, load it with `calculateXml`,
and the model equals the import result, including overrides and notes on pruned nodes. An e2e
test of import from a file and of the download.

**Live (PLAN acceptance, after PB-00).** `cargo xtask crosscheck planner` calls
`tc_wasm::import_planner` and `tc_wasm::export_planner`.

- Oracle request `planner_import` decodes each import fixture with PoB's `ReadFile` decoder. It
  runs `ImportTree` on a fresh spec and `ImportSkills` on a new skill set of `newBuild()`. It
  answers the class and ascendancy, `allocNodes` in `pairs` order with `allocMode`, every
  `hashOverrides` `dn`, every `nodeNotes` entry, the gems, and the warnings (unknown counts, and
  unknown ids other than tables).
- `planner_export` runs `BuildTable` on every export fixture and L4 build, with generated text
  off (and on, after E5).
- Results are compared structurally: export passives by id, slots by `(inventory_id, slot_x)`,
  skills in order, and import nodes in order.

## 9. Work breakdown

Each task is one branch of at most 1,000 changed lines. "→" marks a dependency, "∥" tasks that can
run in parallel.

| Task | Repo paths | Content | Tests and verification | Deps |
|---|---|---|---|---|
| **I1** `m7-05a-planner-data` | `crates/data/src/{node,class,skill,game_data}.rs` | `Node::string_id` (`tree.stringId`), ordered `classesStart` per class start, the `DexClass` constant, a gem index by `game_id`; no data regeneration (the fields are already dumped) | unit tests on synthetic and real data; `cargo test -p tc-data` | ∥ |
| **I2** `m7-05b-planner-read` | `crates/build/src/planner.rs`, `planner/{json,read}.rs`, `limits.rs`, `lib.rs` (`BuildError::InvalidPlanner`, `PlannerFault`) | the dkjson-grammar decoder and Lua-shaped value; `ipairs` holes; `finalEntries` keeping id-less tables; Lua coercions | `json` and `read` fixtures of §8, proptest no-panic; `cargo test -p tc-build` | ∥ |
| **I3a** `m7-05c-planner-import-tree` | `crates/engine/src/stages/setup/{resolve,mod}.rs`, `import_tree.rs` | public `tc_engine::setup::import_tree`: the replay with one pass; `ImportedTree` with `allocated`, `pruned`, `variants` and `unsupported` | unit tests: another node order gives the same pruned set and its own allocation order, one pass against three, variants, the unsupported refusals; `cargo test -p tc-engine` | ∥ |
| **I3b** `m7-05d-planner-import` | `crates/build/src/planner/import.rs`, `tests/planner_import.rs` | `draft` (resolution, weapon sets, notes, class, skills) and `Draft::finish` on plain inputs (allocated ids and variants, reusing the draft's weapon sets; colour switches with `SwitchAttributeNode`'s checks on every noted node (option order and no `unlockedBy` pinned by a data test, §4 step 4), the Strength default on allocated nodes, notes on every node, disconnected) | `import` fixtures with hand-made finish inputs; `cargo test -p tc-build` | I1, I2 |
| **I4** `m7-05e-planner-import-web` | `crates/wasm/src/{planner,js,json}.rs`, `apps/web/src/lib/planner/plannerXml.ts`, `features/import/{OpenFileButton,ImportPage,useFileDrop}.tsx`, `engine/contract.ts` | native `tc_wasm::import_planner` (draft → `import_tree` → finish, passing the `ImportedTree`'s parts to `finish`), `importPlanner`, the XML writer, `.build` accepted by the picker and drop, the warnings shown (UI spec first) | WASM round trip on the real tree, vitest, e2e | I3a, I3b |
| **I5** `m7-05f-planner-import-live` | `harness/lua/oracle.lua`, `harness/lua/lib/planner.lua`, `tests/crosscheck/schema/oracle-request.v1.json`, `xtask/Cargo.toml` (`tc-wasm`), `xtask/src/crosscheck/planner.rs` | live import check through `tc_wasm::import_planner` (**protected paths**) | `cargo xtask crosscheck planner --import`: all equal | I4, PB-00 |
| **E1** `m7-05g-planner-slots-data` | `harness/lua/dump_data.lua`, `crates/datagen`, `data/pob-60e8e7c4/planner_slots.*.json`, `crates/data` reader | dump `data.buildFileInventorySlotMap` (**protected; data regenerated with the Docker harness**); best folded into the PB catch-up | `data-drift`; datagen and data tests | PB-00 |
| **E2a** `m7-05h-planner-export-view` | `crates/engine/src/stages/setup/{resolve,skills}.rs` | additive `Setup` accessors, where missing: the chosen attribute per allocated node, and each group's active skills in `displaySkillList` order | engine unit tests; `cargo test -p tc-engine` | ∥ with E2 |
| **E2** `m7-05i-planner-export` | `crates/build/src/planner/export.rs`, `model.rs` and `model/skills.rs` (note fields), the items slot-note accessor | `ExportView`, `activeSkillGems` for non-active sets, §5 step 3 without generated item text | `export` fixtures with hand-made views; `cargo test -p tc-build` | I1, E1 |
| **E3** `m7-05j-planner-export-web` | `crates/wasm/src/planner.rs`, `apps/web/src/features/library/{ExportButton,PlannerExportDialog}.tsx`, `lib/planner/download.ts` | native `tc_wasm::export_planner` (`resolve` → view → export), `exportPlanner`, the dialog (name, author, description), the Blob download (UI spec first) | WASM tests, vitest, e2e | E2, E2a |
| **E4** `m7-05k-planner-export-live` | `harness/lua/lib/planner.lua`, `xtask/src/crosscheck/planner.rs` | live export check through `tc_wasm::export_planner` (protected) | `cargo xtask crosscheck planner --export` | E3, I5 |
| **E5** `m7-05l-planner-item-text` | `crates/build/src/planner/item_text.rs`, `crates/item` (mod-line formatting as `itemLib.formatModLine`, variant counts) | generated item text, with its option shown in the UI | unit tests and the live check with generated text on | E4, M5-24 |

**Import:** I1 ∥ I2 ∥ I3a; then I3b (after I1 and I2) → I4 → I5, with I5 also after PB-00.

**Export:** E1, with the PB catch-up after PB-00 → E2 (after I1) ∥ E2a → E3 → E4 (also after I5) →
E5.

E5 is optional for launch. The UI specs for the import warnings and the export dialog come from the
UI design pass before I4 and E3 (`docs/design/ui/`).

## 10. Decisions

- **Q1. PoB's attribute quirk: reproduce it.** Parity comes first: an imported file calculates as it
  does in PoB. A test pins the quirk, and a later pin bump flips the test once PoB fixes it.
- **Q2. Character level of an imported build: level 1**, PoB's new-build default, editable in the
  import dialog.
- **Q3. `weapon_set` values: follow PoB (0 to 3).** Whether the game client reads 3 is still
  **[unverified]**; check it in the game before calling export supported.
- **Reproduce PoB everywhere.** This covers dkjson's lenient grammar, `null` holes, id-less entries,
  notes and overrides on unallocated nodes, and the import order. Where PoB keeps a state we do not
  model (a `weapon_set` outside 0 to 3), the import is refused.
