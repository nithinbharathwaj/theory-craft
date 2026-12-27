# 0018 · Keystones, masteries and weapon sets (M5-21)

- Status: accepted with the implementation.
- Task: PLAN M5-21 (read by M5-04, M5-15, M5-32 and the flask and charm work)
- Binding: ADR-0001, `docs/standards/{rust,architecture}.md`, design notes 0002, 0003 and 0004

## 1. Behaviour reference (PoB @ 868135ae)

A keystone reaches a build in two parts. Setup gives the player a `Keystone` `LIST` mod naming
it: an allocated keystone node adds only that mod (`CalcSetup.lua:201-207`), and items and config
options add it too. `calcs.perform` then turns each named keystone into its mods
(`mergeKeystones`, `CalcPerform.lua:345-357`), three times:

| Call | When | Here |
|---|---|---|
| `:1411` | at the start of `perform` | `perform.keystones` |
| `:2069` | combat mode, after flasks and charms, before the attributes | none (§3) |
| `:3475` | after buffs, auras and curses, before `calcs.defence` | `perform.keystones_after_buffs` |

The mods merged are those of `tree.keystoneMap[name]` (`PassiveTree.lua:251-254`), keyed by the
keystone's name and its lower case: the node's parsed stats, without the allocation's weapon set
condition. The weapon set condition gates the `Keystone` mod instead.

## 2. Stages

Both are `perform::Keystones`, told apart by `KeystoneMerge`, and write no output family. The
schedule runs `perform.keystones`, `perform.attributes`, `perform.keystones_after_buffs`, then
the defence stages. The first merge lets keystone mods affect the attributes. The second picks up
keystones whose `Keystone` mod only applies once the attributes and their conditions are set, in
time for the pools.

Each merge tabulates the player's `Keystone` mods and, for each name not yet merged and known to
the tree, records the name and adds the node's mods:

- **Once per written name.** `State::keystones` (PoB's `env.keystonesAdded`) holds the names as
  the mods wrote them. As in PoB, the name and its lower-case form are different entries, so a
  keystone named both ways merges twice. Any other casing matches nothing.
- **Source.** The mods keep `Tree:<node id>`, unless the `Keystone` mod has a source that does
  not contain `tree` in any case; then they take that source. PoB calls this flag `fromTree`
  although it is true for the other sources, and tests for the substring, so an item whose
  source contains "Street" counts as the tree. PoB rewrites the source on its cached list; the
  engine rewrites a copy.
- A keystone with a line the mod source cannot answer is recorded, gets no mods and is reported
  as for any tree node.
- **Effect scan.** Every merged mod goes through the same effect scan as tree node mods
  (`tree.explode`, `tree.small_passive_effect`, `tree.node_effects`), and each mechanic is
  reported once per calculation, whichever stage finds it first.

Precise Technique's output (`CalcOffence.lua:2671`) reads the merged names, not the mods.

`State::keystones` starts empty with the `State`, which today serves one pass. PoB clears its
table on every `calcs.perform`, so a multi-pass schedule (M5-32) must reset the list together
with the ModDbs before each pass. Keeping it would skip the merge in every later pass.

## 3. The middle merge

PoB's `:2069` call catches keystones that flasks and charms grant, so that they affect the
attributes. The engine has no stage for it. **This is safe only while flasks and charms are not
modelled.** The task that adds them must add this merge after them and before
`perform.attributes`.

Until then `perform.keystones_after_buffs` reports `perform.charges_misc_buffs` when a
`Keystone` mod reads a condition, multiplier or output that the engine does not set (0004 §6):
PoB has set them by the last merge and may grant a keystone the engine does not. The first merge
reports nothing, because PoB has not set them at that point either.

## 4. Weapon sets

A node allocated for weapon set 1, 2 or 3 has its mods gated on `Condition:WeaponSet<n>`
(`CalcSetup.lua:340-358`); setup sets that condition for the active set. A spec with a
`WeaponSet` element numbered 4 to 9 is rejected as `Unsupported { feature: "weapon set" }`.

## 5. Masteries

The pinned tree has no mastery nodes, so a spec's `masteryEffects` selects nothing: the build
reader accepts the attribute and ignores it. A tree version with mastery nodes needs them
modelled.

## 6. Not covered

- **Minion keystones.** PoB adds the keystones in a minion's ModDb to that minion
  (`CalcPerform.lua:2085`, `:3632`). These stages merge for the player only (M5-15).
- **Legacy keystones.** PoB's map also holds the keystones of its legion tree that the main tree
  lacks (`PassiveTree.lua:442-448`; 28 names at the pin, from
  `Data/TimelessJewelData/LegionPassives.lua`). Our data has none of them, so a `Keystone` mod
  with any non-empty name that no node carries is reported once as `perform.keystones_legacy`.
  The parser only builds `Keystone` mods from real keystone names, so in practice an unknown
  name is a legacy keystone. An empty name or a non-string value is skipped silently, as PoB's
  map has neither.
