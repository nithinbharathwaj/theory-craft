# 0022 · Buffs and auras stage (M5-02)

- Status: proposed with the implementation (first commit of M5-02).
- Task: PLAN M5-02; consumed by M5-03 (curses and debuffs), M5-15 (minions), M5-19 (warcries)
- Requires: M3-16 (offence in production), design notes 0013 and 0014 (a skill's buffs)
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0001 §2,
  0002 and 0004

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| A skill's buffs: each mod with a `GlobalEffect` tag leaves the skill mod list for the buff its `effectType` and `effectName` name; the tag's fields configure the buff | `Modules/CalcActiveSkill.lua:1063-1145` |
| Heralds and auras affecting self: multipliers `Herald`, `AuraAffectingSelf`, condition `AffectedByHerald` | `Modules/CalcPerform.lua:2198-2212` |
| The skill buff loop: `Buff`, `Guard` and `Aura` buffs on the player | `CalcPerform.lua:2340-2640` |
| Guard slots; the buffs added to the player's ModDB, `BuffOnSelf` | `CalcPerform.lua:3340-3375` |
| Extra auras (`ExtraAura`) on the player | `CalcPerform.lua:3416-3437` |
| `ScaleAddList`, `mergeBuff`, `compareModParams` | `Classes/ModStore.lua:82-135`, `CalcPerform.lua:42-64`, `Modules/ModTools.lua:144-157` |
| `IgnoreCond`: `EvalMod` ignores it; only the config tab's "used" scan stops at it | `Modules/Calcs.lua:643`, `:704` |

Done is the M5-02 slice that M5-27 creates; until then the L4 fixtures with a buff skill
(`port-skills-pinnacle-of-power-sorceress-l50`) are compared by hand (§6).

## 2. Typed tag payloads (tc-core)

- `TagKind::GlobalEffect(Box<GlobalEffectTag>)`: `effect_type: Option<EffectType>` (the ten
  types PoB names: `Buff`, `Guard`, `Aura`, `Debuff`, `AuraDebuff`, `Curse`, `CurseBuff`,
  `Warcry`, `Link`, `Global`), `effect_name`, `cond` (`effectCond`), `enemy_cond`
  (`effectEnemyCond`), `mod_cond` (`modCond`), `stack` (`effectStackVar` with
  `effectStackLimit` or `effectStackLimitVar`), and the switches `allowTotemBuff`,
  `applyNotPlayer`, `applyMinions` and `remnant`. Any other field, or an unknown effect type,
  keeps the tag raw (`UnexpectedShape`), as every typed kind does. `Tag::is_global_effect`
  answers PoB's `tag.type == "GlobalEffect"` for both forms.
- `TagKind::IgnoreCond`: no payload. Both evaluate to the value unchanged (`EvalMod` has no
  branch for them).
- `SkillBuff` holds the typed tag and `EffectType` instead of a raw table and a string.

## 3. Stage `perform.buffs`

One stage, `perform::Buffs`, in a new `PerformStages` slot right after `perform.attributes`
(`perform.buffs|player|<main>|-|main|1`), before the pools: PoB runs the loop after
`doActorAttribsConditions` and before `calcs.defence`. It writes no output family; it mutates
the player's ModDB (buff mods), its conditions and its multipliers. Its mode is
`CalcEnv::buffs` (`env.mode_buffs`). Over the player's active skills in `activeSkillList`
order, it:

1. counts heralds and self-affecting auras by skill name (`Herald`, `AuraAffectingSelf`,
   `AffectedByHerald`);
2. collects each `Buff`, `Guard` and `Aura` buff whose `cond` holds on the skill mod list and
   whose `enemy_cond` holds on the enemy: scaled by `(1 + inc/100) × more × Magnitude` from the
   store PoB queries (the skill mod list for an active skill's own buff, else the ModDB), with
   `ExtraAuraEffect` mods for an aura, merged by name (`mergeBuff`: same parameters keep the
   larger number), setting `AffectedBy<name>` and `AffectedByAura`;
3. fills the guard slots, then adds every buff's mods to the ModDB and counts `BuffOnSelf`;
4. adds each `ExtraAura` mod that is not `onlyAllies`, scaled by the self effect.

All scales are read before any buff is added, as in PoB. **Order.** PoB adds the merged buffs
with `pairs`, whose order varies per process (crosscheck.md §15); the engine adds them in the
order each name first appears. Only float sums over buff mods of one stat could see the order.

## 4. Diagnostics

| Mechanic | When |
|---|---|
| `perform.curses_debuffs` | a `Debuff`, `AuraDebuff`, `Curse` or `CurseBuff` buff, or an aura's `ExtraAuraDebuffEffect` (M5-03) |
| `perform.warcry_buffs` | a `Warcry` buff (M5-19) |
| `perform.totem_auras` | an aura or extra aura while the main skill is a totem's |
| `perform.remnant_buffs` | a skill that generates remnants with Breach flame chaos gain, whose purple flame buff is built in the loop |
| `perform.guard_order` | two guards that are not Vaal: PoB's pick depends on `pairs` order |
| `perform.buff_keystones` | a buff adds a `Keystone` mod, which PoB merges again |
| `perform.charges_misc_buffs` | an added buff mod reads a value a later perform step sets |

`Link` buffs, minion buffs, party exports and allies' auras do not change the player's output; the party is
`party` (design note 0003 §2) and minions are M5-15's.

## 5. Shared blocks

`tc_moddb::scaled` (`ScaleAddMod`), `World::list` (`modDB:List`), the existing
`compareModParams` of buff separation (now shared), `unmodelled::Reads`.

## 6. Tests

Unit tests per step: scale and merge, guard slots, extra auras, each diagnostic, the
typed payload round trip and misfits. L4: every fixture is compared with its golden before and
after; the report names those that change.
