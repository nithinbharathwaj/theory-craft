# 0037 · GGG BuildPlanner `.build` files: import and export (M7-05)

- Status: proposed; research part of M7-05. Implemented by the tasks of §9.
- Task: PLAN M7-05; consumes M4-08 (library, export code)
- Requires: PB-00 (pin at PoB 0.28.1, `60e8e7c4b`) for both live checks, since PoB's `.build`
  import does not exist at `868135ae` (§1.4)
- Binding: ADR-0001 §1 (PoB-exact results), ADR-0002 (data from the PoB dump), design notes 0006 §6,
  0019, `docs/standards/{architecture,rust,typescript}.md`

Claims are marked **[verified]** (read in GGG's documentation or in PoB's code and spec at
`60e8e7c4b`), **[code-read]** (follows from reading PoB's code, not run), or **[unverified]** (third
party, or inferred). Unmarked statements are decisions of this note.

## 1. Sources

### 1.1 GGG

`https://www.pathofexile.com/developer/docs/game#buildplanner`, read 2026-12-30:

- A `.build` file is JSON holding one `Build` object; the game watches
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
| Import of the tree and of skills (two separate buttons; items never imported) | `ImportTree` `:460`, `ImportSkills` `:533`, `finalEntries` `:415`, `inferClassId` `:441`, `recommendedAttribute` `:406`, `stripMarkup` `:400`, `importGem` `:512` |
| UI: metadata, file list, "Import Tree" adds a spec, "Import Skills" adds a skill set | `Classes/ImportTab.lua` `:354-499`, `:505-576` |
| Slot map PoB slot to `(inventory_id, slot_x)`, generated from GGG's `BuildPlannerInventories` DAT | `Data/InventorySlots.lua`, `Export/Scripts/buildplanner.lua`, `data.buildFileInventorySlotMap` (`Modules/Data.lua:788`) |
| Notes saved in build XML: node `<Notes><Note nodeId>text</Note>`, gem `note`, item slot `note` | `PassiveSpec.lua:160-171`, `:427-437`; `SkillsTab.lua:363`, `:545`; `ItemsTab.lua:1409`, `:1511` |
| Spec | `spec/System/TestBuildExportPoE2_spec.lua` |

History **[verified]**: export landed in #2432 and #2436, weapon set 3 in #2684 (all before
`868135ae`). After `868135ae` came the import (#2814), "Allocate <attribute>" hints (#2913) and
charms 4 to 6 (#2661). So **parity can only be checked from PB-00 on.**

## 2. Behaviour (PoB @ `60e8e7c4b`)

### 2.1 Import

- **Reading.** dkjson decodes the file. Anything that is not a Lua table is rejected, so PoB also
  accepts a top-level array as a build with no fields. **[code-read]**
- **Entries (`finalEntries`).** In `passives`, `skills` and each `support_skills`, a string `s`
  becomes `{id = s}`, an object is kept, and anything else is dropped without a warning. Each list
  is reduced on its own: an entry's level is `tonumber(level_interval[2])` when `level_interval`
  is a table, else infinity (missing, a single uint, or no or non-numeric second element; Lua's
  `tonumber(nil)` is nil). `maxLevel` is the largest finite level, or 0 if there is none. Only
  entries whose level is at least `maxLevel` are kept: the plan's final stage. Lower bounds are
  ignored, and a negative upper bound is dropped even when it is the only finite one. **[code-read;
  spec covers `{1, 100}`, `{1, 40}`, `{"1", "40"}`]**
- **Passives.** `id` is looked up by the tree node's `stringId`. A miss goes to the unknown list
  (`tostring(id)`). For a hit, `weapon_set` is `tonumber(weapon_set) or 0` and is used as
  `allocMode` as is, and a string `additional_text` becomes the note. A later entry for the same
  node overwrites the weapon set and the note, and if it has no text it clears the note.
  **[code-read]**
- **Class.** If `ascendancy` is a string found in `internalAscendNameMap`, it gives the class and
  the ascendancy. Otherwise the class is inferred: for each resolved node in file order, for each
  linked `ClassStart` node, for each name in its `classesStart` list, the first class found, unless
  some match is the spec's current class, which wins. Without a match, the current class stays,
  and for a fresh spec that is `constants.classes.DexClass`. The UI warns "class was guessed" when
  the ascendancy is missing or unknown. **[code-read; spec covers both branches]**
- **Allocation.** `ImportFromNodeList(nil, class, ascendancy, 0, nodes, weaponSets, {}, {})`.
  There are no variant overrides and no masteries. `BuildAllDependsAndPaths` prunes nodes that are
  not connected, and the UI reports how many were dropped as "disconnected". **[code-read]**
- **Attribute nodes.** For each noted node, `recommendedAttribute(note)` is the colour of the first
  `<rgb(...)>` tag mapped through `{200, 103, 110 → Strength; 134, 189, 163 → Dexterity;
  162, 207, 251 → Intelligence}`. Failing that, it is the first of the lower-case words `strength`,
  `dexterity` and `intelligence` found in the lower-cased text. `GetAttributeIndexForNodeId`
  compares option `dn` case-sensitively, so **only the colour path ever switches a node.** After
  that, every allocated attribute node without an override takes option 1 (Strength). **[code-read;
  the spec tests only the colour path.]** As a result, PoB's own "Allocate Dexterity" hint does
  not survive a round trip: the node becomes Strength. **[code-read, not run]**
- **Notes.** The stored note is the text with `\r` removed, every `<…>{` (with no `<>{}` inside)
  removed, and every `{` and `}` removed. It is not stored when it equals `"Allocate " ..
  attribute`, which can only match the lower-case form, so never for PoB's own hints.
  **[code-read]**
- **Skills.** Each kept skill whose `id` is a gem `gameId` becomes a new socket group (label `""`,
  enabled, main active skill 1). Its kept `support_skills` follow in order. An active gem may be
  listed as a support (Spell Totem with Arc in the spec). An unknown active drops the whole group
  and lists only the active's id. Gem fields come from the skills tab defaults: level
  `ProcessGemLevel`, which is `naturalMaxLevel` under the new-build default `normalMaximum`;
  quality `defaultGemQuality`, which comes from the user setting `main.defaultGemQuality`
  (**[unverified]** default 0); count 1; enabled; both globals on. Gem `additional_text` is
  ignored. **[code-read; spec]** At both pins no `gameId` has more than one variant, so `next()` on
  `gemsByGameId` is deterministic. **[verified in data]**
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
  cluster subgraph nodes. Each is written as an object `{id, weapon_set = allocMode}` with 0 to 3,
  so `weapon_set` is always present, 0 included. `additional_text` is the node note, else
  `"Allocate " .. dn` for a switched attribute node. Order is `pairs(allocNodes)` order, which is
  meaningless. **[verified; spec asserts `weapon_set` 3]** That conflicts with GGG's documented
  range 0 to 2, and whether the game accepts 3, or reads 0 as "both sets" or as "set 1", is
  **[unverified]**.
- **Skills.** In set order, for each socket group that is not disabled and has gems: the active gem
  at `mainActiveSkill` among the group's active-skill gems. For the active skill set that is the
  calculated `displaySkillList`. For other sets it is `activeSkillGems`: enabled gems, each
  non-support granted effect, `hideFromSideBar` excluded (no PoE2 skill sets it at either pin
  **[verified in data]**), a global-effect skill only when its `enableGlobal<i>` is set. The group
  is skipped if that gem has no `gameId`. Supports are every other enabled gem whose granted effect
  is a support, in gem order. Text: the gem note, else `"Level N"` or `"Level N, Q% Quality"`
  (Lua `tostring` numbers), else nothing. For supports, Level 1 at 0% quality is suppressed, and a
  support with no text is written as a bare id string. Other active gems in a group are not
  written. **[verified]**
- **Inventory slots.** For each PoB slot in the slot map (Weapon 1/2 and their Swap and Set 3,
  Helmet, Body Armour, Gloves, Boots, Amulet, Ring 1 to 3, Belt, Flask 1 and 2 and Charm 1 to 6 as
  `Flask1` with `slot_x` 0 to 7, and Trinket): when the slot note is non-empty, or an item is
  equipped and "generated text" is on (the default), PoB writes `{inventory_id, slot_x,
  additional_text}` with the note, else `ItemAdditionalText`. That is a header coloured by rarity
  (`<rgb(..)>{<b>{name}}`, `, ` turned into new lines), then the enchant, rune, implicit and
  explicit lines, each `<rgb(..)>{line}` with braces stripped and repeated per variant count.
  `unique_name` and `slot_y` are never written. **[verified]**
- **JSON.** dkjson with indentation. Key and array order follow `pairs`, so **PoB's output is not
  byte-stable. Comparisons are structural** (§8). **[code-read]**

## 3. Ownership and shape

- **`tc-build` owns the format** in a new module `planner` (`crates/build/src/planner.rs`, with
  `planner/{read,import,export}.rs`). The crate already owns every build input format and
  calculates nothing. Import and export need the tree (`tc_build::Tree` and the resolve prune) and
  `tc-data` gems, which `tc-build` already depends on. No new crate.
- **The web owns build XML** (`newBuildXml`, `replaceCharacter`). Rust answers a typed import
  result, and TS writes the PoB XML in `apps/web/src/lib/planner/plannerXml.ts`, as `newBuildXml`
  does. Export goes the other way: Rust reads build XML and answers the `.build` text.
- **Contract.** `BuildText` is unchanged: an imported file becomes XML at once and is stored like
  any build. New WASM methods: `Engine.importPlanner(json)` and `Engine.exportPlanner(xml,
  options)`.
- Rejected: XML writing in Rust (there is no XML writer, and TS already writes the build
  documents). A separate `tc-planner` crate (no ownership or trust boundary of its own). Storing
  `.build` text in the library (two sources of truth).

## 4. Import design

`tc_build::planner::import(bytes, &Tree, &GameData, budget) -> Result<PlannerImport,
BuildError>`, budget stage `import.planner`:

1. **Read** (`read.rs`). Strict UTF-8 JSON through `serde_json`. The root must be an object. A
   non-object root, a BOM, trailing data and other dkjson leniencies are rejected (PoB's
   acceptance of malformed files is not matched, §6). Bounded by new `Limits` fields:
   `max_planner_bytes` (default `max_xml_bytes`), `max_planner_entries` and `max_text_bytes` per
   string. Fields of the wrong type are read with PoB's coercions: Lua `tonumber` on strings
   (`tc_core::calc::pob_math::lua::tonumber`), non-string `additional_text` ignored, non-string or
   non-object entries dropped. `level_interval` is reduced per list exactly as in §2.1.
2. **Resolve passives** by `stringId` (`tc-data` gains `Node::string_id`). Unknown ids are
   collected as warnings. A `weapon_set` that `tonumber` reads as 0 or nil means no set; 1, 2 or 3
   map to `WeaponSet`; anything else fails with `PlannerFault::WeaponSet`, since PoB would keep an
   `allocMode` we do not model. The last entry for a node wins, as in §2.1.
3. **Class** as in §2.1, with the fresh-spec class `constants.classes.DexClass` as the current
   class (`tc-data` gains each class start's ordered `classesStart` and the constant).
4. **Allocate and prune.** The allocated set is the result of the existing resolve prune (note
   0003 §4) over the resolved nodes plus the class (and ascendancy) start. The disconnected count
   is the difference.
5. **Attributes** as in §2.1, including the case-sensitive quirk (§10 Q1): a colour-path choice,
   else Strength, for allocated attribute nodes only.
6. **Notes** cleaned up as in §2.1, kept only for allocated nodes.
7. **Skills.** `GameData` gains a `gameId` index. Gems are given `level = naturalMaxLevel`,
   `quality = 0`, and the defaults of §2.1.

`PlannerImport` (serialised as `planner-import.v1` JSON by WASM): `name`, `class`, `ascendancy`,
`nodes` (ascending), `weapon_sets`, `attribute_overrides`, `notes`, `groups` (gems with
`gem_id`, `variant_id`, `skill_id`, `name_spec`, `level`, `quality`), and `warnings`
(`unknown_passives`, `unknown_gems`, `ascendancy: missing|unknown|null`, `disconnected`). TS
writes one `Spec` (tree version from the data, `WeaponSet1..3`, `Overrides/AttributeOverride
strNodes/dexNodes/intNodes`, `Notes/Note`) and one `SkillSet`, at character level 1 (PoB's new
build default; §10 Q2), with empty items and config, exactly as `newBuildXml` lays them out.

## 5. Export design

`tc_build::planner::export(&Build, &Tree, &GameData, &ExportOptions, budget) -> Result<String,
BuildError>`, budget stage `export.planner`. `ExportOptions` holds `name`, `author: Option`,
`description: Option` and `generated_item_text: bool`.

- **Scope.** The active spec, active skill set and active item set: the loadout the model reads.
  Per-loadout export is deferred.
- **Model additions** (additive, `#[non_exhaustive]` structs): `PassiveSpec::notes:
  BTreeMap<NodeId, String>` (`Notes/Note`, body text else `text`), `SavedGem::note:
  Option<String>`, and slot notes read from the `Items` element of the active item set
  (`Slot@note`) through a small typed accessor. The element stays untyped otherwise.
- **Passives.** The resolved allocated set (as the engine resolves it), nodes with a `string_id`
  and id below 65536, in ascending id, always as `{id, weapon_set}` plus text as in §2.2.
- **Skills** as in §2.2, with the `activeSkillGems` rule for every set, the active set included.
  Whether that ever differs from PoB's `displaySkillList` is **[unverified]**. The live check
  compares the active set, and any mismatch becomes a recorded divergence or a fix.
- **Inventory slots.** The slot map comes from the PoB dump (ADR-0002): new data file
  `planner_slots.json` from `data.buildFileInventorySlotMap`, in DAT order, then `slot_x`. With
  generated text off, only slot notes are written. Generated item text is task E3.
- **JSON.** Pretty with two-space indent and keys in the order of §2.2. Empty arrays are written
  as `[]`. Author and description are left out when empty (PoB writes `"Author"`; this is
  metadata, not a result).
- **File name** as PoB builds it (§2.2); the web downloads a Blob.

## 6. What is lossy

| Direction | Lost | Why |
|---|---|---|
| Import | items, slot notes, `unique_name`, `slot_y` | PoB ignores `inventory_slots` |
| Import | levelling stages | only the final `level_interval` stage is kept, lower bounds ignored |
| Import | gem levels and quality, gem notes | the format has no gem level; defaults apply |
| Import | Dexterity and Intelligence choices given in words, PoB's own "Allocate X" hints | case-sensitive match (§2.1; Q1) |
| Import | class among classes sharing a start, without ascendancy | inferred, with DexClass preferred |
| Import | `author`, `link`, `description`, character level | not read; level 1 |
| Import | malformed-but-dkjson-accepted files | strict JSON only; we never accept what PoB rejects |
| Export | items themselves (only text), jewels, cluster nodes, config, level, variant choices, masteries | not in the format |
| Export | gem level and quality (hint text only), non-main active gems, disabled gems and groups, item-granted skills | format and PoB rules |
| Export | weapon-set skill restrictions, inactive loadouts | not in the format; one loadout per file |

A round trip (export, then import) keeps the allocated nodes, weapon sets, ascendancy, node notes
(stripped of markup) and the main skills and supports. It loses everything else above.

## 7. Trust and failure

- A `.build` file is untrusted. Reading it is bounded (`Limits`, `RequestBudget`), fails with a
  typed `BuildError::InvalidPlanner(PlannerFault)` (`NotJson`, `NotAnObject`, `TooLarge`,
  `TooManyEntries`, `WeaponSet`), never panics, and no error message includes input text. Unknown
  ids are warnings, not errors, as in PoB.
- The text that is kept (name, notes) goes into XML only through the TS attribute and text
  escaping. Notes are shown as plain text, never as markup.
- Export writes only what the build holds plus the user's metadata. There is no network access.

## 8. Tests and fixtures

Fixtures are our own, synthetic, under `crates/build/tests/data/planner/` (GGG's example build is
not copied).

- `read`: `{}`; name only; bare and object entries; numbers, null, nested arrays and objects as
  entries; `level_interval` `[1,100]`, `[1,40]`, `["1","40"]`, `[5]`, `40`, `[]`, `[1,-5]`;
  `weapon_set` `0`, `"1"`, `3`, `4`, `1.5`, `true`; a non-string `additional_text`; non-UTF-8,
  a BOM, trailing data, a top-level array, deep nesting, an oversize file, too many entries,
  duplicate keys (last wins).
- `import` (real tree): every class start; an ascendancy for each class; an unknown ascendancy;
  Ranger/Huntress sharing a start without an ascendancy; disconnected islands; attribute notes by
  colour and by word; markup stripping; a repeated node with and without text; skills with bare
  and object supports, an unknown support, an unknown active, an active as support, staged skills.
- `export`: a build with node, gem and slot notes; overrides for all three attributes; weapon sets
  1 to 3; a support at 1/0 and at 20/20; a disabled group; a group of two actives with
  `mainActiveSkill` 2; an item-granted group; Flask, Charm 1 to 6 and Set 3 slot notes; no
  ascendancy; every L4 fixture build.
- Properties: no input panics; export then import keeps the round-trip set of §6.
- Web: `plannerXml` vitest; a WASM round trip (import, then XML, then `calculateXml` loads, and
  the model equals the import result); e2e of import from file and download.
- **Live** (PLAN acceptance, after PB-00): `cargo xtask crosscheck planner`. Oracle request
  `planner_import` runs PoB's `ImportTree` on a fresh spec and `ImportSkills` on a new skill set of
  `newBuild()`, and answers class, ascendancy, allocated nodes with `allocMode`, `hashOverrides`
  `dn`, `nodeNotes`, gems and warnings for every import fixture. `planner_export` runs `BuildTable`
  on every export fixture and L4 build, with generated text off (and on, after E3). Results are
  compared structurally: passives by id, slots by `(inventory_id, slot_x)`, and skills in order.

## 9. Work breakdown

Each task is one branch of at most 1,000 changed lines. "→" marks a dependency, "∥" tasks that can
run in parallel.

| Task | Repo paths | Content | Tests and verification | Deps |
|---|---|---|---|---|
| **I1** `m7-05a-planner-data` | `crates/data/src/{node,class,skill,game_data}.rs` | `Node::string_id` (`tree.stringId`), ordered `classesStart` per class start, the `DexClass` constant, a gem index by `game_id`; no data regeneration (the fields are already dumped) | unit tests on synthetic and real data; `cargo test -p tc-data` | ∥ |
| **I2** `m7-05b-planner-read` | `crates/build/src/planner.rs`, `planner/read.rs`, `limits.rs`, `lib.rs` (`BuildError::InvalidPlanner`, `PlannerFault`), `Cargo.toml` (`serde_json`) | bounded strict read, PoB coercions, `finalEntries` reduction | `read` fixtures of §8, proptest no-panic; `cargo test -p tc-build` | ∥ |
| **I3** `m7-05c-planner-import` | `crates/build/src/planner/import.rs`, `tests/planner_import.rs` | §4 steps 2 to 7, `PlannerImport` | `import` fixtures on the real tree; `cargo test -p tc-build` | I1, I2 |
| **I4** `m7-05d-planner-import-web` | `crates/wasm/src/{js,json,planner}.rs`, `apps/web/src/lib/planner/plannerXml.ts`, `features/import/{OpenFileButton,ImportPage,useFileDrop}.tsx`, `engine/contract.ts` | `importPlanner`, the XML writer, `.build` accepted by the picker and drop, the warnings shown (UI spec first, §10) | vitest, WASM round trip, e2e | I3 |
| **I5** `m7-05e-planner-import-live` | `harness/lua/oracle.lua`, `harness/lua/lib/planner.lua`, `tests/crosscheck/schema/oracle-request.v1.json`, `xtask/src/crosscheck/planner.rs` | live import check (**protected paths**) | `cargo xtask crosscheck planner --import` all equal | I3, PB-00 |
| **E1** `m7-05f-planner-slots-data` | `harness/lua/dump_data.lua`, `crates/datagen`, `data/pob-60e8e7c4/planner_slots.*.json` | dump `data.buildFileInventorySlotMap` (**protected; data regenerated with the Docker harness**); best folded into the PB catch-up | `data-drift`; datagen tests | PB-00 |
| **E2** `m7-05g-planner-export` | `crates/build/src/planner/export.rs`, `model.rs` and `model/skills.rs` (note fields), `crates/data` slot table reader | §5 without generated item text | `export` fixtures; `cargo test -p tc-build -p tc-data` | I1, I2, E1 |
| **E3** `m7-05h-planner-export-web` | `crates/wasm`, `apps/web/src/features/library/{ExportButton,PlannerExportDialog}.tsx`, `lib/planner/download.ts` | `exportPlanner`, the dialog (name, author, description), the Blob download | vitest, e2e | E2 |
| **E4** `m7-05i-planner-export-live` | `harness/lua/lib/planner.lua`, `xtask/src/crosscheck/planner.rs` | live export check (protected) | `cargo xtask crosscheck planner --export` | E2, I5 |
| **E5** `m7-05j-planner-item-text` | `crates/build/src/planner/item_text.rs`, `crates/item` (mod-line formatting as `itemLib.formatModLine`, variant counts) | generated item text, with its option shown in the UI | unit tests and the live check with generated text on | E4, M5-24 |

Order: I1 ∥ I2 → I3 → I4; I5 after PB-00. E1 with the PB catch-up → E2 → E3; E4 after I5. E5 last,
optional for launch. The UI specs for the import warnings and the export dialog come from the UI
design pass before I4 and E3 (`docs/design/ui/`).

## 10. Open questions

- **Q1. Reproduce PoB's attribute quirk?** Recommended: yes. The attribute choice changes results,
  and an imported file must calculate as it does in PoB. We pin the quirk in a test and report it
  upstream. When PoB fixes it, a pin bump flips the test.
- **Q2. Character level of an imported build.** PoB imports into the open build. Our new build
  starts at level 1, PoB's default. Recommended: level 1, editable in the import dialog. An
  alternative is the largest finite `level_interval` bound (not PoB).
- **Q3. `weapon_set` 3 versus GGG's 0 to 2.** We follow PoB. Whether the game reads PoB's values
  correctly needs a check in the game client. **[unverified]**
