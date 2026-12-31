# Screen: Passive tree

Route `/b/:id/tree`. This is the centrepiece. It ships across M4-03 (render), M4-04 (allocate, search,
ascendancy) and M4-07 (hover deltas). The visual rules are in [tree-style.md](../tree-style.md).

## Purpose

- **User:** a player planning or adjusting a passive allocation.
- **Question it answers:** "Which nodes do I take, and what does each one do to my stats?"
- **Leads to:** allocating or removing nodes, with the effect visible in the sidebar before committing.

## Hierarchy

1. **The tree itself**, full-bleed, with the allocated path glowing.
2. **Points:** used and available, and the ascendancy points. These are the constraint behind every
   decision.
3. **Search** and the hovered node's tooltip, with deltas.
4. View controls (zoom, fit, legend), out of the way in a corner.

## Layout

### Wide

```
┌ sidebar ┬──────────────────────────────────────────────────────────────────────┐
│         │ [⌕ Search nodes…        ] 12 matches ‹ ›      Points 92/123 · Asc 6/8 │ HUD top, 12px inset
│         │                                                                      │
│         │                      (PixiJS canvas, full-bleed)                     │
│         │                                                                      │
│         │                                        ┌──────────────────────┐      │
│         │                                        │ NOTABLE PASSIVE      │      │ NodeTooltip
│         │                                        │ Fast Acting Toxins   │      │
│         │                                        │ Damaging Ailments …  │      │
│         │                                        │ Takes 3 points       │      │
│         │                                        │ Hit DPS ▲ +2.1%      │      │
│         │                                        └──────────────────────┘      │
│         │ [Ranger ▾][Deadeye ▾]                               [−][+][⤢][?]     │ HUD bottom
└─────────┴──────────────────────────────────────────────────────────────────────┘
```

- **HUD top-left:** the search Input (320px) with a match count and previous/next buttons.
- **HUD top-right:** the points counter: "Points 92 / 123" (passive) and "Ascendancy 6 / 8". It turns
  `status.warning` with an icon when over budget, and says "3 over".
- **HUD bottom-left:** the class and ascendancy Selects. They are read-only text until editing is in scope.
- **HUD bottom-right:** zoom −, zoom +, "Fit allocated" (⤢), and the legend (?).
- HUD panels are `surface.overlay` at 92% opacity with a 1px `border.default`. They hold no long
  text, and their own backgrounds are opaque behind any text.

### Medium

Same as wide. The search shrinks to 240px, and the points counter shortens to "92/123 · 6/8"; its
accessible name stays in full.

### Narrow

- The canvas fills the space between the top bar and the stats sheet peek.
- The search collapses to an icon button that expands over the top bar.
- Zoom buttons are hidden (use pinch), but "Fit" stays.
- The tooltip becomes a bottom card above the stats peek. "Tap again to allocate" is replaced by
  an explicit **Allocate** / **Remove** button in the card.

## Data

| Element | Source | Notes |
|---|---|---|
| Nodes, groups, edges, positions | `tc-data` tree `0_5` through WASM (`tree_geometry`, M4-02) | Loaded once and cached |
| Allocated set, class, ascendancy | build document (store) | |
| Path and removal sets | `tc_build::ops` pathing (M4-04) | Must agree with PoB on 500 random allocations |
| Points used / available | build level and quest points from the engine output | |
| Deltas | `Engine.diff(build, {allocate: nodeId})` (M4-07) | Debounced 60ms; p95 under 50ms |
| Search | Client-side index over node name and stat text | Case-insensitive, matches all words; tokenised for "increased life" style queries |

## Interaction

- **Hover a node:** tooltip, path or removal preview, and deltas in the sidebar.
- **Click** (or Enter on the keyboard cursor): allocate the path, or remove the node together with the
  nodes that would be cut off.
- **Undo:** `Ctrl Z` reverts the last allocation change. A toast "Removed 5 nodes" with **Undo** appears
  for removals of 3 or more nodes.
- **Attribute nodes:** allocating one opens a small Popover with Strength, Dexterity and Intelligence
  options (radio group, arrow keys).
- **Right-click** or `Shift F10` on a node opens a Menu:
  - "Allocate path" / "Remove"
  - "Copy node name"
  - "Search similar" (fills search with the node's main stat)
  - "Open in Calcs" (for notables and keystones that affect a stat)
- **Search:**
  - Matches are highlighted and non-matches dim.
  - Enter flies to the next match; Shift+Enter flies to the previous one.
  - The count updates live.
  - Esc clears the search.

## States

| State | What shows |
|---|---|
| **Loading** (geometry and textures) | The canvas shows the vignette background and a centred caption "Drawing the passive tree…". No progress bar and no HUD controls yet. |
| **Empty** (no nodes allocated) | The camera centres on the class start. A hint card sits by the start node: "Click a node next to your class start to begin." It is dismissible and remembered. |
| **Search: no matches** | "No matches" in the count area, and the input gets the error border (without `aria-invalid`, because it is not a form error). Nothing dims. |
| **Over budget** | The points counter is in the warning state. An `over-budget` diagnostic is logged. Allocation is still allowed, because planning beyond the current level is legitimate. |
| **Error: WebGL 2 unavailable** | Instead of the canvas, an error banner "The passive tree can't be drawn" says: "This browser can't draw the passive tree because WebGL 2 is unavailable." It is followed by the **node list**: the allocated node names as HTML lists under one heading per kind, or "No passives allocated." No search and no EmptyState yet. |
| **Error: context lost** | Overlay "Restoring the tree…". It rebuilds automatically; after 3 failures it falls back to the node list. |
| **Error: geometry or data failed** | Banner: "The passive tree data couldn't be loaded. Reload to try again." Action: **Reload**, which retries the load in place, without reloading the page. |
| **Imported build** (interim) | Until the engine reports allocated nodes, the tree draws nothing allocated and an info banner says "Allocated passives of imported builds show in a later version." The node list reads "No passives allocated." |
| **Partial engine support** | Allocation always works. Deltas for stats the engine doesn't compute are not shown. The tooltip's delta section says "Some effects of this node aren't calculated yet" with a "Partial" Tag when the node has unparsed or unsupported stats; those stat lines show the `mod.unsupported` colour plus the "Not supported" Tag. |
| **Assets missing** | Fallback rendering (procedural glyphs) with no blocking message; the status bar notes "Simplified graphics". |
| **Disabled node** | 40% opacity. The tooltip says why ("Requires the Deadeye ascendancy"). |

## Copy

- Search placeholder: "Search nodes". Count: "12 matches" / "1 match" / "No matches".
- Points: "Points 92 / 123", "Ascendancy 6 / 8", "3 over".
- Tooltip kind labels:
  - "Passive", "Attribute passive", "Notable passive", "Keystone"
  - "Jewel socket", "Ascendancy passive", "Ascendancy notable"
  - "Class start", "Ascendancy start", "Group art" (also the node list's headings)
- Tooltip path lines: "Takes 3 points", "Takes 1 point", "Frees 5 points", "Allocated".
- Tooltip hints: "Click to allocate", "Click to remove", "Right-click for options", "Tap again to
  allocate".
- Legend dialog title: "Reading the tree". It holds one row per node kind and state, each drawn with the
  live glyph.
- Visually hidden `h1`: "Passive tree".

## Keyboard map

When the canvas (`role="application"`, `aria-label="Passive tree"`) has focus:

| Keys | Action |
|---|---|
| `←` `→` `↑` `↓` | Move the keyboard cursor to the connected neighbour nearest that direction. With no cursor, it starts at the last allocated node, else the class start. |
| `Shift` + arrows | Pan |
| `PageUp` / `PageDown` | Move the cursor to the next or previous allocated node, in allocation order |
| `+` / `=` and `−` | Zoom in and out about the cursor |
| `0` | Fit the allocated nodes |
| `Enter` / `Space` | Allocate or remove at the cursor |
| `Shift F10` / `ContextMenu` | Node menu |
| `/` | Focus search |
| `Enter` / `Shift Enter` (in search) | Next / previous match |
| `Esc` | Clear the preview, then the search, then leave the canvas (focus goes to the search input) |

- **Announcements:** every cursor move updates a polite live region with the node summary, for example:
  "Notable passive, Fast Acting Toxins, not allocated, takes 3 points. Damaging Ailments deal damage
  12% faster." The delta summary follows after 500ms (see the sidebar spec).
- The tree is never a keyboard trap: Tab leaves the canvas to the HUD controls.

## Assets

Asset mode uses the tree atlases and connector PNGs listed in
[tree-style.md §9](../tree-style.md#9-asset-mode-mapping). The tooltip header art
(`*passiveheader{left,middle,right}.png`) lives in PoB's `src/Assets/`, not in `TreeData/0_5`.
The asset package holds them, with the item header and separator PNGs used by
[items.md](items.md), as `ui/<name>` ([asset-package.md](../asset-package.md)). Without them, the
fallback header is used.

## Playwright screenshots

The camera is fixed by setting the view (centre and zoom) through a test hook, not by scripting
drags. Animations are off. Shots marked "both" run in the `visual:assets` and `visual:fallback` suites.

| Name | Viewport | State |
|---|---|---|
| `tree-overview` | 1440×900 | Reference fixture, LOD0 fit, with no effect art drawn (both) |
| `tree-region` | 1440×900 | LOD1 around the class start (both) |
| `tree-cluster` | 1440×900 | LOD2 on an allocated notable cluster (both). Expect: the group centre art at its constant 15%; allocated notables' effect art at full strength; unallocated notables' effect art at 15%. |
| `tree-effect-art` | 1440×900 | LOD2 on a group with centre art, one allocated notable with effect art, and one unallocated (both). Then hover a third notable two nodes away. Expect: its effect art and that of any notable on the path at full strength, the centre art unchanged, and no edge drawn to the centre art. |
| `tree-close` | 1440×900 | LOD3 on a keystone (both) |
| `tree-hover-path` | 1440×900 | Hovering an unallocated notable 3 nodes away: path preview, tooltip, sidebar deltas, and the effect art of the hovered notable and of any notable on the path at full strength (both) |
| `tree-hover-remove` | 1440×900 | Hovering an allocated node with dependants (both) |
| `tree-search` | 1440×900 | Query "life": matches ringed, others dimmed; group centre art never matches (both) |
| `tree-empty` | 1440×900 | Nothing allocated, hint card (fallback) |
| `tree-keyboard-cursor` | 1440×900 | Cursor on a notable after arrow-key moves (fallback) |
| `tree-attribute-popover` | 1440×900 | Attribute choice open (fallback) |
| `tree-over-budget` | 1440×900 | Over-budget counter (fallback) |
| `tree-no-webgl` | 1440×900 | WebGL disabled → node list (fallback) |
| `tree-narrow` | 390×844 | Fit view and node card open (both) |

**Performance trace** (M4 exit criterion 3): a scripted pan, zoom and fly-to sequence on the reference
fixture, with the median and p95 frame times recorded.
