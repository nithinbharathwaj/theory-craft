# 0016 · Tree renderer: scene, camera and culling (M4-03)

- Status: proposed; implemented by M4-03.
- Task: PLAN M4-03; consumed by M4-10 (tree interaction) and M4-07 (hover deltas)
- Requires: M4-02 (tree geometry), M4-01 (asset package), M1-25 (the build view shell)
- Binding: ADR-0004, `docs/design/ui/tree-style.md`, `docs/design/ui/screens/tree.md`,
  `docs/design/ui/asset-package.md`, `docs/standards/typescript.md`

## 1. Behaviour reference (PoB @ 868135ae)

What is drawn, and in which order, follows `Classes/PassiveTreeView.lua`. The renderer is written
for the web from tree-style.md; nothing below is a port.

| What | Where |
|---|---|
| Tree-to-screen transform: `scale = min(w, h) / tree.size * zoom`, offset by the pan | `:271-280` |
| Zoom steps of 1.2 about the cursor, zoom levels 0-20 | `:1512-1526` |
| Background art, class start art, ascendancy backgrounds | `:628-676` |
| Group backgrounds | `:680-695` |
| Connector state (`Normal`, `Intermediate`, `Active`) and the culling of connectors to the view | `:738-822` |
| Group centre art (constant alpha) and a notable's effect art (alpha by allocation and hover) | `:976-983`, `:1053-1085` |
| Node icon, then its frame overlay | `:1085-1176` |

theory-craft keeps PoB's zoom step (1.2) but not its zoom levels or its pan clamp: the camera is
continuous, its limits come from the tree bounds (tree-style.md §6, §7), and it has inertia. These
change only how the view moves, never what a node looks like or where it is.

## 2. Scope

M4-03 draws the tree: every node and drawn edge of `treeGeometry()` (note 0005, tree-style.md §4.1),
in fallback mode and in asset mode, with the camera of tree-style.md §7 (pan, inertia, wheel and pinch
zoom, fit) and the LOD and culling of §6 and §8. Allocation state comes from the build; the path
and removal previews come with pathing (M4-04) and interaction (M4-10). Search, the keyboard cursor
and tooltips are M4-10.

## 3. Modules

All under `apps/web/src/features/tree/render/`. React owns the HUD only; the controller subscribes to
the tree's Zustand store with `subscribe` and reads immutable snapshots from it, so an allocation
change never re-renders React (typescript.md, tree-style.md §8 rule 1).

| Module | Holds | Pixi |
|---|---|---|
| `model.ts` | `TreeModel`: nodes (id, position, kind), edges (`line` or `arc`), bounds; arc tessellation | no |
| `camera.ts` | `Camera` (centre and scale), tree ↔ screen, zoom about a point, zoom limits, fit, the pan limits and rubber band | no |
| `inertia.ts` | Pointer velocity from recent samples; the exponential decay step | no |
| `cullGrid.ts` | A uniform grid of 512-unit cells over axis-aligned boxes; rectangle and point queries | no |
| `lod.ts` | The LOD from the on-screen diameter of a small node, with hysteresis | no |
| `edgeMesh.ts` | The edge vertex buffers: one quad per segment, a per-vertex state, each edge's vertex range | no |
| `EdgeLayer.ts` | The edge `Mesh` and its shader | yes |
| `TreeController.ts` | The Pixi `Application`, the layers of tree-style.md §2, input, the store subscription, the render-on-demand ticker, context loss | yes |
| `TreeCanvas.tsx` | Mounts a controller on the store, shows the context-loss overlay and errors | through the controller |

Everything without Pixi is a pure function of plain data and is unit tested; the controller only
wires them to Pixi and the DOM. Tokens reach the renderer through the generated `tokens.ts`
(`COLOR` and `NUMBER`), never as literals.

## 4. Camera

- A camera is the tree point at the viewport centre and a scale in CSS pixels per tree unit.
  `screen = (p - centre) * scale + viewport / 2`; the inverse maps pointer events back to the tree.
- **Zoom about a point** keeps the tree point under the pointer fixed: the new centre is
  `p - (p - centre) * old / new`. A wheel notch multiplies the scale by `zoomStep` (1.2), animated over
  `zoomAnimationMs`; a pinch or `ctrlKey` wheel zooms continuously by `exp(-deltaY / 100)`.
- **Limits.** The minimum scale fits the tree bounds into `zoomMinFitFraction` (85%) of the viewport;
  the maximum makes a notable (54 units) `zoomMaxNodePx` (96px) across. A viewport larger than the
  maximum allows keeps the maximum.
- **Pan limits.** The centre stays inside the tree bounds, so the tree's edge can reach the middle of
  the view and no further (half a viewport beyond the bounds). Past a limit, the drag moves the view
  by 0.3 of the pointer's movement (rubber band) and springs back over 200ms on release.
- **Zoom and resize clamp.** Every zoom (wheel, pinch release, double-click) and every resize puts
  the centre back inside the bounds, so zooming out about a point near an edge never leaves the view
  outside the pan limits.
- **Fit** centres a rectangle and scales it to fill the viewport less a padding fraction (15% for
  "Fit allocated"), clamped to the limits.

## 5. Inertia

The controller records pointer samples while dragging and keeps those of the last 100ms. On release,
the velocity is the displacement between the oldest and newest kept sample over their time. Each
frame then moves the view by the exact integral of `v·exp(−t/τ)` over the frame, `v·τ·(1 − e^(−dt/τ))`,
and decays `v` by `e^(−dt/τ)` (τ = `inertiaTimeConstantMs`), so the glide is the same at any frame
rate. It stops below `inertiaMinVelocityPxPerS`, on a new pointerdown, and never runs under reduced
motion.

## 6. Culling and LOD

- The cull grid indexes boxes, not points: a node's box is its drawn radius (190 units when it carries
  effect art). A box is in every cell it overlaps, so a large node whose centre is off screen is still
  found. Queries return each id once, in ascending order. tree-style.md §8 rule 4 indexes edge
  midpoints too; edges are not culled here (below), so only nodes are indexed.
- Each frame where the camera moved, the controller queries the visible rectangle grown by one cell,
  and sets `visible` on exactly those node sprites. The same grid answers hit-tests (M4-10).
- Edges are not culled: they are one mesh and one draw call however many are off screen, which costs
  less than splitting the mesh by cell.
- LOD is chosen from `d = 37 × scale`: thresholds 4, 12 and 32px, switching up at 1.1× and down at
  0.9× the threshold, so inertia never makes it flicker.

## 7. Scene

- One Pixi `Application` (WebGL2, `autoDensity`, resolution `min(devicePixelRatio, 2)`), one
  `Container` per layer in the order of tree-style.md §2, and `eventMode: 'none'` everywhere: one set
  of pointer listeners on the canvas drives the camera.
- Fallback glyphs are drawn once into a texture per node kind and state with `generateTexture`, then
  placed as sprites, so the node layer is a few batched draws.
- **Edges are one mesh** built once per load (tree-style.md §8 rule 2). Each segment of an edge's
  polyline is a quad of four vertices with: the centreline point, the unit normal times the side
  (±1), and a state (`unallocated`, `allocated`, `preview`, `removal`, `dimmed`). Arcs are tessellated
  once at 2°, fine enough for LOD 3, so no LOD rebuilds them. Each edge keeps its vertex range; a
  state change writes only the ranges of the edges whose state changed and uploads the state buffer.
  Positions and normals are never rewritten.
- **Pixel-constant width** comes from the vertex shader: it offsets each vertex along its normal by
  half the state's width in screen pixels divided by the camera scale (a uniform), so zooming changes
  one uniform and never re-tessellates. Colours and widths per state are uniforms from the tokens.
  Segment quads overlap at joins; with 2° steps the gaps on the outside of a bend are under a tenth of
  a pixel, so there are no miter spikes and no join geometry. Ends are flat rather than the round caps
  of tree-style.md §4: every edge ends at a node's centre, under its glyph, so a cap would never show. Path-preview dashes (M4-10) are drawn
  by the same shader from a per-vertex distance along the edge when that lands.
- An allocation change writes the edge states and swaps the node textures; it never rebuilds sprites.
- The ticker runs only while the camera moves or an animation plays. A snapshot or resize renders one
  frame.
- **Context loss.** The controller listens for `webglcontextlost` (and prevents its default, so the
  browser may restore) and `webglcontextrestored` on its canvas. TreeCanvas shows "Restoring the
  tree…" over the canvas on loss; on restore it destroys the controller and creates a new one from the
  same cached model and store. After three failed rebuilds it shows the error state. The WebGL 2
  probe releases its context with `WEBGL_lose_context`, so it never holds one of the browser's
  limited contexts.

## 8. Data

The renderer needs, per node, its kind (tree-style.md §1), its icon, frame overlay, effect image,
ascendancy and unlock constraint. `treeGeometry()` holds positions and edges only, so the node
kinds come from `Engine.tree()`, which returns geometry plus each node's render fields, parsed once
at the engine boundary into `TreeModel`.

- The screen loads the tree through the build store's cache: once per store. A failed load clears the
  cache, so **Reload** retries.
- An empty icon or effect-image name in the tree is written as `null`, so a name that is present is
  never empty.
- `kind` is a closed set, with no "other": `normal`, `attribute`, `notable`, `keystone`,
  `jewelSocket`, `onlyImage`, `ascendancyStart`, `classStart`, `questReward`. The boundary rejects
  any other value.
- `questReward` is a main-tree node with `isQuestReward`, whatever its PoB type: PoB sizes it apart
  (72-unit icon, 80-unit frame; `PassiveTree.lua:857-862` at 60e8e7c4b). Adding the kind made the
  payload version 2.

## 9. Testing

- Vitest: camera transforms and their inverse, zoom about a point, limits, pan limits and the rubber
  band, fit, zoom clamped to the bounds; inertia velocity and decay; the cull grid's cells and
  queries; LOD hysteresis; arc tessellation; the edge buffers and state ranges; TreeCanvas's
  context-loss overlay and rebuild, through an injected controller factory.
- Playwright (with the scene): screenshots in fallback and asset mode, and the frame-time trace of
  PLAN M4 exit criterion 3.
