# 0021 · Charges, warcry power and misc buffs (M5-04)

- Status: accepted with the implementation.
- Task: PLAN M5-04
- Binding: ADR-0001 §4 and §5, `docs/standards/{rust,architecture}.md`, design notes 0002 and
  0004

## 1. Behaviour reference (PoB @ 868135ae)

All in `Modules/CalcPerform.lua`.

| Step | Lines |
|---|---|
| Warcry power, in `calcs.perform` | `:1458-1466` |
| `applyEnemyModifiers`, and the early calls of it | `:765-782`, `:1468-1472` |
| `doActorAttribsConditions` for the player | `:2073` |
| `doActorCharges` | `:1072-1228`, called at `:3175`, `:3489` (minion `:3492`, enemy `:3610`) |
| `doActorMisc` | `:784-1070`, called at `:3490` (minion `:3493`, enemy `:3611`) |

## 2. Schedule

`perform.attributes` → `perform.charges` → `perform.misc_buffs` → `defence.pools`, all for the
player. The `AfterDefence` row of `checkpoint_map.toml` lists them in this order.

- **Warcry power** is the first step of `perform.attributes`, not a stage: PoB writes it before
  the attributes, whose mods may read it, and no PoB call separates the two.
- **Charges** run after the attributes, as in PoB: an attribute mod that reads a charge count
  reads none. They run before the misc buffs and the pools, which read the counts.
- **Misc buffs** run after the charges and before the pools, whose inputs include their mods.
- PoB also calls `doActorCharges` early (`:3175`), so that the buff, aura and curse steps see the
  counts. The engine models none of those steps and runs the stage once.

## 3. Output families

| Family | Keys | Written by |
|---|---|---|
| `Warcry` | `WarcryPower` | `perform.attributes` |
| `Charges` | 41: the limits and durations, the counts, the removable counts, the two totals | `perform.charges` |
| `MiscBuffs` | `FortificationStacks`, `ElusiveEffectMod`, `RageEffect`, `Rage`, `MaximumRage`, `InherentRageLossDelay`, `InherentRageLoss` | `perform.misc_buffs` |

The pool stage's feedback check (note 0004 §6) counts all three as written before it, and the
unmodelled-read scan no longer lists their conditions, multipliers and outputs.

## 4. Warcry power

A `CryWolfMinimumPower` flag with a `WarcryPower` `BASE` sum below 10 adds an `OVERRIDE` of 10.
`WarcryInfinitePower` adds one of 999999. The output is the override, else the `BASE` sum, and
is also the multiplier `WarcryPower`.

## 5. Charges

Not gated on combat. In PoB's order:

1. Minimum, maximum and duration of power, frenzy and endurance charges. A linked maximum
   (`MaximumFrenzyChargesIsMaximumPowerCharges`,
   `MaximumEnduranceChargesIsMaximumFrenzyCharges`) adds an `OVERRIDE` mod with the flag's
   source, unless one exists from that source category. Only the endurance override is clamped
   to 0.
2. The maxima of the other kinds, and the limits of the Brutal, Absorption and Affliction
   charges.
3. All counts start at 0. `Minimum…IsMaximum…` flags raise the minima.
4. Each main kind: the override or maximum when used, at least the minimum, or converted to its
   alternate. Then the removable count. `ExtraConsumablePowerCharges` adds to the removable
   power charges when those are above 0.
5. The other kinds, `HaveMaximum…Charges` (which changes a count, not its removable count), and
   the totals.

The stage writes the `Charges` outputs, the two linked-maximum mods, and 20 multipliers:
`PowerCharge`, `PowerChargeMax`, `FrenzyCharge`, `EnduranceCharge`, the `Removable…` three,
`TotalCharges`, `RemovableTotalCharges`, and one per other kind. It sets no condition.
`InspirationCharges` is set for the player only.

## 6. Misc buffs

Everything runs only in combat (`mode_combat`, the `Combat` condition). In PoB's order:

| Block | Writes |
|---|---|
| Minimum rage | multiplier `Rage` |
| Fortification | condition `Fortified`; `FortificationStacks`; mods; multiplier `BuffOnSelf` + 1 |
| Onslaught, Unholy, Chaotic Might, Bloodwell, Adrenaline, Convergence, Her Embrace | mods; condition `HerEmbrace`. `Bloodwell` adds none and reports `items.flasks`: its gain scales with mana flask charges |
| Elusive | `ElusiveEffectMod`; mods; condition `Elusive` |
| Wither, Incision, Fully Broken Armour | enemy mods; `Condition:CanWither` and own Withered mods. Under `WitheredAddsChaosHitDamageTaken` or `WitheredAddsFireHitDamageTaken`, Wither also adds that hit damage taken from the player's stack (`WitherPlayerEffectStack`) |
| Blind, Freeze, Unravelling | own mods |
| Leech at full life or energy shield | conditions `Leeching`, `LeechingLife`, `LeechingEnergyShield` |
| Rage | the five rage outputs; mods, `Multiplier:Rage`, `Multiplier:RageEffect` and `Condition:HaveMaximumRage` among them |
| Covered in Ash and Frost, the presences, Soul Eater | enemy and own mods |

`applyEnemyModifiers` runs where PoB first calls it (`:1468`): in the attribute stage, right
after warcry power, adding the nested mod of each `EnemyModifier` to the actor's enemy. Its
cache makes the call in `doActorMisc` skip them, and no modelled step adds an `EnemyModifier`
in between, so this stage does not call it.

## 7. Not modelled

Reported as `Unsupported` when the input is present:

| Input | Mechanic | Why |
|---|---|---|
| `Chill` on the player | `perform.charges_misc_buffs` | the game data has no `nonDamagingAilment` table |
| `Fanaticism` | `perform.main_skill_conditions` | needs the main skill's `selfCast` |
| `Elusive` with a `NightbladeSupportedElusiveEffect` `INC` mod | `perform.main_skill_conditions` | needs the main skill's `SupportedByNightblade` |
| `Multiplier:ExtraConsumablePowerCharges` with removable power charges | `perform.main_skill_conditions` | PoB sums it with the main skill's cfg; the engine adds the sum without one |

Not reported by these stages:

- The minion and enemy passes of `doActorCharges` and `doActorMisc`, the enemy's `Slowed` check
  included. A mod that reads `Slowed` reports `perform.charges_misc_buffs`.
- Flask-granted Onslaught, party and parent fortification,
  `PartyMemberMaximumEnduranceChargesEqualToYours` and mana burn: each needs items, the party
  tab, a minion or a config input, which setup reports (note 0003).
- `Cruelty` and Phantasmal Might (`BuffOnSelf`): a mod that reads the multiplier reports
  `perform.charges_misc_buffs`.
- The per-skill warcry power of the buff step (`:2419`).

## 8. Tests

- `crates/engine/tests/charges.rs` and `misc_buffs.rs`: each stage on hand-built ModDbs.
- `crates/engine/tests/attributes.rs`: warcry power is written before the attributes read it.
- `crates/crosscheck/tests/m1_slices.rs`: on the fixtures of slices `M1-18` to `M1-20`, every
  `Charges` and `Warcry` key matches the golden byte for byte, and every `MiscBuffs` key is
  absent.
