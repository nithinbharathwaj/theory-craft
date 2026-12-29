# 0035 · Tree jewels and radius jewels (M5-20)

- Status: proposed; implemented by M5-20 (`m5-20a` onwards).
- Task: PLAN M5-20
- Requires: the setup stages of note 0003, the tree pass of `setup.tree`, the gear stage
  (M2-30), the mod parser's `JewelFunc` answers (note 0007 §7.6)
- Binding: ADR-0001 §4, §5 and §8, ADR-0002 §3 and §6, `docs/standards/{architecture,rust}.md`,
  crosscheck §4 and §9.3

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| `jewelRadii`, `setJewelRadiiGlobally`, `resolveTimeLostRadiusIndex` | `Modules/Data.lua:650-732` |
| Time-Lost item mods get their `Small`/`Notable … also grant` prefix | `Modules/Data.lua:753-766` |
| `nodesInRadius` of each socket and keystone | `Classes/PassiveTree.lua:370-427` |
| `Sockets` in the saved spec | `Classes/PassiveSpec.lua:130-152`, `Save` `:354-370` |
| Socket slots, in node id order after the item slots | `Classes/ItemsTab.lua:338-351` |
| A jewel socket's checks | `ItemsTab.lua` `IsItemValidForSlot` `:2660-2690` |
| `Radius:` label to radius index; `Variable` deferred to `JewelData` | `Classes/Item.lua:891-903`, `:1890-1895` |
| `jewelData.funcList` from `JewelFunc` mods | `Item.lua` `BuildModList` `:2830-2839` |
| Socketed tree jewels, limits, the radius list and its extra nodes | `Modules/CalcSetup.lua` `initEnv` `:1237-1400` |
| Corrupted jewel effect, `runRadiusJewelFunc` scaling | `CalcSetup.lua:117-162`, `:1393-1399` |
| The two radius passes of a node, Time-Lost cache, weapon sets, small and notable effect | `calcs.buildModListForNode` `:184-409` |
| Extra radius nodes and the final call of each function | `calcs.buildModListForNodeList` `:412-459` |
| `defaultRadiusJewelFunc` | `CalcSetup.lua:751-758` |
| The function families | `Modules/ModParser.lua:30-48` (`getSimpleConv`), `:7128-7301` (other), `:7286-7325` (per stat), `:7326-7379` (threshold) |

Done means: on the radius-jewel fixtures (§6) every output key and every mod of `mods.json`
matches the golden, with a jewel whose function changes allocated nodes, unallocated nodes in its
radius and its own mods, and a control without the jewel.

## 2. Data v2

- **Radii.** `dump_data` writes `jewel_radius.json`: PoB's `data.jewelRadius` for the tree version
  (`inner`, `outer`, `label`, `increased`, in index order), `data.maxJewelRadius`, and for every
  socket and keystone PoB gives `nodesInRadius`, the node ids in each radius, sorted. The ids are
  dumped, not recomputed: the set depends on PoB's own bounding box (`maxJewelRadius` takes the
  scaled outer radius only when it beats the previous scaled value) and its exclusions (charm
  sockets, `containJewelSocket`, `noRadius`, masteries, proxies). `tc-data` reads it as
  `GameData::jewel_radii()` and `nodes_in_radius(node, index)`; it computes nothing.
- **Jewel function identity.** An oracle `JewelFunc` answer holds only the function's site and a
  generator label (crosscheck §9.3), which cannot tell `jewelFuncList` entries apart. `gen_l1`
  adds to each such record the entry PoB took and the captures it passed (`jewel = { entry,
  captures }`), found as `parseMod` finds them; `tc-data`'s oracle answers with
  `ModValue::JewelFunc`, as the parser does, so oracle and parser mode reach the same function.
- **Inner lines.** A function that parses a captured line at calc time (`… also grant <line>`)
  calls `parseMod(line)` with no order, which never scans skill names. `gen_l1` records each such
  capture of a fixture line and fails unless PoB's answer for it equals `modLib.parseMod`'s, so
  the oracle's answer is the one the function gets. This check lands with the tree pass, in
  `m5-20d` (§6), not with the rest of the data in `m5-20b`.

## 3. Build and gear

- `tc-build` reads `Sockets` into `PassiveSpec::jewels` (node id to item id) instead of
  refusing it; a socket naming no item, id 0 or an item the build does not hold is dropped, as
  PoB drops it. `Save` order (node id) is kept.
- `setup.items` equips each saved tree jewel after the item slots, in node id order, when its
  socket is allocated and `IsItemValidForSlot` holds (sinister: no unique; `containJewelSocket`:
  a plain non-unique jewel; charms only in charm sockets). `Limited to` counts per title
  (`Historic` for timeless jewels) unless `ignoreJewelLimits`; a jewel over its limit is not
  equipped. A jewel's mods are its base list (`Item:<id>:<name>` source); `JewelFunc` and
  `JewelData` mods stay in the list, as in PoB. Grand Spectrum, whose `Multiplier:GrandSpectrum`
  and minion copy PoB adds to the list, is reported (`items.special_uniques`), not added.
- A socketed jewel with a radius index, or with `JewelFunc` mods, adds one radius entry per
  function (the default function when it has none) to the tree pass: the socket, the radius index
  (Time-Lost upgrades through `NonUniqueTimeLostJewelRadius`), the function, its type and the
  corrupted effect scale.

## 4. The tree pass

`setup.tree` keeps its order (allocated nodes in `pairs` order, then extra nodes, then each
function's final call) and gains, per node:

1. **First pass:** `Other` functions of the entries whose radius holds the node, in list order.
   A Time-Lost or timeless jewel runs its function once per node kind (small, attribute, notable)
   and copies that list, and the first such jewel ends the pass (PoB's `break`).
2. No-effect flags, then `PassiveSkillEffect` scaling.
3. **Second pass:** `Threshold`, `Self` on allocated and `SelfUnalloc` on unallocated nodes.
4. `PassiveSkillHasOtherEffect` replacement, weapon-set conditions (a jewel-made mod takes its
   socket's weapon set), `JewelSmall/NotablePassiveSkillEffect` and the small and notable scaling.
5. Unallocated nodes in a non-`Self` radius run 1 to 4 and are dropped; then each function's final
   call adds its own mods with source `Tree:<socket>`.

**Functions** are bound by the dumped site and source digest of the entry's function and of the
closure it returns, with the parameters read from the dumped upvalues and the captures; a
changed digest unbinds them. Families: per stat (`Self`/`SelfUnalloc`), threshold, simple
conversion, small and notable effect, `… also grant`, non-keystone effect, grant nothing,
`Transformed to instead grant`, and the default tally. Scaling and the parsed-line rewrite of
`runRadiusJewelFunc` stay in one block; sums keep PoB's order.

## 5. Reported, not modelled

| Mechanic | Reported when |
|---|---|
| `items.radius_jewels` | until §4 lands: a socketed jewel with a radius or a `JewelFunc` mod |
| `tree.radius_function` | a function with no current binding |
| `tree.timeless_jewels` | a `Timeless` jewel or a conquered node (PoB reads no LUT at the pin) |
| `tree.allocate_from_radius` | `AllocateFromNodeRadius`, `FromNothingKeystones`, Intuitive-Leap-like nodes |
| `items.jewel_effects` | `jewelIncEffectFromClassStart`, `containJewelSocket` effect, The Adorned |
| `tree.cluster_nodes` | unchanged (cluster jewels) |
| `items.jewels` | a jewel in an item's jewel socket |

## 6. Tests and stack

- `m5-20a` this note · `m5-20b` data v2 (§2) · `m5-20c` sockets and plain tree jewels (§3), with
  fixtures of an allocated and an unallocated socket · `m5-20d` the tree pass and its families
  (§4), with fixtures per family that reaches a real item, and the `gen_l1` inner-line check
  (§2).
- Unit tests with PoB-derived values for the families no fixture reaches; omission-sensitive
  goldens (`mods.json`) for the rest. The fixture schema takes `items[].socket`.

## 7. Pin catch-up (868135ae → 60e8e7c4b)

- `CalcSetup.lua` `buildModListForNode`: small and notable effects add up instead of the last
  one winning; small scaling applies when the sum is not 0 (reduced effect); quest reward nodes
  are exempt.
- `ModParser.lua`: `^(%d+)%% (%a+) Effect of Small Passive Skills in Radius$` (reduced) and
  anchored small/notable/non-keystone patterns; Quarterstaff flags in the bow transform;
  `AllocateFromNodeRadius` takes its radius by label.
- `Data.lua`: `jewelRadiusNodeTypePrefixes` replaces the inline prefixes (same text).
- `CalcSetup.lua` `initEnv`: `<Base>SocketedIn<Slot>` multipliers for jewels in item sockets.
