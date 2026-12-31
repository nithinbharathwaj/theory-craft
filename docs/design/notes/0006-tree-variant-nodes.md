# 0006 · Tree variant nodes (M1-31)

- Status: accepted (Q1 to Q3 decided as proposed, §10); implemented by M1-31.
- Task: PLAN M1-31 (consumed by M4-04 and M4-10)
- Requires: the `868135ae` pin (PoE2 1.0, passive tree `1_0`), which adds the variant nodes and
  the interim `Unsupported { mechanic: "tree.variant" }` diagnostic this note removes.
- Binding: ADR-0001 §1 and §4, ADR-0002, design note 0003 §3.3 and §4, `docs/design/crosscheck.md`
  §4 and §15

## 1. Behaviour reference (PoB @ 868135ae)

Tree `1_0` has 15 **multiple-choice variant** nodes (`isMultipleChoiceVariant`), all ascendancy
notables, each with an inline `options` list of `{ effectId, name, icon, stats }` (42416 Projectile
Proximity Specialisation, 635 Lessons in War, 57008, 52121, 36189, 57141, 3781, 60287 and 7
more). 16 nodes carry a `variantRequirement { nodeId, effectId? }`; all 16 require 635 (Master at
Arms), and 4 of them (2714, 36093, 56149, 65349, the "Warband" nodes) have no `effectId`, so they
can never be allocated, though PoB draws them while 635 has no override ("Hide" below).
`PassiveTree:ProcessNode` processes each option like an attribute option: its `id` is the node's
own, so its mods are sourced `Tree:<node id>` (`PassiveTree.lua:593-610`).

| Step | PoB (`PassiveSpec.lua` unless named) |
|---|---|
| Read overrides | `Load` (`:224-239`): each `<Overrides><VariantOverride nodeId effectId>` goes through `SwitchVariantNode(tonumber(nodeId), tonumber(effectId))` (`:3038-3057`), which succeeds only for a variant node with an option of that `effectId`; a failure is logged and dropped, so the last valid override of a node wins |
| Reset, reapply | `ImportFromNodeList` → `ResetNodes` resets every variant node (`:960-972`), then reapplies the overrides (`:452-466`) |
| Infer | `RestoreVariantsFromAllocations` (`:496-514`, called at `:490`, after the saved nodes are allocated and before any prune): for each allocated node whose requirement has an `effectId`, whose parent is allocated and has no override, the parent gets that effect; two different effects for one parent give it none |
| Replace stats | `SwitchVariantNode` → `ReplaceNode` (`:2240-2257`): the node takes the option's `sd` and `modList`; its own stats are gone. Each rebuild resets every node to the tree's (`:1677`) and reapplies `hashOverrides` (`:1755-1766`), so the option holds after every pass |
| Hide | Two predicates. **Visible**, `IsNodeVariantVisible` (`:974-979`): the requirement's `effectId` equals the parent's chosen effect, where an unallocated parent or one with no override counts as nil; so a requirement with no `effectId` is visible exactly while the parent has no override, allocated or not. **Met**, the guard at every allocation caller (`:1004`, `:1051`, `:1572`, `:1612`): `effectId` is set and the requirement is visible, that is, the parent is allocated with that effect chosen. The tree view draws with the raw visible predicate, unguarded (`PassiveTreeView.lua:306`, `:808`, `:949`), so it draws the Warband nodes while 635 has no override |
| Deallocate | every `BuildAllDependsAndPaths` begins by deallocating, in `pairs(self.allocNodes)` order, each allocated node whose requirement is not met (`:1611-1615`; a saved Warband node always goes in the first pass), before the alternate starts (`:1636-1642`), the notable count (`:1954-1997`) and the prune (`:2005-2017`). A load runs three passes: `ImportFromNodeList`'s (`:492`), `Load`'s (`:276`) and `PostLoad`'s |
| Unpathable | a node whose requirement is not met is never a path target or step (`GetAllocationPath` `:1004`, `:1051`; `BuildNodePathsToRootNodes` `:1572`) |
| Editing | clicking an unallocated variant node opens `TreeTab:ModifyVariantPopup` (`TreeTab.lua:854-895`), which switches, then allocates (or rebuilds, if allocated); right-clicking an allocated one reopens it (`PassiveTreeView.lua:558-559`, `:587-588`); a variant node allocated as a step of another node's path, with no override, takes `options[1]` (`AllocNode` `:1109-1111`, `:1122-1123`); deallocating one clears its override (`DeallocSingleNode` `:1154-1157`, `DeallocNode` `:1169`); `Save` writes one `VariantOverride` per variant `hashOverrides` entry, ascending by node id, before the `AttributeOverride` (`:377-398`), inferred choices included; the tree view hides nodes that are not visible, and their connectors ("Hide") |

Path Seeker (16433) options 12795 and 57253 parse to `AlternateClassStart` (`ModParser.lua:2846`),
which makes another class's start a root of the prune (`:1636-1642`, `:2010-2017`). No other node
at the pin has that mod.

## 2. Data

- **Dump.** `dump_data.lua`, `gen_l1.lua` and `gen_l2.lua` treat a variant node like a switchable
  or attribute node: they dump, parse and record its `options`. The three copies of the
  "has options" condition move to one helper in `harness/lua/lib/latest_tree.lua`.
  crosscheck.md §15 and the L1/L2 rows say "switchable, attribute or multiple-choice variant node".
- **Option stats are needed.** `setup.tree` re-parses each node's chosen stat lines through the
  `ModSource` (note 0003 §5.2), so the oracle table must hold the option lines (about 50 new lines),
  and the data-wide walk test checks each option's dumped `modList`. Datagen code does not change:
  `/options/*/modList/*` is already a mod path. The data under `data/pob-868135ae/` is regenerated
  at the same pin.
- **`tc-data`** (the `Node::is_variant` flag is replaced):
  - `EffectId(u32)`, PoB's `effectId`, with `new` and `get` like `NodeId`;
  - `NodeOptions::Variants(Box<[(EffectId, NodeOption)]>)`, in the tree's order (the first is the
    one PoB picks on allocation), read when the tree sets `isMultipleChoiceVariant`; every tree
    option must have an integer `effectId`, unique within the node, or the record is rejected
    (`RecordProblem`);
  - `Node::variant_requirement: Option<VariantRequirement>`, with
    `VariantRequirement { node: NodeId, effect: Option<EffectId> }` and
    `VariantRequirement::is_met(parent_allocated: bool, parent_choice: Option<EffectId>) -> bool`,
    the guarded predicate ("Met", §1): `effect.is_some()`, the parent allocated and its choice
    equal to `effect`. Resolve's deallocation and M4-04's pathing call it. For drawing, M4
    adds `VariantRequirement::is_visible` with the same arguments, the raw `IsNodeVariantVisible`
    (`effect == parent_choice`, an unallocated parent's choice being `None`), when it needs it;
  - `Node::variant(effect) -> Option<&NodeOption>` and `NodeOptions::iter()` over every option of
    any form, which the oracle and walk tests use so that a new form cannot fall into a wildcard
    arm.

## 3. Build model

`tc_build::EffectId(pub u32)` and `VariantOverride { node: NodeId, effect: EffectId }`.
`PassiveSpec::variant_overrides: Vec<VariantOverride>` replaces the `bool`: every
`VariantOverride` of every `Overrides` element, in document order, repeats kept. Validity needs the
tree, so it is resolve's (as for attribute overrides). An attribute that Lua's `tonumber` (the
existing `lua_number`) does not read as an integer in `u32` range is dropped, since no node or
effect can match it; `"42416.0"` and `" 42416 "` are kept as 42416. Each entry is reserved against
the budget before it is stored.

## 4. Resolve

`setup/variants.rs` adds `Variants::choose(spec, data, nodes, budget)`, called by `resolve` after
the saved nodes are resolved and before `Load::replay`. `nodes` is the start nodes and the saved
nodes, before any prune.

1. **Overrides.** Walk `variant_overrides` in order; an entry whose node is a variant node with an
   option of that effect sets the node's choice, replacing an earlier one. Others are ignored, as
   PoB ignores them; no diagnostic, since the result is PoB's.
2. **Inference.** For each distinct node of `nodes` with a requirement that has an effect, whose
   parent is in `nodes` and has no override, record a vote; a parent with two different votes gets
   no choice. The result does not depend on order.
3. **Stats.** A chosen variant node's `AllocatedNode` takes the option's `stats`, `source` = the
   node id and no keystone mod. `AllocatedNode::mods()` gives the mods of the
   chosen stats, which the load's rule checks (`AllocateFromNodeRadius`, `AlternateClassStart`)
   read instead of `node.mods`. A variant node with no choice keeps its own stats, except an
   ascendancy one with a variant listing: the load parses the listing again and gives the node
   those stats and mods.
4. **Deallocation.** Each of `Load::replay`'s `REBUILDS` passes first visits the table's keys in
   order and, for each node whose requirement is not met (`is_met` false: the requirement has no
   effect, the parent is not in the graph, or its choice is absent or another effect), stores
   nil, removes it from the graph and appends it to `pruned`; then it counts notables and prunes
   as today. `is_met` is evaluated against the graph of that moment, so a variant node the
   previous pass pruned takes its dependents, as PoB's reset override does.
5. **Pathing.** The prune searches allocated nodes only, and nodes not met are gone before it
   runs, so resolve needs nothing more; the unpathable rule binds M4-04 (§6).
6. **Notables.** Counted after step 4. A variant node stays a `Notable`, chosen or not.
7. **Diagnostics.** `tree.variant` is removed. A saved node deallocated by step 4 is reported in
   the existing `PrunedNodes` list, in deallocation order, since PoB's tree shows it unallocated
   like any pruned node; the variant's doc names the new cause. An allocated node whose resolved
   mods hold `AlternateClassStart` records `Unsupported { mechanic: "tree.alternate_class_start" }`:
   the prune's alternate roots are not modelled, so `pruned` may differ. `Setup::variants()` returns
   the chosen effects by node, which tests and later the tree screen read.
8. **Budget.** One iteration per override and per resolved node before steps 1 and 2; the choice
   map is reserved before growth; step 4 charges one iteration per key per pass.

## 5. Mod pipeline

`setup.tree` does not change: it walks `AllocatedNode::stats` and sources the mods
`Tree:<source>`; the `ConnectedTo<Class>Start` flags are added only for a node's own stats, and
`ReplaceNode` drops them too (ascendancy nodes never border a class start anyway). PoB's final
`modList` for a chosen node is the option's `ProcessStats` result sourced with the node id
(`:1648` re-parses the ascendancy node's `sd`, then `:1760` reapplies the option); re-parsing the
option's lines through the walk gives the same mods in the same order. The node's position in
`initEnv`'s order is its key in the table model, which variants do not change.

## 6. Web UI (later: M4-04, M4-10; screen detail by the tree screen spec)

- **Pathing (M4-04).** A node whose requirement is not met (`is_met`) is neither a target nor a
  step; a variant node allocated as a step of another node's path, without an override, records
  `options[0]` as its override; deallocating it removes its override; changing a variant
  deallocates the allocated requirement nodes of the old effect. Ops gain
  `SetVariant { node, effect }`, and the XML writer emits the overrides as PoB's `Save` does,
  inferred choices included.
- **Picker (M4-10).** Clicking an unallocated variant node opens a Popover like the attribute one
  before anything is allocated: the options as a radio group, each with its name and stat lines,
  the first selected; confirming sets the variant, then allocates the path. On an allocated variant
  node the context menu gains "Choose variant…", which reopens it with the current one selected.
  The tooltip shows the chosen option; an unallocated node's lists all options. Requirement nodes
  that are not visible, by PoB's raw predicate (§1, "Hide"), and their connectors are not drawn,
  so the Warband nodes are drawn while 635 has no override, as in PoB, yet cannot be allocated.
  A change that drops allocated nodes previews the removal and uses the "Removed N nodes" toast
  with Undo. The tree data the screen reads must carry each option's `effectId`, name, icon and
  stats, and each `variantRequirement`.

## 7. Crosscheck

- **Fixture field.** `fixture-l4.v1` gains an optional `tree.variants = [{ node, effect }]`
  (additive, as `tree.raw` was). `scenario.lua` applies the entries right after the listed nodes
  are allocated (before config): `SwitchVariantNode`, an error if it returns false, then
  `BuildAllDependsAndPaths` as the popup does for an allocated node, and the allocated-set check.
  `AllocNode` has given each listed variant node its first option, which the entry replaces.
  Requirement nodes of a non-default effect go in `raw`, since `AllocNode` cannot path to them
  before the switch.
- **Fixtures** (mechanic `tree.variant`, task M1-31, slice `M1-31`, mode `oracle`, setup-mods
  acceptance as slice `M1-17`):

  | Fixture | Tree | What PoB must show |
  |---|---|---|
  | `tree-variant-override-deadeye-l50` | Ranger, Deadeye: `nodes = [61461, 42416]`, `variants = [{ node = 42416, effect = 41875 }]` | `VariantOverride` saved; 42416 has Point Blank's stats |
  | `tree-variant-conflict-duelist-l50` | Duelist, Master at Arms: `nodes = [42459]`, `raw = [635, 9029, 52449]` (saved `nodes="42459,635,9029,52449"`) | no override; 9029 wants 20051, 52449 wants 19007, so no choice; both deallocated in the first pass; 635 keeps its own stats and is the only variant notable counted |
  | `tree-variant-inferred-duelist-l50` | `nodes = [42459]`, `raw = [635, 9029, 5252]` | 635 inferred 20051 (Brinerot) and takes its stats; all kept and counted |
  | `tree-variant-override-hides-duelist-l50` | `nodes = [42459, 635]`, `variants = [{ node = 635, effect = 20051 }]`, `raw = [9029, 52449]` | the override wins over 52449's vote; 52449 deallocated, 9029 kept |
  | `tree-variant-option-stats-<class>-l50` | one override whose option has a line the regenerated oracle parses (candidates 52121 → 996, 60287 → 63259) | the option's mods under `Tree:<node id>` |

  The setup-mods record is the evidence. None of these options changes an output of a build with
  no items or skills, so each fixture also allocates one main-tree defence node next to its start,
  as `tree-orphan-notable-warrior-l50` does, and its control is the class's `empty-<class>-l50`;
  `empty-duelist-l50` is added for the new class. 635's options grant skills, so the inferred
  fixture also records `tree.granted_skills`; the mods are added and compared as usual.

## 8. Tests

- `tc-data`: each option form read, a variant option without `effectId` or with a repeated one
  rejected, `is_met` truth table, including `is_met(true, None)` and `is_met(false, None)`, both
  false, for a requirement with no effect; committed counts (15 `Variants`, 16 requirements, 4
  without an effect).
- `tc-build`: document order across two `Overrides` elements, repeats, `tonumber` forms, missing
  attributes, budget.
- `variants.rs`: last valid override wins; invalid node or effect ignored; inference, conflict,
  override beats votes, requirement without effect never votes, parent not allocated.
- `resolve`: the five fixture trees above, with `pruned`, `notables`, `variants` and `unsupported`;
  a variant parent pruned for want of a path takes its requirement nodes; a saved Warband node
  (2714 with 635 allocated and no override) deallocated in the first pass; a requirement node on
  the table's first key; Path Seeker records `tree.alternate_class_start`.
- Oracle and walk data-wide tests over `NodeOptions::iter()`, with zero `NotInSource`.
- `test_scenario.lua`: `tree.variants` applied, and an invalid entry is an error.

## 9. Branches (each under 600 changed lines, generated data and goldens exempt)

1. `design-tree-variants`: this note and PLAN M1-31.
2. `tree-variants-data`: harness dump and generators, crosscheck.md text, data regen, `tc-data`
   (§2); resolve keeps `tree.variant`, now from the new fields.
3. `tree-variants-model`: `tc-build` (§3). Parallel with 2.
4. `tree-variants-fixture-field`: the schema field, `scenario.lua`, its harness test and
   crosscheck.md §4. Parallel with 2 and 3.
5. `tree-variants-resolve`: §4 and §5, the web's mechanic table (the `tree.variant` message out,
   a `tree.alternate_class_start` one in), unit and resolve tests. Needs 2 and 3.
6. `tree-variants-fixtures`: the fixtures, `empty-duelist-l50`, goldens, `mechanics.toml`, slice
   `M1-31` (inventory approval) and the baseline. Needs 4 and 5.

## 10. Decisions

- **Q1 · Report variant deallocations as `PrunedNodes`.** Proposed: yes, one list, because the
  user-facing fact (a saved node is not allocated) and PoB's display are the same. Rejected: a new
  `DiagnosticKind`, which would split one UI message in two.
- **Q2 · `AlternateClassStart`.** Proposed: `Unsupported` now; modelling the alternate roots in the
  prune is a follow-up, beside M5-20's radius rule.
- **Q3 · Control fixtures.** Proposed: a main-tree node gives each fixture an output that differs
  from its control (§7), since no variant option changes an output without items or skills.
