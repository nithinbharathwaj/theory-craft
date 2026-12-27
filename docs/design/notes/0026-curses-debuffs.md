# 0026 · Curses and debuffs (M5-03)

- Status: proposed with the implementation (first commit of M5-03).
- Task: PLAN M5-03
- Requires: M5-02 (design note 0022: the skill buff loop, `mergeBuff`, scaling)
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0002, 0003,
  0004, 0010 and 0022

## 1. Behaviour reference (PoB @ 868135ae, `Modules/CalcPerform.lua`)

| What | Lines |
|---|---|
| `Debuff` and `AuraDebuff` in the skill buff loop: stack count, scale, `mergeBuff` into `debuffs` | `:2640-2708` |
| An aura's `ExtraAuraDebuffEffect` mods when the skill has no `AuraDebuff` | `:2602-2637` |
| `Curse` and `CurseBuff` in the loop: `SelfCast<name>`, Hexproof, the curse's flags and scale | `:2709-2757` |
| Extra curses (`ExtraCurse`), after the early `doActorCharges` | `:3175-3222` |
| Curse and mark limits, the slots, the curses that ignore the limit | `:3247-3337` |
| Debuffs and curses added to the enemy, `CurseOnEnemy`, `Cursed`, `Marked` | `:3380-3405` |
| Curse priority | `determineCursePriority` `:730-761`, `Modules/Data.lua:351` |

Done is the M5-03 slice that M5-27 creates. Until then the L4 fixtures are compared by hand:
`port-skills-contagion-cost-efficiency-witch-l50` is the only one with a curse or debuff skill
(Contagion's `Debuff`).

## 2. Where it runs

In `perform.buffs` (design note 0022 §3), not in a stage of its own. PoB gathers curses and
debuffs in the same loop as buffs, one skill at a time, and fixes the curse slots before it adds
any buff to the ModDB. A separate stage would either read the curse scales after the buffs are
added or before the loop's earlier conditions are set. So the loop gathers all four kinds, and
`apply` adds them in PoB's order: guards and buffs to the player, debuffs to the enemy, then
curses. Everything stays before `perform.keystones_after_buffs` (PoB `:3474`).

PoB's early `doActorCharges` (`:3175`) sits between the loop and the curse limit. The engine
has no charge stage there; a curse limit read that depends on charges is reported (§4).

## 3. What it does

1. **Debuffs** (`mode_effective`, stack count above 0): stack count from `effectStackVar`
   (capped by its limit) or `skillData.stackCount` or 1; conditions `AffectedBy<name>` on the
   enemy and the player; scale `(1 + inc/100) × more` from `DebuffEffect`, `Magnitude` and
   `<Name>Magnitude` (`Debuff`), or from `AuraEffect`, `BuffEffect`, `DebuffEffect` and
   `Magnitude`, 0 under `SelfAurasOnlyAffectYou` (`AuraDebuff`, with the merged
   `ExtraAuraDebuffEffect` mods); scaled by scale × stacks; `Multiplier:<name>Stack` when
   stacked; merged by name. An aura without an `AuraDebuff` merges its `ExtraAuraDebuffEffect`
   mods unscaled, as PoB does.
2. **Curses**: `SelfCast<name>` (not triggered, not an aura); in effective mode unless the
   enemy is Hexproof and nothing ignores it, or always for a mark. Scale: `CurseEffect` of the
   skill plus the enemy's `CurseEffectOnSelf` (plus `AuraEffect` for an aura), times the
   enemy's `More` unless a mark; 0 for an aura under `SelfAurasOnlyAffectYou`. Rounded to
   nearest. A `CurseBuff` is scaled again by the player's `BuffEffectOnSelf` and goes to the
   player.
3. **Slots**: `EnemyCurseLimit` and `EnemyMarkLimit` read before any buff is added. Curses and
   marks fill their slots in loop order; then the curses that ignore the limit, and those under
   `SocketedCursesAdditionalLimit`, are appended. An aura's curse is skipped under
   `SelfAurasOnlyAffectYou`.
4. **Apply**: debuffs to the enemy; `CurseOnEnemy` = curses (not marks) in slots; for each slot
   `Cursed` (and `Marked`) on the enemy, its mods on the enemy, its buff mods on the player.

**Order.** PoB adds the debuffs with `pairs`, whose order varies per process (crosscheck.md
§3.5); the engine adds them in the order each name first appears. Only float sums of one enemy
stat over two debuffs could see the order. The curse lists are arrays: their order is fixed.

## 4. Not modelled (`Unsupported`)

| Mechanic | When |
|---|---|
| `perform.curse_priority` | a slot's outcome depends on curse priority: a curse meets one of the same name, or finds every slot taken. Priority needs `data.cursePriority`, which the data dump lacks |
| `perform.extra_curses` | an `ExtraCurse` mod: PoB builds the curse's gem mods there |
| `perform.charges_misc_buffs` | `CurseLimitIsMaximumPowerCharges`, or a curse limit or scale read of a value a later step sets |

Minion curses, `CurseBuff` mods on a minion, party curses and `debuffSkill` are not modelled:
they change no player output (minions are M5-15's, the party is `party`).

## 5. Shared blocks

`BuffSet` (`mergeBuff`) for debuffs, `ExtraAuraEffect`'s merge for `ExtraAuraDebuffEffect`,
`tc_moddb::scaled` with `Rounding::Nearest`, `unmodelled::Reads`.

## 6. Tests

Unit: the slot filler (limits, marks, same name, ignore and socketed limits, priority cases).
Integration (`crates/engine/tests/curses.rs`): Despair, a mark and Contagion from their gems
with scale mods, Hexproof, the limit, `CurseBuff`, the diagnostics. L4: every fixture compared
with its golden before and after.
