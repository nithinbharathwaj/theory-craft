# 0036 · Party tab (M5-33)

- Status: proposed with the implementation (first commit of M5-33).
- Task: PLAN M5-33
- Requires: M5-02 and M5-03 (design notes 0022 and 0026: the skill buff loop, `mergeBuff`, the
  curse slots)
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0002, 0003
  §2, 0022 and 0026, `docs/design/crosscheck.md` §3.5

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| The saved `Party` section: one `ImportedBuffs` element per list, read by its `name` | `Classes/PartyTab.lua:516-573` (`Load`), `:575-668` (`Save`) |
| Each list's text read into the party actor and the party's enemy list | `PartyTab.lua:718-982` (`ParseBuffs`) |
| A list line read as a mod | `Modules/ModTools.lua:95-142` (`parseTags`, `parseFormattedSourceMod`) |
| The party's enemy list added after the config's | `Modules/CalcSetup.lua:1052-1053` |
| `env.partyMembers`: the party actor | `Modules/CalcPerform.lua:1429-1430` |
| A player aura skipped for an ally's stronger one | `CalcPerform.lua:2527`; its debuff zeroed, `:2690` |
| The allies' other effects, auras, aura debuffs, warcries and links | `CalcPerform.lua:3045-3166` |
| The allies' curses, put in the slots after the player's | `CalcPerform.lua:3224-3245`, `:3254` |
| The allies' extra auras | `CalcPerform.lua:3453-3465` |
| Party member stats read by the player's calculation | `CalcPerform.lua:800` (fortification), `:1097` (endurance charges); `Modules/CalcDefence.lua:1011-1028` (block), `:1893` (movement speed), `:3159-3161` (allied energy shield); `Modules/CalcOffence.lua:835-836` (enemy resistance), `:4002-4003` (main hand crit) |

The export side (`buffExports`, `ExportedBuffs`, `enableExportBuffs`) writes text for other
builds and changes no output of this one. It is not modelled.

**PoB 0.28.1 (`60e8e7c4b`).** `PartyTab.lua` changes in two places, neither of which reads
party data into a calculation: the import code's two error messages (`:198`, `:201` at the pin)
no longer name a file, and `Save` (`:651-667`) moves its `lastContent` and `modFlag` bookkeeping
into a new `ResetModFlags`. `CalcPerform`, `CalcSetup`, `CalcDefence`, `CalcOffence` and
`ModTools` change no party line. A pin bump to 0.28.1 owes this note nothing.

## 2. Build model (`tc-build`)

`Build::party` holds the section as PoB loads it: the `ImportedBuffs` elements with a name PoB
reads (`PartyMemberStats`, `Aura`, `Curse`, `Warcry Skills`, `Link Skills`, `EnemyConditions`,
`EnemyMods`), in document order, each with its text (`node[1] or ""`). PoB reads a repeated name
again into the same list, so order and repeats are kept. An element whose first child is an
element and not text is a load PoB fails (`ParseBuffs` matches on a table): it is a
`BuildError::Unsupported`. `ExportedBuffs` and the section's attributes only drive the UI.

## 3. Reading the lists (`tc-engine`, `party`)

The lists are read once, by the setup stage `setup.party|enemy` (§4), into a `PartyMembers` that
the state holds for the perform and offence stages. Reading follows PoB to the character:

- **Lines.** `gmatch("([^\n]*)\n?")` yields the text split at `\n`, plus one empty line when the
  text is not empty and does not end with `\n`. Mod fields split at `|` the same way; tag groups
  at `,` and tags at `/`, dropping empty pieces.
- **Mods** (`parseFormattedSourceMod`): at least four fields; value `true`, else `tonumber`, else
  0; flags and keyword flags by their single PoB name from the data's enum tables, else 0 (a
  comma-joined list of names reads as 0, as in PoB); tags `name=value` with `name` letters only,
  every value a string except `true` and `threshold` (a number). Tags are decoded from that table
  as it is, so they encode back to the mod PoB holds. A tag the typed model cannot hold with
  string fields (a `Multiplier` `div`, a `SkillType` index, a `varList`) is reported (§6) and its
  mod dropped.
- **Buff lists** (`Aura`, `Curse`, `Warcry Skills`, `Link Skills`): PoB's line state machine
  (`Name`, `Effect`, `isMark`, `Stats`, the curse limit, `---`, comments, `extraAura`,
  `otherEffects`), grouping each mod by the `effectType` of its `GlobalEffect` tag, the `Vaal`
  subgroup, the larger effect winning for a repeated name, and the source and link rewrites
  (`Item:<n>:` to `Party - `, unknown `Skill:` ids, `Parent` to `PartyMember`). Groups are kept
  by name in name order (§5).
- **Member stats**: a line without `=` is a flag of the party actor's ModDB; `k1.k2=v`, `k|tags=v`
  (`percent`, `max`) and `k=v` set the party actor's output.
- **Enemy conditions and mods**: `Condition:` becomes `Condition:Party:` on a `FLAG` mod with
  source `Party`; an enemy mod line gets source `Party<source>`.

A list PoB fails to load (a crash in `ParseBuffs` or in its label: an aura effect that is not a
number, an enemy mod before any name line, a `Vaal` warcry, a source PoB cannot rewrite) is
reported and the whole party is left out, as PoB loads no build then.

## 4. Stages

| Where | What |
|---|---|
| `setup.party\|enemy`, new, after `setup.config\|enemy` | reads the lists (§3) into the state, adds the enemy list to the enemy |
| `perform.buffs` (design note 0022 §3) | a player aura is skipped when an ally's aura of the same name has a larger effect, unless `AlliesAurasCannotAffectSelf`; a player aura debuff is zeroed when an ally's is larger; after the loop, the allies' other effects, auras, Vaal auras, aura debuffs (effective mode), warcries and links merge into the buffs and debuffs by name unless the player is already affected; the allies' curses join the slots after the player's at priority 0, scaled by the enemy's `CurseEffectOnSelf` unless a mark, rounded to nearest; the allies' extra auras are added last, scaled by the player's buff and aura effect on self |
| `perform.misc_buffs` | `PartyMemberFortifyEqualToYours`: the party's `FortificationStacks` |
| `perform.charges` | `PartyMemberMaximumEnduranceChargesEqualToYours`: the party's `EnduranceChargesMax` |
| `defence.speed` | `MovementSpeedEqualHighestLinkedPlayers`: the party's `MovementSpeedMod` |
| offence `calcResistForType` | `Enemy<Type>ResistEqualToYours` on the party: the party's `<Type>Resist` |
| `offence.crit` | `MainHandCritIsEqualToPartyMember`: the party's `MainHand.CritChance`, else 0 |

No minion actor exists before M5-15, so the party's buffs on a minion are M5-15's. The block,
movement and allied energy shield reads of `CalcDefence.lua:1011-1028` and `:3159-3161` sit in
stages of the M5-06 to M5-08 stacks, which report `party` there today; they take the party
actor from the state once both stacks are on main.

## 5. Order

PoB keeps the allies' groups in tables keyed by name and walks them with `pairs`, whose order
varies per process (crosscheck.md §3.5). The engine walks them in name order. As in design notes
0022 §3 and 0026 §3, only float sums of one stat over two buffs could see the order, with two
exceptions it reports: two group names in one walk that set the same `AffectedBy` condition
(the first one wins in PoB), and allies' curses of one kind that outnumber the free slots (an
ally's curse, at priority 0, takes only a free slot, so which ones do follows the walk).

## 6. Reported (`Unsupported`)

| Mechanic | When |
|---|---|
| `party.unreadable` | a party list PoB fails to load (§3) |
| `party.mod_text` | a list line PoB reads as a mod the model cannot hold: an unknown mod type, or a tag whose string fields the typed tag rejects |
| `party.order` | two allies' groups in one walk set the same condition, or allies' curses outnumber the free slots (§5) |
| `party.unreadable`, at calculation | a value PoB's calculation raises on: a nil or non-numeric effect it reads, a table where it reads a number, a warcry mod without tags, a `Vaal` entry where a walk expects a buff, a party read on an actor without the party |
| `party.minion` | the main skill has a minion and the allies have auras, other effects, extra auras, warcries or links, which PoB also gives the minion (M5-15) |

`party` itself is no longer reported.

## 7. Tests

Unit: line and field splitting, the mod reader (value, flags, tags, sources), the buff list
state machine (each mode, repeats, `Vaal`, `SKIP`, comments, `extraAura`, `otherEffects`), the
member stats forms, and each stage's branches with hand-built party data. L4: fixtures whose
`Party` section carries member stats, auras, an aura debuff, a curse, a mark, a warcry, a link,
enemy conditions and enemy mods with values PoB applies, compared with their goldens and traces,
omissions included.

## 8. UI

Editing party data in the web app is not part of M5-33. It needs one text area per list
(the seven names of §2), as PoB's tab has, written into the `Party` section of the build XML,
and the `party.*` diagnostics shown as for the other mechanics.
