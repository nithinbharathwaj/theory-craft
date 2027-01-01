# 0009 · Skill setup: socket groups and gem resolution (M3-04)

- Status: proposed; implemented by M3-04.
- Task: PLAN M3-04; consumed by M3-05 (supports) and M3-06 (active skill construction)
- Requires: M3-03 (typed skills and gems, design note 0008), M1-17 (setup stages, design note
  0003)
- Binding: ADR-0001 §1 and §8, ADR-0002, design notes 0002 and 0003,
  `docs/design/crosscheck.md` §5.1, §5.2 and §9.5, `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| Loading socket groups and gems: `enabled`, `source`, `slot`, `set1`–`set3`, `mainActiveSkill`; a gem by `gemId` and `variantId`, else by `skillId`; `enableGlobal1` defaults to true and `enableGlobal2` to false; `statSetIndex` is read and then discarded, so only `StatSetIndex` children count; `removed="true"` groups go to `removedSocketGroupList` | `Classes/SkillsTab.lua:301-418` (`LoadSkill`), `:420-468` (`Load`) |
| Resolving a gem: gem data from `gemId`, else the skill and its gem from `skillId`, else a name search; `validateGemLevel`; a group's weapon sets | `SkillsTab.lua:1318-1417` (`ProcessSocketGroup`), `:1254-1278` (`FindSkillGem`), `Modules/CalcTools.lua:60-77` |
| A group's weapon set: the active set if the group allows it, else its first allowed set | `SkillsTab.lua:1425-1436` |
| Main socket group and weapon set of the env | `Modules/CalcSetup.lua:1079-1090` |
| Skills granted by allocated nodes (`ExtraSkill` mods), in `pairs(env.allocNodes)` order | `CalcSetup.lua:318-331`, `:1889-1902` |
| Granted-skill groups (MAIN only): default attacks per weapon set from `data.characterMeleeSkills`, matching, merging, the removed-group cache, new groups, explode and thorns groups, removal of stale groups, the restart when the main group or weapon set changes | `CalcSetup.lua:1904-2182`, `:675-706` (`getGrantedSkillLevel`) |
| Active effects: per processed group (the main group, or an enabled one), per enabled gem with a skill, per effect of `grantedEffectList`: not a support, `statSets[1]` exists, and `hasGlobalEffect` only with `enableGlobal<i>`; level plus `corruptLevel`, at least 1; the stat set index | `CalcSetup.lua:2307-2390` |
| Virtuous mote counts (the gem requirement entries feed only the UI) | `CalcSetup.lua:2338-2355`, `:2404-2412`, `:2653-2656` |
| Main skill: the group's `mainActiveSkill`, clamped to its skill count; else `MeleeUnarmedPlayer` at level 1 | `CalcSetup.lua:2511-2524`, `:2563-2575` |
| Supports, support contexts, support colour counts (M3-05); `createActiveSkill` and `buildActiveSkillModList` (M3-06) | `CalcSetup.lua:2218-2305`, `:2419-2471`, `:2577-2633`, `:2659-2732` |

## 2. What M3-04 covers

PoB builds the active skill list inside `initEnv`, mutating the build's socket groups as it goes.
M3-04 models the part that needs no supports and no item: loading the groups, resolving each gem,
the groups that allocated tree nodes grant, the env's main socket group and weapon set, the list
of active effects in `env.player.activeSkillList` order, the main skill, and the setup state this
part writes. M3-05 adds supports to each effect and filters support contexts; M3-06 turns each
effect into an active skill.

Skill setup adds no ModDb **mod** for a build without items: the mods it can add come from item
mods (`SocketProperty`, `GroupProperty`, `CalcSetup.lua:574-581`, `:2491-2493`). Its other writes
are multipliers and conditions, which `mods.json` does not hold (crosscheck.md §5.2). So the slice
`M3-04` setup records check that skill setup adds no mod where PoB adds none, and the resolution
itself is checked against each golden's `main_skill` (§6).

## 3. Build model (`tc-build`)

`Build::skills` becomes a typed `Option<Skills>`, read as `SkillsTab:Load` reads it:

- `Skills { active_set, sets }`, and each `SkillSet { id, groups, removed }`, where `removed` holds
  the `removed="true"` groups by their `removedSource`, `removedSlot` and `removedSkillId` key.
- `SocketGroup { label, enabled, include_in_full_dps, source, slot, weapon_sets, main_active_skill,
  gems }`. `weapon_sets` is `[Option<bool>; 3]` as saved, because `ProcessSocketGroup` treats an
  absent flag as allowed and `LoadSkill` derives `set3` from the other two when it is absent.
- `SavedGem { gem_id, variant_id, skill_id, name_spec, level, quality, enabled, enable_global,
  count, corrupted, corrupt_level, stat_sets }`, with `stat_sets` the `StatSetIndex` children by
  skill id.
- `Build::main_socket_group`, from `<Build mainSocketGroup>`.

Numbers are read with Lua's `tonumber` rules, as the config set's are. The model stays data-free:
resolving ids against `GameData` is the engine's.

## 4. Resolution (`tc-engine`, `stages/setup/skills`)

`setup::resolve` gains a skill part, run after the passive spec is resolved and before the
schedule, with no ModDb work, as note 0003 §4 does for the tree. It yields `SkillSetup<'d>`, held by
`Setup`:

- `groups`: the env's socket group list, each gem resolved to `ResolvedGem { gem:
  Option<&Gem>, skill: Option<&Skill>, level, quality, enabled, … }`. A gem whose id resolves to
  nothing stays in its group with no skill, as PoB keeps it with an error message, and contributes
  nothing.
- `main_group` (1-based, clamped as `:1084`) and `weapon_set`.
- `effects`: the active effects in PoB's order, each `ActiveEffect { group, gem, skill, level,
  quality, stat_set }`, with `main_skill: Option<usize>` into it; `None` means PoB's default
  `MeleeUnarmedPlayer` at level 1.
- `mote_counts`: the virtuous mote counts by attribute.
- `unsupported`: the mechanics the build uses that M3-04 does not model (§5).

**Stat set.** An effect's `stat_set` is the index its gem saved for that skill, if the skill has a
stat set there, else 1 (`calcs.resolveStatSetIndex`, `CalcActiveSkill.lua:142-150`, applied at
`CalcSetup.lua:2489-2493` @ 60e8e7c4b). A saved index can outlive the stat set it named.

**Granted groups.** In MAIN mode, PoB first collects the granted skills: the `ExtraSkill` mods of
the allocated nodes, in the `pairs` order that `setup.tree` already replays with `lua_table`
(note 0003 §3.3), then the items' granted skills, then the default attacks of each weapon set
(`:1903-1924`). The resolver reads the node skills before the schedule from the allocated nodes'
data mods (`AllocatedNode::mods`), as the keystone mods are; a keystone's lines name no skill.
Item-granted skills are not modelled (§5). For the default attacks, weapon sets 1 to
`GetWeaponSetCount` each look up `data.characterMeleeSkills[main][off]`, where `main` and `off`
are `getCharacterMeleeSkillClass` (`:708-717`) of the items selected in the set's two weapon
slots (`defaultAttackSlots`, `:702-706`) in the active item set: `Buckler` for a base tagged
`buckler`, a weapon base's `subType` or `type`, else `Unarmed`. The keys are matched literally,
so `Any` never matches. Each listed gem that `Data.lua` resolved grants its `grantedEffectId`,
with source `Default Attack`, the set's main-hand slot as its slot and
`getGrantedSkillLevel(gem, naturalMaxLevel, characterLevel)` as its level. The resolver reads the
classes before the schedule, parsing each weapon slot's item text with the request's mod source
(`setup::resolve` takes it), and `tc-data` holds the table as `DefaultAttacks` (crosscheck.md
§15). Before `AdditionalWeaponSet` is known, the count is 3 when the active item set uses the
third set, else 2; a third set's default attack the active set does not reach is diagnosed as
`skills.weapon_set_contexts` when the player's ModDb has the flag. Each granted skill updates the
last saved group with the same first skill, source and slot, else the cached removed group with its
key, else a new group appended to the list. Then PoB drops every group with a source that no
granted skill marked, and moves the main group index with the list; a main group that is
dropped leaves the saved index. A player's own group of a skill only the tree grants
(`fromTree`), unmarked and at the granted level (or that level validated), takes over the
granted group: it takes the granted group's other gems it lacks and the main group role, and the
granted group is dropped. A default attack takes over the first such unmarked player's group of
its skill whose skill only items grant (`fromItem`), whatever its level, if the group is used in
every weapon set up to `GetWeaponSetCount` or `GetSocketGroupWeaponSet` gives the attack's set
(`:1955-1957`). The updated first gem is marked `fromItem` for a default attack and `fromTree` for
a node skill; a `fromItem` gem counts no motes (`:2339`). `ProcessSocketGroup`
(`SkillsTab.lua:1400-1416`) then gives a `Default Attack` group in a weapon slot exactly that
slot's weapon set, on load as on update, whatever set flags were saved. The resolver does the same as
a pure function from the saved groups to the env's groups. A node skill's level is
`getGrantedSkillLevel(gem, naturalMaxLevel, characterLevel)` with no attribute check, its quality
0 and both `enableGlobal` flags on. A build with no weapon gets no default attack group:
`characterMeleeSkills.Unarmed` has no `Unarmed` off-hand entry, so the main skill falls back to
`MeleeUnarmedPlayer`. Neither does a bow or a quarterstaff with an empty off hand, whose classes
list only `Any`. A saved `Default Attack` group whose weapons still grant it can be the main
group, and then sets the env's weapon set: two maces in set 1 with the item set on set 2 keep the
env on set 1 (fixture `offence-weapon-set-two-warrior-l50`).

**Restart.** When the granted groups change the main group or its weapon set, PoB runs `initEnv`
again once with both fixed (`:2169-2181`). Nothing before the granted groups in `initEnv` reads
the main group or the weapon set in a way the second run changes, since the default attacks cover
every weapon set whatever the env's, so the restart reduces to taking the resolved main group and its weapon set as final. The main group is
the saved `mainSocketGroup` clamped to the saved groups (`:1084`) before the granted groups are
appended, and it moves with its group. The weapon set is the active item set's if the main group
allows it, else the first set the group allows (`GetSocketGroupWeaponSet`). The active item set's
weapon set is `loadWeaponSet` (`ItemsTab.lua:85-87`): its `weaponSet` attribute read with Lua's
`tonumber`, else 2 when `useSecondWeaponSet` is true, else 1. It is read from the active `ItemSet`,
or from `<Items>` when there is no item set. The weapon set is kept as a Lua number: a set other
than 1 to 3, such as a hand-edited `weaponSet="4"`, has no group flag, so every group allows it,
and the condition is named with Lua's `tostring`. `setup.tree` reads the weapon set from
`SkillSetup` for `Condition:WeaponSet<n>` and the weapon-set nodes (note 0003).

**PoB's mutations.** PoB writes the granted groups, the main group index and each gem's resolved
fields back into the build in MAIN mode, and every later env (full DPS, the calcs tab) sees them.
The engine resolves once, so every pass of one request uses the same `SkillSetup`.

**Order and determinism.** Group order is the saved order with appended groups; gem order is the
saved order; effect order follows `grantedEffectList` (`Gem::skills`, note 0008). Two PoB paths
pick by `pairs` over string keys, whose order depends on the per-process seed: a gem whose
`variantId` is absent or unknown takes "the first" variant of its `gemId`, and a gem saved only
by name goes through `FindSkillGem`. The resolver accepts the first when the gem id has a single
variant, and otherwise diagnoses `skills.gem_variant`; the second is `skills.gem_name`.

## 5. Stage and diagnostics

One stage runs after `setup.tree`, in PoB's order:

| # | Invocation | Writes |
|---|---|---|
| 10 | `setup.skills\|player` | multipliers `StrengthMoteSkillCount`, `DexterityMoteSkillCount`, `IntelligenceMoteSkillCount` (`:2653-2656`); diagnostics |

The blanket `Unsupported { mechanic: "skills" }` of note 0003 §2 is replaced by one diagnostic per
mechanic the build uses and M3-04 does not model:

| Mechanic | When |
|---|---|
| `skills.item_granted` | an item whose base mod list grants a skill (`ExtraSkill`, `ExtraSkillVariant`) on a line `BuildModList` adds there, a socketed rune's or soul core's included (`Item.lua:2935-3020`), and counting an `ExtraSkill` named `Unknown`, which PoB skips, so the report errs on the side of reporting: one equipped in the env's slots (reported by `setup.items`), or one in the weapon slots of another weapon set up to `GetWeaponSetCount`, whose granted skills PoB collects before it skips the slots of other sets (`:1238`, `:1282-1297`), a wand beside a bow excepted; a third set's such item is reported when the player's ModDb has `AdditionalWeaponSet`. Also a saved group whose source starts with `Item:`, and the ModDb having `ExtraSupport` or `LinkedSupport` mods (`setup.skills`) |
| `skills.explode` | a node with `CanExplode` (the `Explode` group) |
| `skills.thorns` | PoB adds the `Thorns` group (`:2094-2143`): the player's ModDb holds a `BASE` mod with the `Thorns` flag on a damage stat, whatever its tags (`modDBHasThornsDamage`, `:736-749`; checked by `setup.skills` on the ModDb it is given); or an enabled gem of an enabled group other than the `Thorns` group has a skill with `grants_thorns_damage`, counting the groups the grants drop or merge; or a saved group has `source="Thorns"` |
| `skills.energy_blade` | an enabled Energy Blade (the restart with `AffectedByEnergyBlade`, `:2549-2560`) |
| `skills.weapon_set_contexts` | an enabled group whose weapon set is not the env's and is at most `GetWeaponSetCount` (`:2597-2633`, `ItemsTab.lua:1607-1611`): 3 when the active item set uses the third set, else 2. A group used in the third set while the active set is another, or a default attack of the third set's weapons that such a set would add, is reported when the player's ModDb has the `AdditionalWeaponSet` flag (`setup.skills`) |
| `skills.gem_variant`, `skills.gem_name` | §4 |
| `skills.gem_level` | a gem saved without a level, or whose skill's levels have a gap after level 1 (PoB fails on the first) |
| `skills.granted_unknown` | a node grants a skill the data lacks, or one with no gem |
| `skills.supports` | a processed group's enabled gem grants a support effect |

The tree stage no longer reports `tree.granted_skills`, and the character stage no longer reports
`skills`. The main skill's id names the skill the perform stages run for. Each skill record read
reserves four bytes per record byte against the memory budget first.

A diagnostic never changes the resolution: the build is still set up as far as M3-04 models it.
Supports and their counts (`RedSupportGems` and the colour conditions) are M3-05's; until then a
group with a support gem gets `Unsupported { mechanic: "skills.supports" }`.

## 6. Tests

- `tc-build`: unit tests per attribute and default (`enableGlobal1`, `set3`, `statSetIndex`
  discarded, `removed` groups), and the committed fixtures' `Skills` sections all load.
- `tc-engine` unit tests: gem resolution by gem id, variant, skill id; level validation (a skill
  whose only level is 20); corruption; `enableGlobal` with `hasGlobalEffect`; a disabled main
  group; the main skill index clamp; granted groups (update, cache, append, removal, the main group
  moving, the restart); default attacks (a new group per weapon set, the slot's weapon set on load,
  the legacy takeover by weapon set, the third set, removal when the weapons go); each diagnostic.
- Over the committed goldens: for every L4 fixture, the resolved main group and main skill id
  equal `golden.json`'s `main_skill` (`group`, `skill_id`), the resolved `Default Attack` groups
  are the saved ones, and setup adds no mod, so the existing setup-mods records keep passing.

## 7. Branches

`m3-04a` this note; `m3-04b` the `tc-build` model; `m3-04c` gem resolution and granted groups;
`m3-04d` active effects, the main skill, the stage, the diagnostics and the golden test.
