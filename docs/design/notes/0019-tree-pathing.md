# 0019 · Tree pathing (M4-04)

- Status: proposed; implemented by M4-04.
- Task: PLAN M4-04; consumed by M4-10 (tree interaction)
- Requires: M3-20 (`tc_build::ops`, the L6 ops and their PoB side), M1-31 (variant nodes, design
  note 0006), M2-33 (live mode)
- Binding: ADR-0001 §1 and §4, design notes 0003 §3.3 and §4, 0006 §6,
  `docs/design/crosscheck.md` §12.1, `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae, `Classes/PassiveSpec.lua`)

| What | Where |
|---|---|
| Paths: a 0-1 BFS from every allocated node at distance 0, unallocated nodes weighing 1, unreached distance 1000; a step never enters a start node, leaves an ascendancy only from an allocated node, never enters a node whose `unlockConstraint` or variant requirement is unmet, never leaves a node whose constraint is unmet; at equal distance a path from a normal root replaces one from a weapon-set root (`preferNormalRoot`); each node keeps a copy of its path, target first, root excluded | `BuildNodePathsToRootNodes` `:1526-1598`, `BuildAllDependsAndPaths` `:2214-2238` |
| Allocation: the target's path is allocated in mode 0 (normal allocation), attribute nodes take Strength, variant nodes without an override their first option; a path whose root is in a weapon set also moves that root's branch out of its set | `AllocNode` `:1096-1148`, `GetEffectiveAllocationPath` `:1067-1094` |
| Deallocation: the target, the nodes it unlocks and every allocated node its removal cuts off (`depends`); then every rebuild deallocates allocated nodes whose variant requirement is unmet, then prunes nodes with no path to a start | `DeallocNode` `:1165-1178`, `BuildAllDependsAndPaths` `:1610-1615`, `:1743-1751`, `:2000-2170`, `FindStartFromNode` `:1213-1244` |
| Variant switch: `SwitchVariantNode`, then a rebuild | `:3038-3057`, `TreeTab.lua:854-895` |

**Ties.** `node.linked` is filled from `pairs(tree.nodes)` (`PassiveTree.lua:309-326`), whose order
varies with the per-process string seed, and the roots come in `pairs(self.allocNodes)` order.
Which of two equally short paths PoB takes therefore differs between PoB processes; no
deterministic model can match it. The distance, the set of reachable nodes, and everything
deallocation does are order-free (§4).

## 2. Model

`tc_build::pathing` works on a `Build` and the ops `Tree` (which gains each node's ascendancy
name, variant effects and requirement, and the two flags of §6) and charges the request budget
like `Build::apply`. It produces `tc_build::ops` lists, so every edit, pathing or not, goes
through one validated path (`Build::apply`).

- `Paths::new(build, tree, budget)`: the BFS of §1 over the allocated set, with roots in ascending
  id and links ascending by id (the data's order, as resolve's prune, note 0003 §4). Every
  allocated node is a root, so only unallocated nodes are relaxed, all with weight 1: the 0-1 BFS
  is a plain BFS, every relaxation of a node happens before it is dequeued, and a link to the
  node it was reached from gives the same path as PoB's copy. `path(node)` is the path, target
  first; `distance(node)` its length.
- `Paths::alloc(node) -> Vec<Op>`: one `Op::Alloc` per path node, root side first, so each is
  next to the tree when applied.
- `dealloc(build, tree, node, budget) -> Vec<Op>`: simulates PoB's end state (the target and the
  allocated nodes it unlocks removed; variant overrides of removed variant nodes cleared;
  requirement nodes no longer met removed; then the prune, by `ops::connected`), then orders the
  removed nodes so that each `Op::Dealloc` applies: farthest from the target first, retrying in
  that order until one applies.
- `set_variant(build, tree, node, effect, budget) -> Vec<Op>`: the same simulation with the new
  choice, the removals ordered as above, then `Op::SetVariant`.

A node's variant choice is its last valid `VariantOverride` (as `Save` writes it after a load,
inferred choices included); pathing does not infer choices.

## 3. Ops (owned by M3-20; extended here)

- `Op::Alloc` and `Op::Dealloc` take every node but starts, `OnlyImage` nodes and the three
  multiple-choice options (the tree's `isMultipleChoiceOption`, which `tc-data` gains), whose
  allocation deallocates a sibling: ascendancy, variant, requirement, unlock-constrained, free and
  socket nodes included. `Alloc` follows the BFS step rule (§1) from an allocated node outside
  weapon sets; a node whose constraint or requirement is unmet is `OpFault::Locked`. `Alloc` of a
  variant node without a valid override adds its first option. `Dealloc` clears the node's
  variant overrides and is refused (`HasDependents`) while an allocated node's requirement names
  it.
- `Op::SetVariant { node, effect }`: `OpFault::UnknownVariant` unless the node has that effect;
  refused (`HasDependents`) when an allocated node's requirement would no longer be met. It
  replaces the node's overrides with one. `l6-ops.v1` gains `set_variant`, and `lib/l6_ops.lua`
  applies it as the popup does (`SwitchVariantNode`, then `BuildAllDependsAndPaths`), refusing a
  change to the allocation.

## 4. Order-free results and the check

A deallocation removes every node cut off; the cut-off set, the requirement pass and the prune
depend on the allocation only. So `dealloc` and `set_variant` must give PoB's state exactly. For
`alloc` the distance and the end state up to ties must agree: the live check (§7) accepts a
different path when it is as long and PoB applies our op list to the same state.

## 5. Not modelled (refused, never approximated)

- `OpFault::WeaponSetBranch`: the target's nearest root is in a weapon set, so PoB would also move
  that branch out of its set; weapon-set allocation modes (`allocMode` 1 and 2) are M4-10's.
- `OpFault::Unmodelled`: an allocated node with `AllocateFromNodeRadius` (Entwined Realities,
  `intuitiveLeapLikesAffecting`) or a chosen variant with `AlternateClassStart` (Path Seeker),
  which change the roots (note 0006 §1, note 0003 §4).
- `OpFault::Unmodelled`: an allocated tree socket holding a jewel that changes the roots or the
  prune: `intuitiveLeapLike`, `fromNothingKeystones` or `alternateClassStart`
  (`PassiveSpec.lua` 1621-1631, 1668-1700, 2044-2087, 2214-2238). `tc-build` does not read
  items, so the composition root passes those sockets in (`jewel_sockets`). The build model
  still refuses socketed jewels, so the tree screen passes none for now.
- `OpFault::Unmodelled`: a rebuild that removes an attribute node with an override outside the
  dealloc's `depends` (by the requirement pass or the orphan prune). PoB keeps that override and
  `Op::Dealloc` would clear it.
- `OpFault::Unmodelled`: a rebuild that keeps a node whose unlock constraint or variant
  requirement names a node it removes. An example is a deallocation that cuts off Unseen Path
  (5571) while nodes it unlocks stay connected through the main tree. PoB leaves those nodes
  allocated but locked, and no op sequence can produce that.
- `OpFault::Unmodelled`: a load whose changes no op sequence replays. One example is a
  weapon-set node that `connected` keeps only through a normal node the load prunes
  (`tree-weapon-set-second-prune-witch-l50`).
- The attribute PoB's UI last chose (`attributeIndex`): path attribute nodes take Strength.

## 6. WASM

`Engine.allocPath(xml, node)`, `Engine.deallocPath(xml, node)` and `Engine.setVariant(xml, node,
effect)` answer `{ops}` in `l6-ops.v1` form, and `Engine.path(xml, node)` answers `{path}` (target
first, or `null`) for the hover preview; a refused edit throws the build payload `InvalidOp` with
its `fault`. These answers are for previews.

The engine also applies tree edits itself and writes the result back into the build XML (M4-10).
`Engine.editXml(xml, edits)` takes edits of kind `alloc`, `dealloc`, `setVariant` and
`setAscendancy` (§9) and answers `{xml}`. Each edit is made in turn on the XML the previous one
left: the build is read, the edit's ops are applied through `Build::apply`, and
`tc_build::write_passive_spec` writes the spec back. A refused edit throws `InvalidOp` as above,
and no XML comes back. `Engine.variant(xml, node)` answers `{variant}`: the effect id the node holds
after PoB's load, chosen or inferred, or `null`. The variant picker opens on it.
`Engine.spec(xml)` answers `{classId, ascendancy}` for the active spec, where `ascendancy` is an
internal id or `null`. The UI reads the class and ascendancy from it and parses no tree XML
itself.

`write_passive_spec` writes a spec as PoB's `PassiveSpec:Save` (`:283-409`) and `Build` `Save`
write it. It rewrites only the active `Spec`, chosen by `activeSpec` as the model chooses it:

- its `nodes` attribute, ascending and once each;
- its `ascendClassId` and `ascendancyInternalId` attributes;
- its `WeaponSet<n>` and `Overrides` children. These are replaced by one `WeaponSet<n>` per set
  that has nodes, then one `Overrides` element holding a `VariantOverride` per chosen variant and
  an `AttributeOverride`. The new children go where the first old one stood, or else before
  `</Spec>`.
- `Build@ascendClassName`.

Every other byte of the XML is kept as it was, including comments, other specs, the `Spec`
element's other attributes and children, and whitespace. It refuses with `Unmodelled` when it
cannot find the active spec (markup the tag grammar cannot read, unbalanced tags, or no `Build`,
`Tree` or `Spec`), and when the written XML does not read back as the spec. That second check
compares the class, ascendancy, allocated nodes, weapon sets, variant choices and attribute
overrides. It charges the request budget one `XmlNodes` per markup item it scans and the memory
of every buffer before that buffer grows, as well as the read-back.

PoB changes a build as it loads it. It infers each unchosen variant that the allocated
requirement nodes agree on (`RestoreVariantsFromAllocations`). Then `BuildAllDependsAndPaths`
deallocates the nodes whose variant requirement is unmet and the orphans. Pathing starts from
that state: `Paths`, `dealloc` and `set_variant` first emit an `Op::Dealloc` for each pruned
node, then an `Op::SetVariant` for each inferred variant of a node that stays. Deallocating
first matters because `Op::SetVariant` refuses while a child's requirement is unmet, and a
requirement that names no variant is never met. The prelude is replayed on a scratch spec, and
any op it refuses makes the edit `Unmodelled`. A dealloc's `depends` follow only nodes its own
alloc mode can path through, as PoB's do. Weapon-set nodes that a normal node cuts off are left
to the prune. They search, and work out
dependents, on what is left. Nothing roots at an orphan PoB has already dropped. For
`tree-orphan-notable-warrior-l50`, `allocPath(9988)` deallocates 55 and 110 and then allocates
9988, leaving {5852, 47175, 38646, 9988} as PoB does. `Op::Alloc` refuses a build that is not in
its load state with `OpFault::Unsettled`, so adjacency is only ever to nodes PoB still holds.
The live check also makes one allocation and one deallocation on each committed fixture that
PoB changes on load, as committed.

## 7. Tests and acceptance

- Unit (synthetic trees in `pathing.rs`): BFS order and the `preferNormalRoot` tie, ascendancy
  exit, unlock constraints, variant requirements, the distance cap; dealloc of a cut vertex, a
  cycle, unlock dependents, a variant parent; a variant switch; each fault; the budget stage.
- Real tree (`tests/pathing.rs`): for every L4 fixture and every node, `alloc` gives `distance`
  ops, and a sample of them applies; `dealloc` of every allocated node applies.
- Live (PLAN acceptance): `cargo xtask crosscheck pathing [--seed] [--steps 500]` walks seeded
  allocations, deallocations and variant switches from the L4 bases; the oracle's new `edit`
  request applies the walk's earlier ops and then PoB's own `AllocNode`, `DeallocNode` or popup
  switch, and answers the saved build. Every step must give the same state (§4 for ties).
  `Paths::alloc` targets that are refused (§5) are not drawn.

## 8. Branches

1. `m4-04a-pathing`: this note, `tc-data`'s flag and the ops changes (Rust, Lua, schema).
2. `m4-04b-pathing`: `tc_build::pathing` and its tests.
3. `m4-04c-pathing-live`: the WASM exports and the live check.

## 9. Ascendancy selection (M4-10)

PoB's `SelectAscendClass` (`PassiveSpec.lua:802-820`) deallocates the start of the current
ascendancy (`ResetAscendClass`, `:789-800`), allocates the start of the new one, if it has one,
and runs `BuildAllDependsAndPaths`. That rebuild deallocates every allocated node whose variant
requirement is no longer met (`:1610-1615`) and prunes the nodes with no path to a start
(`:2000-2170`). So the old ascendancy's nodes go, and so does anything they held: main-tree nodes
reached only through them, and nodes that need a variant of one of them. On
`tree-variant-inferred-duelist-l50`, changing from Master at Arms (`Duelist1`) to Knight (`Duelist2`) drops
Lessons in War (635) and the Warband passives 9029 and 5252.

- `Op::SetAscendancy(Option<AscendancyId>)` swaps the start nodes and sets the spec's
  ascendancy. The ascendancy must belong to the spec's class (`OpFault::UnknownAscendancy`). Like
  `Op::SetVariant`, it never approximates. It refuses with `OpFault::Unsettled` when the new
  allocation would infer a variant, and with `OpFault::HasDependents` when a node would lose its
  path or its requirement.
- `pathing::set_ascendancy(build, tree, ascendancy, jewel_sockets, budget)` runs the load
  prelude (§6). It simulates the swap and the rebuild, then emits an `Op::Dealloc` for each node
  that goes, farthest from the old start first, and finally `Op::SetAscendancy`. Choosing the
  current ascendancy again emits only the prelude and the op. The `Unmodelled` cases of §5 apply
  as they do to `set_variant`.
- The ops `Tree` gains each class's ascendancy start nodes, keyed by class and internal id. An
  ascendancy and its alternative form share a start, so switching between them swaps nothing.
- Live: `l6-ops.v1` and the oracle's `edit` gain `set_ascendancy`. `lib/l6_ops.lua` applies the
  op through `SelectAscendClass` and refuses any change to the allocation other than the two
  starts. The edit is PoB's own `SelectAscendClass`. `cargo xtask crosscheck pathing` draws an
  ascendancy change on some walk steps and compares the states as for the other edits.
- The web makes the change through `Engine.editXml` with a `setAscendancy` edit. The engine
  applies the pathing and the op, and writes back the spec's `ascendClassId` and
  `ascendancyInternalId`, its `nodes`, and `Build@ascendClassName` ("None" when there is no
  ascendancy) (§6).
