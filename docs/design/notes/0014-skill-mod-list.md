# 0014 · The skill mod list and stat-map application (M3-07)

- Status: proposed; implemented by M3-07.
- Task: PLAN M3-07; consumed by the offence slices (M3-09 onwards) and M3-16
- Requires: M3-06 (active skills, design note 0013)
- Binding: ADR-0001 §1 and §8, ADR-0002, design notes 0008, 0011, 0012 and 0013,
  `docs/design/crosscheck.md` §7.4 and §15, `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| A skill instance's mods: each stat's stat-map mods at the instance's level and quality, scaled by `value`, `mult`, a charge `scalar`, `div` and `base`; the stat sets' base mods; with a chosen stat set, the global effects of the others | `Modules/CalcActiveSkill.lua:21-142` (`mergeLevelMod`, `checkForScalarMultiplier`, `isGlobalEffect`, `mergeStatSet`, `mergeSkillInstanceMods`) |
| A stat the stat set does not map reads the skill stat map, copied into the set with the skill's source and, for a support or buff skill's `notMinionStat`, an `ActorCondition` on the parent | `Modules/Data.lua:74-99`, `:961-977` (`processMod`, `skillStatMapMeta`) |
| The skill mod list under the actor's ModDb; each taken support's mods, multipliers, cooldown, spirit and support count; gem level, quality and corruption; the active effect's mods with `ExtraSkillStat`; the level's extras; `ExtraSkillMod` | `CalcActiveSkill.lua:507-510`, `:756-890` |
| Skill data, mode flags, inherited level of a support's skill, totems, stages, mines, Hollow Palm damage, triggers | `:442-467`, `:651-697`, `:830-843`, `:891-948` |
| Global effects leave the mod list for the skill's buffs; `ExtraEmpowerMod`; minions | `:406-431`, `:950-1150` |

## 2. Scope

M3-07 gives every active skill of note 0013, and the default skill, its skill mod list for a
build without items. A disabled skill keeps an empty list, as PoB returns before adding to it.
Minion skills (`createMinionSkills`, the minion actor) are M5-15's; M3-07 stops at the minion
list and type the main skill names.

## 3. Where it runs

`setup.skills` (stage 10) builds the list right after it builds the skill (note 0013 §3): the
skill is added to the state (`State::add_skill`), whose ModList under the player's ModDb is the
skill mod list, and `ActiveSkill::mod_list` names it. No stage is added and the schedule is
unchanged. Mods are added one at a time, so a `scalar` query sees the mods added before it, as
in PoB.

**Inherited level.** A skill that a support gem grants takes the level of the first other skill in
its group that takes that support instance and is not itself granted by a support gem
(`CalcActiveSkill.lua:463-485`, `:842-843` @ 60e8e7c4). The level is that skill's after gem
property mods and `validateGemLevel`, minus its corruption level, and at least 1. `GemLevel` then
has the source `Inherited Max Level`. Quality is not inherited. The engine picks the supports each
candidate takes with `createActiveSkill`'s own choice, so build order does not matter.

## 4. Stat-map application

- The stats of a stat set are `Skill::instance_stats` (note 0013 §4) plus the `ExtraSkillStat`
  values. Each stat's entry is the stat set's own, else the skill stat map's; a copied entry
  gets the skill's source and, for `notMinionStat`, the parent `ActorCondition` on each of its
  mods. A copied group would get that tag as a nameless member, which PoB adds as a broken mod:
  that and an invalid mod table are `skills.stat_map`.
- A template becomes a mod as `mergeLevelMod` makes it: the scaled number replaces the value, so
  a `FLAG` mod holds the stat's number; a table value takes it at `value`, and a nested `mod`
  takes it as its own value. Both sources are `Skill:<id>`.
- **Order.** PoB visits the stats with `pairs`, whose order LuaJIT's per-process string hash
  seed varies (crosscheck.md §15). The engine visits them ascending by stat. The mods of one
  stat set's stats are therefore the same multiset as PoB's, in another order; nothing at the
  pin reads two of them where order matters (two stats writing one `SkillData` key).

## 5. Diagnostics

| Mechanic | When |
|---|---|
| `skills.stat_map` | a stat reaches an invalid mod table, a template without a type, or a copied group of a `notMinionStat` |
| `skills.supported_gem_property` | a support adds `SupportedGemProperty`, whose gem properties are not applied |
| `skills.instance_stats` | (note 0013) also for a support whose instance stats PoB cannot build |
| `skills.empower` | an `Empowered` skill with `ExtraEmpowerMod` mods, which are not applied |
| `skills.minion_buff_name` | a buff whose name PoB completes with the name of the skill's minion |
| `skills.buffs` | an enabled active skill has `GlobalEffect` buffs, which are not applied yet (until M5-02) |

## 6. Tests

- Unit tests: scaling (entry and group scales, `value`), the scalar, the copied entry's tag,
  `onlyGlobals` and the selected global stats, base mods, template values.
- Over the committed goldens: on every opted-in trace.v2 fixture without items, each player
  skill captured at `offence.entry` has the skill mod list of its base ModList layer, compared
  as a multiset of canonical mods (§4).

## 7. Branches

`m3-07a` this note and stat-map application; `m3-07b` the skill mod list in the stage and the
golden check; `m3-07c` stages and global effects, which leave the list for the skill's buffs;
then skill data, the full skill cfg and mode flags, triggers, totems, mines, Hollow Palm damage,
`ExtraEmpowerMod` and the minion list, written into the skill's `SkillCalc` (design note 0010
§7) once it lands.

Follow-ups beyond these branches:

- `ActiveTotemLimit` for `SupportMetaTotemSpellTotemPlayer`.
- The `notMinionStat` tag on the entries of a stat set's own stat map (Data.lua 1009-1017); the
  dumped maps carry it today.
- The skill-data step reads `SkillData` from the list before global effects leave it
  (CalcActiveSkill.lua 936-942), so it must run before the separation.
