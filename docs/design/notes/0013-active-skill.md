# 0013 · Active skills: construction, weapon flags and the skill cfg (M3-06)

- Status: proposed; implemented by M3-06.
- Task: PLAN M3-06; consumed by M3-07 (the skill mod list) and the offence slices
- Requires: M3-05 (supports, design note 0012), M2-06 (the skill tags and `tc_moddb::SkillCfg`)
- Binding: ADR-0001 §1 and §8, ADR-0002, design notes 0003, 0008, 0009 and 0012,
  `docs/design/crosscheck.md` §5.1, §5.2 and §7.4, `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| An active skill from an active effect and its group's applied supports: skill types, stat set, base flags, `hit`, the effect list with each support it takes, `isSupporting`, support `addFlags` | `Modules/CalcActiveSkill.lua:144-237` (`createActiveSkill`), `Modules/CalcTools.lua:80-133` |
| The default main skill, `MeleeUnarmedPlayer` at level 1 with no supports | `Modules/CalcSetup.lua:2563-2576` |
| The order skills get their mod lists: skills of a support gem last | `CalcSetup.lua:2586-2599` |
| The player's weapon data without items: the class's unarmed weapon in hand 1, nothing in hand 2 unless Hollow Palm Technique; `asThoughUsing` for Hollow Palm and Facebreaker; grenades and Trarthan Ingenuity | `CalcSetup.lua:2186-2216`, `:2579-2584`, `Modules/Data.lua:616-650` (`weaponTypeInfo`, `unarmedWeaponData`) |
| Weapon flags: a weapon type's flag, `countsAsAll1H`, `Weapon`, `Weapon1H`/`Weapon2H`, `WeaponMelee`/`WeaponRanged`; the skill's and its supports' weapon types; `cannotUseGemTag`; `asThoughUsing` | `CalcActiveSkill.lua:311-363` (`getWeaponFlags`) |
| Mode flags, shield requirement, both hands' attack flags, the disable reasons | `CalcActiveSkill.lua:471-480`, `:507-511`, `:513-583` |
| Skill flags from stat-map `skillFlag`s at the effect's level and quality | `:585-591`, `CalcTools.lua:161-231` (`buildSkillInstanceStats`) |
| Mod flags and keyword flags; `selfCast`; totem base stats and totem id | `:592-697` |
| The skill cfg and the per-hand cfgs with `MainHandAttack` / `OffHandAttack` | `:699-726` |
| `DisableSkill` / `EnableSkill` and what a disabled skill keeps | `:738-754` |

No skill at the pin has `parts`, so multipart skills are left out until a data refresh adds one.

PoB 0.28.1 (@ 60e8e7c4b) changes these; line numbers are `Modules/CalcActiveSkill.lua`:

- `hit` comes from the skill types only when the stat set's base flags leave it unset (`:189-192`).
  `createActiveSkill` no longer sets `attack` from the `Attack` type: only base flags, support
  `addFlags` and stat maps do.
- A `fakeHit` base flag sets `fakeHitAilment` to `Ignite` before the supports apply, so a
  support's `fakeHit` flag alone sets no ailment (`:193-196`). A stat map's `fakeHitAilment`
  sets `fakeHit` and replaces it (`:613-625`).
- A stat missing from the skill's stat map is looked up in the global `data.skillStatMap`
  (`Modules/Data.lua:978-992`).
- A skill with `SkillType.RequiresShield` ignores its own weapon types; its supports' still count
  (`:553`).
- Concoctions (`:567-575`, `:595`): an attack with an unarmed main hand, the stat
  `replace_main_hand_unarmed_attack_stats_with_nothing_type` at 1 and a positive
  `main_hand_base_weapon_attack_duration_ms` sets `replaceUnarmed`. That duration becomes
  `attackTime`, and the skill has no weapon flags for either hand and no off-hand attack.
- `ThrowsTrap` and `TriggeredByTrap` skills get the Trap keyword (`:704-706`).
- `MaxStagesPerAdditionalProjectile` adds `floor((ProjectileCount × More - 1) × value)` to the
  skill's maximum stages (`:948-952`).
- With Hollow Palm Technique, quarterstaff and `UseHollowPalmDamage` skills gain physical damage
  (`:969-976`). The engine does not add it and reports `skills.hollow_palm_damage`.

## 2. Scope

M3-06 turns every active effect of note 0012 §3, and PoB's default main skill when there is no
main skill, into an `ActiveSkill` for a build without items: identity, types, flags, effect list,
weapon flags and the cfgs. Everything `buildActiveSkillModList` does after the cfgs (support and
skill mods, stat maps, `SkillData`) is M3-07's; the `DisableSkill` check reads the actor's ModDb
through the skill cfg, as the skill mod list has nothing else yet at that point.

## 3. Where it runs

The weapon data and the `DisableSkill` check read the player's ModDb (keystones, the Facebreaker
and grenade flags), so construction runs in a stage: `setup.skills` (stage 10) builds each active
skill right after it records the effect, in `activeSkillList` order, and stores it with the
`EffectState`; when the skill setup has no main skill it also builds the default skill, which the
`State` keeps apart. No stage is added, so the schedule and the `SkillRef`s are unchanged. The
engine equips no items yet, so both weapon slots are empty: the class's unarmed weapon is in the
main hand, and in the off hand only with Hollow Palm Technique. The skill cfg is built for the
`DisableSkill` check only; `skillDist`, `slotName` and `skillPart` are M3-07's.

## 4. Types

- `ActiveSkill { types: BTreeSet<SkillTypeId>, flags: SkillFlags, effects: Box<[usize]>,
  weapon: [Option<WeaponFlags>; 2], cfg: QueryCfg, hand_cfg: [Option<QueryCfg>; 2],
  disabled: Option<DisableReason> }`. `SkillFlags` is a set of PoB's flag names (the stat sets'
  `baseFlags` and the stat maps' `skillFlag`s are open sets of strings in the data), with typed
  accessors for the ones the engine reads.
- `ActiveSkill` also holds `fake_hit_ailment`. The skill data gets `attackTime` (in
  milliseconds: a concoction's, then the level's over it) and `additionalAttackTime` (in seconds,
  from the level).
- The query cfg carries `tc_moddb::SkillCfg` (name without a leading `Vaal `, id, types, gem,
  distance from `enemyDistance`) and the skill conditions; `MainHandAttack` and
  `OffHandAttack` go through `QueryCfg::set_skill_condition`.
- `WeaponType` and `WeaponTypeInfo { one_hand, melee, flag }`, and the unarmed weapon per class,
  are read from the data (§5).
- `buildSkillInstanceStats` becomes `tc_data::Skill::instance_stats(stat_set, level, quality)`,
  one pure function that M3-07 reuses for the stat maps.

## 5. Data

`data.weaponTypeInfo` and `data.unarmedWeaponData` are static tables in `Data.lua` that the dump
does not hold yet. `harness/lua/dump_data.lua` adds both to `constants.json` under their `data.*`
names (ADR-0002 §6), and the data is regenerated; nothing is copied by hand.

## 6. Diagnostics

| Mechanic | When |
|---|---|
| `skills.totem_base` | a totem skill, whose totem base stats and totem id (`getTotemBaseStats`) are not built |
| `skills.instance_stats` | a skill whose instance stats PoB cannot build (a nil quality, a stat without an actor level or a value to scale by effectiveness): a Lua error |
| `skills.facebreaker_damage` | `UseFacebreakerItemDamage`, whose weapon damage sums are not built |
| `skills.weapon_flag` | a weapon type whose flag `ModFlag` has no bit for (none at the pin) |
| `skills.support_effects` | (note 0012) unchanged until M3-07 |
| `skills.buffs` | an enabled active skill has `GlobalEffect` buffs, which are not applied yet (until M5-02) |

## 7. Prerequisite

The skill cfg uses `tc_moddb::SkillCfg` and the skill tags of M2-06, which are on `main` and not
yet in the M3-04/M3-05 stack. That stack takes `main` before `m3-06b`. The gem property
base-name lookup of note 0012 (`BaseNames`) is not replaced by `tc_moddb::GemIds`: 7 base names
at the pin name several game ids, and `GemIds` would keep one silently where `BaseNames` reports
the ambiguity.

## 8. Tests

- Unit tests per `getWeaponFlags` branch (no type, `cannotUseGemTag`, weapon types and their
  support types, `countsAsAll1H`, `asThoughUsing`, `None`), per mod flag and keyword flag rule,
  `selfCast`, the cfg's skill name for a Vaal skill, and the per-hand cfgs.
- `createActiveSkill`: types and flags of a spell, an attack with empty base flags, support
  `addFlags`, and the effect list order.
- Over the committed goldens: every L4 fixture's main skill id and its active skill flags; trace
  v2 state (M3-23) checks the flags and cfgs once it captures them.

## 9. Branches

`m3-06a` this note; `m3-06b` the weapon tables in the data dump and their typed reads;
`m3-06c` `instance_stats` and `createActiveSkill`; `m3-06d` weapon flags, mod and keyword flags,
the cfgs and the stage.
