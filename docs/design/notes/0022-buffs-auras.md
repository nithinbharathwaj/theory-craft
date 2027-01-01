# 0022 · Buffs and auras stage (M5-02)

- Status: proposed with the implementation (first slice of M5-02).
- Task: PLAN M5-02; consumed by M5-03 (curses and debuffs), M5-15 (minions), M5-19 (warcries)
- Requires: M3-16 (offence in production), design notes 0013 and 0014 (a skill's buffs), 0021
  (the perform schedule)
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0001 §2,
  0002 and 0004

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| A skill's buffs: each mod with a `GlobalEffect` tag leaves the skill mod list for the buff its `effectType` and `effectName` name; the first such mod's tag configures the buff | `Modules/CalcActiveSkill.lua:1063-1145` |
| Heralds and auras affecting self: multipliers `Herald`, `AuraAffectingSelf`, condition `AffectedByHerald` | `Modules/CalcPerform.lua:2198-2212` |
| The skill buff loop: `Buff`, `Guard` and `Aura` buffs on the player; `calcs.getSkillBuffs` | `CalcPerform.lua:2340-2640`, `:121-131` |
| Guard slots; the buffs added to the player's ModDB, `BuffOnSelf` | `CalcPerform.lua:3340-3375` |
| Extra auras (`ExtraAura`) on the player | `CalcPerform.lua:3416-3437` |
| `ScaleAddList`, `mergeBuff`, `compareModParams` | `Classes/ModStore.lua:82-135`, `CalcPerform.lua:42-64`, `Modules/ModTools.lua:144-157` |
| `IgnoreCond`: `EvalMod` ignores it; only the config tab's "used" scan stops at it | `Modules/Calcs.lua:643`, `:704` |

## 2. Typed tag payloads (tc-core)

- `TagKind::GlobalEffect(Box<GlobalEffectTag>)`: `effect_type: Option<EffectType>` (the ten
  types PoB's loops name: `Buff`, `Guard`, `Aura`, `Debuff`, `AuraDebuff`, `Curse`,
  `CurseBuff`, `Warcry`, `Link`, `Global`), `effect_name`, `cond` (`effectCond`), `enemy_cond`
  (`effectEnemyCond`), `mod_cond` (`modCond`), `stack` (`effectStackVar` with
  `effectStackLimit` or `effectStackLimitVar`), and the switches `allowTotemBuff`,
  `applyNotPlayer`, `applyMinions` and `remnant`. `unscalable` is the shared tag field.
- Any other field, or an unknown effect type, keeps the tag raw (`UnexpectedShape`), as every
  typed kind does. At the pin no data or parser mod has one; only the Rallying Cry mods the
  warcry branch builds (`div`, `limit`) would, and warcries are M5-19's. A skill mod whose first
  `GlobalEffect` tag is raw leaves the skill mod list and is reported as
  `skills.global_effect_shape`; it is never kept as a plain mod.
- `Tag::is_global_effect` answers PoB's `tag.type == "GlobalEffect"` for both forms.
- `TagKind::IgnoreCond`: no payload. Both kinds evaluate to the value unchanged (`EvalMod` has no
  branch for them).
- `SkillBuff` holds the typed tag and `EffectType` instead of a raw table and a string. Setup's
  `IgnoreCond` mods and the config rules' `GlobalEffect` tags are built typed.

## 3. Stage `perform.buffs`

One stage, `perform::Buffs`, in a new `PerformStages` slot after `perform.attributes` and
before `perform.keystones_after_buffs`: PoB runs the loop after `doActorAttribsConditions`
(`:2073`) and adds the buffs before the second keystone merge (`:3475`) and the second
`doActorCharges` (`:3489`), the one the charge stage models (note 0021 §2). It writes no output
family; it changes the player's ModDB (buff mods), conditions and multipliers. It runs only when
`CalcEnv::buffs` has buffs (`env.mode_buffs`). Over the player's active skills in
`activeSkillList` order, it:

1. counts heralds and self-affecting auras by skill name (`Herald`, `AuraAffectingSelf`,
   `AffectedByHerald`); a herald whose name was counted already falls through to the aura test,
   as PoB's `elseif` does;
2. collects each `Buff`, `Guard` and `Aura` buff whose `cond` holds on the skill mod list and
   whose `enemy_cond` holds on the enemy, scaled by `(1 + inc/100) × more × Magnitude`:
   - `Buff` and `Guard` apply to a totem's skill only with `allowTotemBuff` (for the active
     skill's own buff, the skill data's `allowTotemBuff`). They skip the player with
     `applyNotPlayer` (or the skill data's `buffNotPlayer`), and a `Buff` also for a remnant
     buff that affects allies. The scale comes from the skill mod list with the skill's cfg for
     the active skill's own buff, else from the ModDB with PoB's `nil` cfg; a `Buff` adds
     `<Name>Effect` from the skill mod list, sets `AffectedBy<Name>`, and with the skill data's
     `thisIsNotABuff` does not count for `BuffOnSelf`.
   - `Aura` applies unless the skill data's `auraCannotAffectSelf`. The scale comes from the
     skill mod list; the ModDB's `ExtraAuraEffect` list mods (merged by parameters, values
     added) are scaled with it. It sets `AffectedByAura`, `AffectedBy<Name>` and, for a Vaal
     aura, the condition of the name without `Vaal `.
   - Each scaled list is merged by name (`mergeBuff`: a mod with the same parameters as an
     earlier one replaces it only when its number is larger).
3. fills the guard slots (Vaal Molten Shell alone, else every Vaal guard and one other), then
   adds every buff's mods to the ModDB, counting `BuffOnSelf` for each buff not marked;
4. adds each `ExtraAura` mod that is not `onlyAllies`, scaled by the player's
   `BuffEffectOnSelf` and `AuraEffectOnSelf`, counting `BuffOnSelf` unless `notBuff`.

`ScaleAddList` adds the list unchanged when the scale is exactly 1, and otherwise scales each mod
that is not `unscalable` with `tc_moddb::scaled`. Step 2 reads every scale before any buff is
added, as PoB does; step 4 reads the ModDB after.

**Order.** PoB adds the merged buffs and fills the guard slots with `pairs`, whose order varies
per process (crosscheck.md §15). The engine adds buffs in the order each name first appears.
Only a float sum over buff mods of one stat could see the order. The guard pick depends on it
when two non-Vaal guards are active, so that case is reported (§4).

## 4. Diagnostics

| Mechanic | When |
|---|---|
| `perform.curses_debuffs` | a `Debuff`, `AuraDebuff`, `Curse` or `CurseBuff` buff in any mode, or an aura's `ExtraAuraDebuffEffect` in effective mode (M5-03) |
| `perform.warcry_buffs` | a `Warcry` buff (M5-19) |
| `perform.remnant_buffs` | a skill that generates remnants with Breach flame chaos gain, whose purple flame buff `getSkillBuffs` builds in the loop |
| `perform.guard_order` | two guards that are not Vaal, and no Vaal Molten Shell |
| `perform.guards` | until M5-02c, a `Guard` buff that reaches the player |
| `perform.extra_auras` | until M5-02c, any `ExtraAura` mod on the player's ModDB, in every buff mode |
| `perform.buff_keystones` | a buff adds a `Keystone` mod, which PoB's second merge reads |
| `perform.charges_misc_buffs` | a buff's `cond`, or a scale mod on the ModDB or the skill mod list, reads a value an unmodelled step before the loop sets (the existing unmodelled scan) |

A totem's skill, and the totem copies of auras a totem main skill gets, are already reported as
`skills.totem_base` by skill setup. `Link` buffs, minion buffs, party exports and allies' auras
do not change the player's output.
The party is `party` (design note 0003 §2), and minions are M5-15's.

## 5. Delivery

- **M5-02a**: this note and the typed payloads (§2).
- **M5-02b**: the stage with steps 2 and 3 for `Buff` and `Aura`, and the diagnostics of §4.
  Until M5-02c, guards and extra auras are reported (§4), and herald reads by the unmodelled scan.
- **M5-02c**: the guards of steps 2 and 3, and steps 1 and 4.

Each slice keeps every L4 fixture at its golden or reports the mechanic it lacks.

## 6. Tests

Unit tests cover each step: scale and merge, guard slots, extra auras, each diagnostic, and the
typed payload round trip and misfits. The L4 fixture `aura-purity-of-fire-sorceress-l50`, a
self aura with increased aura magnitudes, pins the scale and `ScaleAddMod`'s truncation against
PoB's `defence.exit`, with `empty-sorceress-l50` as its control.
