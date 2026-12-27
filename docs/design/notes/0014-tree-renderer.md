# 0014 · Tree renderer: scene, camera and culling (M4-03)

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

All under `apps/web/src/features/tree/render/`. React owns state; the renderer receives immutable
snapshots (typescript.md).

| Module | Holds | Pixi |
|---|---|---|
| `model.ts` | `TreeModel`: nodes (id, position, kind), edges (`line` or `arc`), bounds; arc tessellation | no |
| `camera.ts` | `Camera` (centre and scale), tree ↔ screen, zoom about a point, zoom limits, fit, the pan limits and rubber band | no |
| `inertia.ts` | Pointer velocity from recent samples; the exponential decay step | no |
| `cullGrid.ts` | A uniform grid of 512-unit cells over axis-aligned boxes; rectangle and point queries | no |
| `lod.ts` | The LOD from the on-screen diameter of a small node, with hysteresis | no |
| `TreeController.ts` | The Pixi `Application`, the layers of tree-style.md §2, input, the render-on-demand ticker | yes |
| `TreeCanvas.tsx` | Mounts a controller, passes it snapshots, owns the HUD | through the controller |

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
  effect art), an edge's box spans its two ends and, for an arc, its tessellated points. A box is in
  every cell it overlaps, so a long edge whose middle is off screen is still found. Queries return
  each id once, in ascending order.
- Each frame where the camera moved, the controller queries the visible rectangle grown by one cell,
  and sets `visible` on exactly those node sprites. The same grid answers hit-tests (M4-10).
- Edges are not culled: each state's edges are one `Graphics`, one draw call however many are off
  screen, which costs less than splitting them by cell.
- LOD is chosen from `d = 37 × scale`: thresholds 4, 12 and 32px, switching up at 1.1× and down at
  0.9× the threshold, so inertia never makes it flicker.

## 7. Scene

- One Pixi `Application` (WebGL2, `autoDensity`, resolution `min(devicePixelRatio, 2)`), one
  `Container` per layer in the order of tree-style.md §2, and `eventMode: 'none'` everywhere: one set
  of pointer listeners on the canvas drives the camera.
- Fallback glyphs are drawn once into a texture per node kind and state with `generateTexture`, then
  placed as sprites, so the node layer is a few batched draws.
- Edges are built once per load into one `Graphics` per state (unallocated, allocated), arcs from the
  tessellation of `model.ts` (8° segments). An allocation change rebuilds those two and swaps node
  textures; it never rebuilds the node sprites. Stroke widths are the token width divided by the
  scale, so lines keep their pixel width (tree-style.md §4); while the camera moves they scale with
  it, and they are rebuilt at the new width when it comes to rest.
- The ticker runs only while the camera moves or an animation plays. A snapshot or resize renders one
  frame.
- Context loss shows "Restoring the tree…" and rebuilds from the cached model.

## 8. Data

The renderer needs, per node, its kind (tree-style.md §1), its icon, frame overlay, effect image,
ascendancy and unlock constraint. `treeGeometry()` holds positions and edges only, so the node
kinds come from an engine addition (an `Engine.tree()` call returning geometry plus each node's
render fields), parsed once at the engine boundary into `TreeModel`. Until it lands, the renderer is
exercised on a fixture model.

## 9. Testing

- Vitest: camera transforms and their inverse, zoom about a point, limits, pan limits and the rubber
  band, fit; inertia velocity and decay; the cull grid's cells and queries; LOD hysteresis; arc
  tessellation.
- Playwright (with the scene): screenshots in fallback and asset mode, and the frame-time trace of
  PLAN M4 exit criterion 3.
