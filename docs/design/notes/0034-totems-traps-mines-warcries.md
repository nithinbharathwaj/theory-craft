# 0034 · Totems, traps, mines and warcries (M5-19)

- Status: proposed; implemented by M5-19 (`m5-19a` onwards).
- Task: PLAN M5-19
- Requires: the offence stages of note 0010, the buff loop of note 0022, the per-second costs of
  M3-16
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0010, 0013
  and 0022

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| The totem base: `totemLevel` and `skillTotemId` | `CalcActiveSkill.lua:363-399`, `:677-697` |
| Spell Totem's totem limit | `CalcActiveSkill.lua:760-764` |
| The totem limit and totems summoned before the buffs; the enemy's `TotemsSummoned` | `CalcPerform.lua:1507-1513` |
| A totem main skill's auras: `Totem<Name>` defences and resistances, the main skill's conditions | `CalcPerform.lua:2566-2600`, `:3434-3448` |
| Warcry buffs: empowers, `EmpoweringWarcryCount`, `AffectedBy<Name>`, the buff scaled by its uptime | `CalcPerform.lua:2415-2502` |
| `calcSkillCooldown`, `calcSkillDuration` | `CalcOffence.lua:414-438`, `:451-463` |
| `WarcryEffectMod` | `CalcOffence.lua:1774-1792` |
| Trap throwing, trap cooldown and trigger radius; mine laying, detonation and aura radius | `CalcOffence.lua:1887-1958`, `:2001-2068` |
| Totem placement, limit, life, energy shield, block and armour | `CalcOffence.lua:2069-2111` |
| The use rate of a trap, mine or totem's per-second cost | `CalcOffence.lua:6582-6589` |
| `minionLevelTable`, `monsterAllyLifeTable`, `totemLifeMult`, `TrapTriggerRadiusBase`, `MineDetonationRadiusBase`, `MineAuraRadiusBase` | `constants.json` |

Done means: on `offence-totem-shockwave-warrior-l50`, `offence-warcry-infernal-warrior-l50` and
`offence-exert-earthquake-warrior-l50`
every key of §2's families, the totem resistances and the per-second costs matches PoB bit for
bit, written where PoB writes it and absent where it does not, and the traces' player state after
the buffs (the warcry's conditions, multipliers and mods) matches. No skill at the pin sets the
`trap` or `mine` flag, so their branches are pinned by unit tests from PoB's formulas (§6).

## 2. Stages and families

| Stage | Change | Writes | State it mutates |
|---|---|---|---|
| `setup.skills` | a totem skill's totem base | none | skill data `totemLevel`; the skill's totem id |
| `perform.attributes` | the totem limit after the enemy modifiers | `Totems` | the enemy's multiplier `TotemsSummoned` |
| `perform.buffs` | totem auras, warcry buffs | none | the main skill's `AffectedBy<Name>` and `AffectedByAura`; the player's `Num<Name>Empowers`, `Multiplier:EmpoweringWarcryCount`, `AffectedBy<Name>` and the warcry's mods |
| `offence.skill_data` | trap, mine and totem stats, `WarcryEffectMod` | `OffenceSkill`, `Totems` | skill data `timeOverride` |
| `offence.per_second_costs` | the use rate of traps, mines and totems | `OffenceCosts` | none |

`Totems` is a new actor family, `ActiveTotemLimit` and `TotemsSummoned`, which perform and
offence both write. `OffenceSkill` gains `TotemPlacementSpeed`, `TotemPlacementTime`,
`TotemLifeMod`, `TotemLife`, `TotemEnergyShield`, `TotemBlockChance`, `TotemArmour`,
`WarcryEffectMod`, the trap stats (`TrapThrowingSpeed`, `TrapThrowCount`, `TrapThrowingTime`,
`TrapCooldown`, `TrapTriggerRadius`, `TrapTriggerRadiusMetre`) and the mine stats
(`MineLayingSpeed`, `MineThrowCount`, `MineLayingTime`, `MineDetonationRadius`,
`MineDetonationRadiusMetre`, `MineAuraRadius`, `MineAuraRadiusMetre`).

**The totem base.** A `SummonsTotem` skill is its own base at its level; a skill whose granted
effect is `UsedByTotem` takes its gem's granted effect at its own level. `totemLevel` is
`minionLevelTable[level]`, 1 past the table, set before the skill's `SkillData` mods, which may
replace it. The totem id is the skill's `skillTotemId`, else the base's, else 2 for a green gem,
3 for a blue one and 1 otherwise. A totem skill of neither type has no base and `totemLevel` 1.
A totem through a support (PoB's third branch) and Spell Totem's limit stay `skills.totem_base`.

**The totem limit in perform** is evaluated once per totem skill but always from the *main*
skill's mod list, as PoB does; the maximum over those skills is kept, and the enemy's multiplier
is the maximum of `TotemsSummoned`. A main skill that is not a totem with a totem skill elsewhere
therefore gives 0 unless its own list has a limit.

**Totem auras.** With a totem main skill and neither `SelfAurasCannotAffectAllies` nor
`SelfAuraSkillsCannotAffectAllies`, each aura sets the main skill's `AffectedBy<Name>` and
`AffectedByAura` and adds, under `Totem <Name>`, a copy named `Totem<Name>` of each extra and own
aura mod named `EnergyShield`, `Armour`, `Evasion` or ending in PoB's pattern `Resist?M?a?x?$`
(`…Resist`, `…ResistMax` and their truncations), its value scaled by
`max(0, (1 + inc/100) × more × Magnitude)` of `AuraEffect`, `BuffEffect` and
`AuraBuffEffect`: a whole value is rounded to 2 places then
truncated, any other multiplied. The empty `Totem <Name>` list still counts a `BuffOnSelf`. An
`ExtraAura` mod not named `Speed`, `CritMultiplier` or `CritChance` adds itself unscaled as
`Totem<Name>`, or `Condition:Totem…` for a condition.

**Warcry buffs**, in buff mode, read the player's power (override, else `BASE × (1 + INC/100)` at
least `MinimumWarcryPower`), the skill's `WarcryPowerCap` and `WarcryPowerPer`; the empowers are
`floor(min(power, cap) / per)` plus `<Name>EmpoweredAttacks` with the main skill's cfg, where
`<Name>` drops ` Cry`, `'s` and spaces; above 0 they add `(base + ExtraEmpoweredAttacks) ×
More(ExtraEmpoweredAttacks)` as `Num<Name>Empowers` and, once per buff name, 1 to
`Multiplier:EmpoweringWarcryCount`. Unless `CannotShareWarcryBuffs`, the uptime is 1 with
`Condition:WarcryMaxHit`, else `min(calcSkillDuration / calcSkillCooldown, 1)`; unless
`CannotGainWarcryBuffs` or `applyNotPlayer`, the player gains `AffectedBy<Name>` and the buff's mods
scaled by `(1 + inc/100) × more × Magnitude × uptime` of `BuffEffect`, `BuffEffectOnSelf` and
`BuffEffectOnPlayer` (more without the last). `warcryPowerBonus` (a `div` on the tag, which
keeps the engine's tag raw, so the mod never leaves the skill's list) is reported as
`perform.warcry_buffs` when setup separates the global effects; no warcry at the pin has a `div` and
Rallying Cry is not in the data. The minion side and the party export follow the buff loop's
other effects, which the minion and party mechanics report.

**Exerts**, in buff mode for an attack that is not `NeverExertable`, `Triggered`,
`OtherThingUsesSkill` or `Retaliation`, walk the player's skills once per skill and warcry:
Ancestral Cry (for `MeleeSingleTarget`), Infernal Cry (`Melee`) and Seismic Cry (`Slam`) write
the warcry's `calcSkillDuration`, `calcSkillCooldown` and `calcWarcryCastTime` from its own list,
its count (`NumAncestralExerts`, `NumInfernalEmpowers`, `NumSeismicExerts` on the player) and its
uptime `min(100, min(count / Speed / (cooldown + cast time), 1) × 100 × stored uses)`, where the
stored uses are `storedUses`, else `AdditionalCooldownUses` (PoB's `storedUses or 0 + …`), and add
it to `GlobalWarcryUptimeRatio`. Infernal Cry adds `InfernalExtraFireDamage` × its uptime (100
at the warcry max hit) as melee `DamageGainAsFire`; perform puts that extra fire on the player
from the first Infernal Cry (`CalcPerform.lua:1620-1625`). Seismic Cry adds `AreaOfEffect` MORE
from `SeismicMoreAoE`, which no mod at the pin gives; a value other than 0 is reported, since the
area is not recalculated. Only `NumInfernalEmpowers` is written at the pin, so Ancestral and
Seismic Cry always have no exerts. Intimidating, Rallying and Battlemage's Cry are not in the
data at either pin; their names are reported.

**Traps and mines** follow PoB's formulas: the throwing (laying) speed is `1 / base time`, over
the skill's time modifier when it is above 0, times `calcLib.mod` of the speed and the action
speed; a mine's speed is divided by `1 + 0.1 × (count − 1)` for a count of at least 1; both are
capped at the server tick rate; `timeOverride` is the time over the count (over both counts for
a mine that throws traps). A trap with a cooldown, own or added, sets `TrapCooldown` and skips
the skill's ordinary cooldown, PoB's `elseif`.

## 3. Schedule

No stage is added and none moves: each change sits inside the stage at PoB's position (§1).
The totem limit runs after `enemy_modifiers::apply` and before the attribute conditions, so the
unmodelled-read scan of every later perform stage sees it set; `TotemsSummoned` and
`ActiveTotemLimit` leave `unmodelled.rs`'s lists.

## 4. Shared blocks

`area_mod` and `radius`, `CooldownInputs`, `Scaler`, `Mods`, `Tables`. One new pure block,
`tc_core::calc::totem_trap_mine`: the throwing, laying and placement speeds and the totem life,
each order-sensitive product in PoB's order. `calcSkillDuration` without tick rounding and
`calcSkillCooldown` are one helper each in `offence::skill_data`, which the warcry buffs reuse.

## 5. Unsupported until their task

| Mechanic | Reported when | Owner |
|---|---|---|
| `skills.totem_base` | a totem through a support, Spell Totem's limit | a follow-up task |
| `offence.warcries` | a minion's exerts, Seismic Cry's added area, Intimidating, Rallying or Battlemage's Cry (`CalcOffence.lua:3589-3812`) | a follow-up task |
| `perform.warcry_buffs` | a warcry buff mod whose `GlobalEffect` tag stays raw (a `div` power bonus) | a follow-up task |
| `offence.skill_type_stats` | brands, corpses, remnants, hazards | M5-19 does not own them |

`TotalTotemLife` and `TotemAllyDamageMitigation` (`CalcDefence.lua:3111-3121`) are EHP inputs
and belong to M5-07.

## 6. Tests

- Unit: the pure block against values derived from PoB's formulas, including the trap and mine
  branches no fixture reaches (cooldown, count override, mine throwing traps, the tick cap).
- Stage: the totem base (each branch), the perform limit from the main skill, totem auras with a
  scaled resistance, a warcry buff's empowers and uptime.
- Crosscheck: the totem and warcry fixtures above and `offence-exert-earthquake-warrior-l50`
  (Earthquake exerted by Infernal Cry and Seismic Cry), compared omission-sensitively against their goldens for
  §2's keys (`crates/engine/tests/totems_warcries.rs`), and the warcry buff, empowers and enemy
  totem count perform leaves against the traced `offence.entry` state.

## 7. Pin catch-up (868135ae → 60e8e7c4b)

- `calcSkillDuration` drops `DamagingAilmentDuration` (`:472-475`): the warcry uptime changes.
- Gain on hit is zeroed only for totems and fake hits (`:4901`): `offence.leech` changes.
- `ThrowsTrap`/`TriggeredByTrap` add the `Trap` keyword (`CalcActiveSkill.lua:704`); skills of
  those types appear, still without the `trap` flag.
- `SoulEater` adds `WarcrySpeed` per stack (`CalcSetup.lua:1020`).
- The trap, mine and totem blocks and the exert loop of `CalcOffence.lua`, the totem limit, the
  warcry buffs and Infernal Cry's extra fire of `CalcPerform.lua` do not change. The mod cache
  adds parses the exerts read through warcry power and cooldown: "increased total Power counted
  by Warcries" (`WarcryPower` INC) and "increased Warcry Cooldown Recovery Rate"; the warcries in
  the data stay Ancestral, Fortifying, Infernal and Seismic Cry.
