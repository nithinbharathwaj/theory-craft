# Passive tree: visual style

The tree is drawn by PixiJS v8 (WebGL2) in `apps/web/src/tree/`. Everything around it (search,
zoom buttons, points counter, tooltips) is HTML. This file defines how the tree looks in
**asset mode** (game art from the asset package) and in **fallback mode** (procedural, no art), the
interaction states, level of detail, motion and the performance rules. Colours and numbers come
from `color.tree.*`, `effect.tree.*` and `motion.tree.*` in [tokens.json](tokens.json). The tree code
reads them from the generated `tokens.ts`.

## 1. What is on the tree (tree `0_5`)

| Kind | Count | `tree.json` signal | Interactive |
|---|---:|---|---|
| Small passive | 2,781 | no kind flag | yes |
| Attribute passive | 293 | `isAttribute` (choose Str, Dex or Int) | yes |
| Notable | 984 | `isNotable` | yes |
| Keystone | 33 | `isKeystone` | yes |
| Jewel socket | 18 | `isJewelSocket` | yes |
| Ascendancy small / notable | 200 / 209 | `ascendancyName` (+ `isNotable`) | yes |
| Ascendancy start | 22 | `isAscendancyStart` | no (always allocated with its ascendancy) |
| Class start | 6 | `classesStart` (shared by two classes) | no |
| Group centre art | 368 | `isOnlyImage` (for example, "Lightning Mastery") | no: static decoration |
| **Total** | **4,914** | 5,846 connections in the data; the 644 that touch group centre art are not drawn, which leaves 5,202 drawn edges, 1,867 of them curved | |

There are two kinds of effect art, and they behave differently. Both follow PoB at the pin
(`Classes/PassiveTreeView.lua`, lines 976–983, 1053–1066 and 1083–1085).

- **Group centre art** (368 `isOnlyImage` nodes, named like "Lightning Mastery"). This is the
  `activeEffectImage` pattern drawn at the group centre, 380 units across. It is always drawn at a
  **constant 15% alpha** and never reacts to allocation. It is not a choice and has no hit target.
  No edges are drawn to it (55 of these nodes list connections in the data, and PoB skips them). It
  never matches a search.
- **Notable effect art.** This is the `activeEffectImage` of an allocatable node, drawn at that node's
  position, 380 units across. It is at **15% alpha by default and 100% when the node is allocated or
  lies on the hovered path** (the hovered node included). In tree `0_5`, 264 nodes carry it: 261
  notables and 3 small passives ("Mark Effect", "Herald Damage", "Evasion"). They use 60 distinct
  images.
- Both kinds are hidden while the node's `unlockConstraint` is unmet. In tree `0_5`, 21 of the centre
  nodes and 10 of the 264 effect-art nodes carry one. Both kinds are also hidden while the node-power
  heat map is shown.

## 2. Layers

Layers are drawn bottom to top. Each layer is one Pixi `Container`, and the order is fixed.

| # | Layer | Asset mode | Fallback mode |
|---|---|---|---|
| 0 | Background | `BGTree` art, scaled to the tree bounds, under `effect.vignette` | `tree.background` fill and `effect.vignette` |
| 1 | Region art | Ascendancy backgrounds (`Classes<Name>`) and the class start background (`PSStartNodeBackgroundInactive`). Tree `0_5` groups define no backgrounds. | Faint `tree.groupDisc` discs behind groups with 3 or more nodes; ascendancy regions as a 1px `tree.ascendancyRing` circle at 40% |
| 2 | Effect art | Group centre art: the `activeEffectImage` pattern at a constant `centreArtAlpha` (0.15). Notable effect art: the node's `activeEffectImage` pattern at its position, `effectIdleAlpha` (0.15), or `effectActiveAlpha` (1.0) when allocated or on the hovered path. | Group centre art: a static 12-ray sunburst in `tree.centreArt`. Notable effect art: a pre-baked soft ring-and-rays glow in `tree.glow` at the node, following the same 0.15 / 1.0 alpha rule. |
| 3 | Edges | Connector art, as PoB draws it: a strip texture along straight edges, and quarter-arc textures for arcs (section 4) | Solid strokes, see section 4 |
| 4 | Glow | Additive glow strips under allocated edges, and halos under allocated nodes (same in both modes) | same |
| 5 | Node icons | `skills-disabled_*` when unallocated, `skills_*` when allocated (the game's own desaturated / full-colour pair) | Glyphs, see section 3 |
| 6 | Node frames | `nodeOverlay` frames: `unalloc`, `path` (can allocate), `alloc` | Part of the glyph |
| 7 | Interaction overlays | Hover ring, path-preview dashes, search rings, keyboard cursor: procedural and identical in both modes | same |
| 8 | Labels | `BitmapText` in Cinzel: class names, keystone names | same |
| — | HUD | HTML above the canvas at `zIndex.canvasHud` | same |

Asset mode never mixes in fallback glyphs, except at LOD1 (section 6), where every mode draws glyphs.

## 3. Node glyphs (fallback mode, and LOD1 in both modes)

Glyphs are sized from PoB's node target sizes, so switching mode does not move anything.
Sizes below are diameters in tree units; strokes are in screen pixels, clamped to 1–2.5px.

| Kind | Shape | Size | Unallocated | Allocated |
|---|---|---:|---|---|
| Small | circle | 37 | `nodeFill` body, 1.5px `nodeStroke` | `nodeFillAllocated` body, 1.5px `nodeStrokeAllocated` rim, halo |
| Attribute | circle split into three 120° wedges | 37 | as small | the chosen wedge filled in `stat.str` / `stat.dex` / `stat.int`, plus the letter S, D or I at LOD3 |
| Notable | circle inside a second ring (double ring) | 54, outer ring 66 | as small, both rings stroked | filled, both rings in `nodeStrokeAllocated`, halo |
| Keystone | circle inside an octagon | 82, octagon 110 | as small | filled, octagon in `nodeStrokeAllocated`, larger halo |
| Jewel socket | hexagon with an inner circle | 76, inner 40 | empty inner circle | inner circle filled in the socketed jewel's rarity colour; `ink.600` when empty but allocated |
| Ascendancy small / notable | as small / notable | 37 / 54 | stroke in `ascendancyRing` | filled, rim in `ascendancyRing` |
| Ascendancy start | diamond | 25 | — | always `ascendancyRing` filled |
| Class start | ring, with the class name inside in Cinzel | 268 | `classStartRing` at 50% | the selected class: full `classStartRing` plus a bronze radial wash |
| Group centre art | 12-ray sunburst, not interactive | 380 | `tree.centreArt`, static | no change: never reacts to allocation |
| Notable effect art | soft ring-and-rays glow under the node | 380 | `tree.glow` at alpha 0.15 | alpha 1.0 when the node is allocated or on the hovered path |

Glyphs differ by **shape**, not only by colour, so node kinds stay distinguishable in greyscale
and forced colours. Allocation changes the fill, rim and halo together.

## 4. Edges and arcs

- **Geometry** comes from M4-02 (`tree_geometry`, JS `treeGeometry()`; shape and conventions in
  §4.1):
  - an edge between two nodes on the same group and orbit is an arc on that orbit;
  - an edge with a non-zero connection `orbit` is an arc of that orbit's radius;
  - all other edges are straight.
  - Arcs are tessellated once, with segments every 8° (more at LOD3), and cached.
- **Fallback strokes:**
  - unallocated edges: `tree.edge`, 1.5px;
  - allocated edges: `tree.edgeAllocated`, 2.5px;
  - edges between an allocated node and an unallocated neighbour stay unallocated.
- **Asset mode** follows PoB's `BuildConnector` / `BuildArc` (`Classes/PassiveTree.lua`):
  - straight edges are a quad textured with the `…LineConnector{state}` strip (`*_orbit_{state}0.png`),
    repeated along the length;
  - arcs are kite-shaped quads textured with the quarter-arc art for that orbit
    (`*_orbit_{state}{1-9}.png`), clipped to the arc angle, with two quads for arcs over 90°;
  - an arc that has no matching orbit texture falls back to the strip texture along the tessellated
    polyline (a rope mesh);
  - `Normal` is used for unallocated edges, `Intermediate` for path preview and `Active` for
    allocated edges;
  - the `CharacterAscendancy…` set is used inside ascendancies.
- **Widths** stay roughly constant on screen: width = clamp(token px, 1, 3) / zoom, so lines
  never turn into ribbons when zoomed in.
- **Caps** are round. Joins are handled by tessellation; no miter spikes.

### 4.1 `treeGeometry` shape and conventions

`treeGeometry()` returns a plain object (`crates/wasm/src/geometry.rs`), values bit for bit PoB's:

```json
{"nodes":[{"id":1,"x":0,"y":0,"angle":0}],
 "edges":[{"from":1,"to":2,"shape":"line"},
          {"from":2,"to":3,"shape":"arc","orbit":2,"centre":[0,0],"radius":162,"start":0,"sweep":1.5}]}
```

- `nodes` ascend by `id`; `edges` by `from`, then `to`. A non-finite number is `null`.
- `x` grows right and `y` down. Angles are radians, clockwise from up, and **not normalised**: a
  node at angle `a` on a circle of radius `r` is at `centre + r * (sin a, -cos a)`.
- An arc is `start` plus a full clockwise `sweep` (at most pi). PoB's art covers 90 degrees, so it
  draws a `sweep` over pi/2 as two quads of half the sweep each (the second mirrored); a renderer
  can derive that split, or draw one polyline over the whole sweep.

## 5. States

States combine. Precedence, highest first: keyboard cursor > hover > path preview / removal
preview > search match > allocated > unallocated.

| State | Nodes | Edges | Motion (reduced motion) |
|---|---|---|---|
| **Unallocated** | Asset: disabled icon, `unalloc` frame, multiplied towards the canvas at `effect.tree.unallocatedDimAlpha`. Fallback: as in section 3. | `edge` | — |
| **Allocated** | Asset: full-colour icon, `alloc` frame. Fallback: filled. Both: a halo sprite in `tree.glow` at `nodeHaloScale` × size, alpha `nodeHaloAlpha`, additive blend; the node's effect art (if any) at `effectActiveAlpha`. | `edgeAllocated` plus a glow strip (section 5.1) | On allocate, the glow sweeps along the new path from the existing tree outwards over `duration.slow` (appears instantly). |
| **Hover** | Scales to 1.12×. A 2px `nodeStrokeAllocated` ring at 1.25× size. Pointer cursor. | Unchanged | Scale over `duration.fast` (none) |
| **Path preview** (hovering an unallocated node) | Every node on the path, the hovered node included: asset `path` frame / fallback 2px `edgePath` ring; effect art (if any) rises to `effectActiveAlpha` and drops back when the hover ends. | Path edges: `edgePath`, dashed (`dashPx` / `gapPx`); the dashes march towards the hovered node at 24px/s | Marching stops; the dashes stay. The effect-art alpha changes over `duration.base` (instantly). |
| **Removal preview** (hovering an allocated node) | Nodes that would be freed drop to 50% opacity with a dashed `edgeRemove` ring | Edges to be removed are dashed `edgeRemove` | none |
| **Search match** | A 2px `searchMatch` ring at 1.5× size. Non-matches and their edges fade to `searchDimAlpha`. | — | The ring pulses (scale 1 → 1.15 → 1, 840ms) three times, then holds (static double ring) |
| **Keyboard cursor** | Four corner brackets in `keyboardCursor`, 2px, at 1.4× size: a different shape from the hover ring | — | Brackets glide to the next node over `duration.base` (jump) |
| **Disabled** (cannot be allocated: wrong ascendancy, unlock constraint not met) | 40% opacity. The tooltip says why. | 40% | — |

### 5.1 Allocated-path glow

The glow is the tree's signature: a warm, molten-gold line through the build.

- The glow strip mesh is drawn under the edge. It is `edgeAllocatedWidthPx` × `glowWidthMultiplier`
  wide, and its texture is a 1D Gaussian (bright centre, zero at the edges), tinted `tree.glow` at
  `glowAlpha` with additive blend.
- Node halos are a pre-baked radial gradient sprite, also additive.
- **No blur filters.** Full-screen filters are too slow on SwiftShader and integrated GPUs.
- At LOD0 the glow width doubles so the build reads as a single gold thread across the whole tree.
- In forced colours and in the low-power setting the glow is removed; allocated edges become 3.5px
  instead.

## 6. Level of detail (LOD)

LOD is chosen from the **on-screen diameter of a small node**, `d = 37 × scale` in CSS pixels, so it
works at any viewport and DPR. A level switches up at 1.1× its threshold and down at 0.9×, so it does
not flicker during inertia.

| LOD | `d` | Draws | Labels |
|---|---|---|---|
| 0 · Atlas | < 4px | No effect art of either kind. Class starts and ascendancy regions as discs; keystones as 6px dots; notables as 3px dots; small nodes hidden (their edges imply them). All edges at 1px, 50% alpha. Allocated edges at 2px with the doubled glow. One `ParticleContainer` for the dots. | Class names |
| 1 · Region | 4–12px | Procedural node glyphs in **both modes**: node art at this size is mush and costs memory. Effect art is 380 units (41–123px on screen here), so it is drawn: from the half-scale atlas in asset mode, procedural in fallback. | Class and keystone names |
| 2 · Cluster | 12–32px | Asset sprites, including effect art, from the **half-scale** atlases; or full fallback glyphs | Keystone names |
| 3 · Close | ≥ 32px | **Full-scale** atlases (loaded lazily), or fallback glyphs with letters and jewel detail | Keystone names; notable names on hover only |

Labels are placed under their node and are skipped if they would overlap a label already placed.
The camera zoom range is from fitting the whole tree at 85% of the viewport (`zoomMinFitFraction`)
to a notable being 96px across (`zoomMaxNodePx`).

## 7. Camera and input

| Input | Action |
|---|---|
| Drag (mouse, pen, one finger) | Pan with inertia: on release, the velocity decays as `v·exp(−dt/180ms)` and stops below 20px/s. A new pointerdown stops it. |
| Wheel (notched) | Zoom ×1.2 per notch towards the cursor, animated over 160ms |
| Trackpad pinch (`ctrlKey` wheel), two-finger pinch | Continuous zoom about the gesture centre |
| Double-click / double-tap on empty space | Zoom ×2 at that point |
| Edges of the tree | Pan stops 50% of a viewport beyond the tree bounds, with 0.3 rubber-band resistance and a 200ms spring back |
| Fly-to (search, palette, "Show" in Diagnostics) | Animate centre and zoom over 450ms (`easing.standard`); jumps under reduced motion |
| Click a node | Allocate along the shortest path, or deallocate along with the dependants that would be cut off |
| Touch: tap a node | First tap shows the tooltip and preview; a second tap on the same node commits |

Keyboard (when the canvas has focus; the full map is in [screens/tree.md](screens/tree.md)):
- the arrow keys move the keyboard cursor to the connected neighbour nearest that direction;
- Shift+arrow keys pan;
- `+` and `−` zoom;
- `0` fits the allocated nodes;
- Enter or Space allocates or deallocates;
- Esc clears search and preview.

The initial view fits the allocated nodes plus 15% padding. With nothing allocated, it centres on
the class start at LOD2.

## 8. Performance (about 4.9k nodes, 5.2k drawn edges)

**Budgets:**
- median frame time of 33ms or less in CI Chromium with SwiftShader on the reference fixture (M4
  exit criterion 3);
- 60fps on the reference laptop;
- under 40 draw calls at LOD2;
- first tree paint under 1.5s after the data is loaded.

**Rules:**

1. **Imperative scene, reactive edges.** React owns the HUD only. A `TreeController` class owns the
   Pixi app and subscribes to the store (Zustand `subscribe`, no React re-render). A change of
   allocation updates buffers; it never rebuilds the scene.
2. **Build geometry once.** Node positions, arc tessellation and edge meshes are built when the tree
   loads. Edges live in one mesh with a per-vertex state attribute (unallocated, allocated, preview,
   removal, dimmed). A state change rewrites only the affected vertex ranges (`buffer.update` on a
   sub-range).
3. **Sprites from atlases.** Icons and frames come from a few atlas textures, so Pixi batches them.
   Fallback glyphs are rendered once at startup into a glyph atlas (two sizes) with
   `renderer.generateTexture`, then drawn as sprites. **Never draw one `Graphics` object per node.**
4. **Cull.** A uniform grid of 512-unit cells indexes nodes and edge midpoints. Only visible cells'
   sprites are `visible`. The grid also serves hit-testing. Pixi's per-object event system is off
   (`eventMode: 'none'`), with one pointer handler on the canvas.
5. **Render on demand.** The ticker runs only while the camera moves, an animation plays, or a pulse is
   active. When idle, nothing renders, which saves battery.
6. **No full-screen filters.** Glow is additive meshes and sprites (section 5.1).
7. **Text:** `BitmapText` from a pre-generated Cinzel atlas, with at most about 60 labels visible.
8. **Resolution:** DPR is capped at 2, with `autoDensity`. The half-scale atlases are used up to LOD2.
   Full-scale atlases load on the first LOD3 entry and are released after 30s at LOD 1 or lower.
9. **Hover:** visual hover is instant. The engine `diff` for deltas is debounced by 60ms and
   cancelled or ignored when the hover target changes (each request carries an id).
10. **Context loss:** on `webglcontextlost`, show the "Restoring the tree…" overlay, then rebuild from
    cached geometry on restore.
11. **Measure:** a `?perf` query flag shows an FPS and draw-call overlay. The CI trace records the
    median and p95 frame times while it scripts pan, zoom and fly-to.

## 9. Asset-mode mapping

The asset package is built from the data pin's tree version, `1_0`, whose sources are listed in
[asset-package.md](asset-package.md#tree-mapping-at-1_0). The `0_5` sources below are kept for the
layer each element feeds.

| Element | Source in the asset package (from `TreeData/0_5`) |
|---|---|
| Background | `ascendancy-background_4008` → `BGTree` |
| Ascendancy regions | `ascendancy-background_1500` → `Classes<Name>` at `classes[].ascendancies[].background` x/y |
| Class start | `group-background_536` → `PSStartNodeBackgroundInactive` |
| Node icons | `skills_{64,128,172,176}` / `skills-disabled_*`, keyed by `node.icon` via `ddsCoords` |
| Frames | `group-background_112` (normal), `_160_164` (notable, jewel), `_228_232` (keystone), `_168_172` / `_216_216` (ascendancy small / large), keyed by `nodeOverlay` |
| Jewel art | `jewel-sockets_160_164` |
| Group centre art and notable effect art | `mastery-active-effect_784_776` (60 patterns), keyed by each node's `activeEffectImage` |
| Edges | `Character_orbit_{normal,intermediate,intermediateactive}{0-9}.png` and the `CharacterAscendancy_` set, named through `tree.json` `assets` |
| Tooltip headers | `Assets/*passiveheader{left,middle,right}.png` (see the note in [screens/tree.md](screens/tree.md#assets)) |

If any sprite is missing from the manifest, that node falls back to its glyph and an
`assets-missing` diagnostic (info) is logged once per kind. The tree never shows a broken image.
