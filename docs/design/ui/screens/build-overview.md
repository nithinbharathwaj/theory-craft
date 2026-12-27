# Screen: Build overview (M1)

Route `/b/:buildId`. It shows the build's identity, the stats sidebar and the diagnostics.

**Interim:** the overview stays at this route, and the Passive tree tile in **Coming next** links to the
[tree screen](tree.md). The redirect from `/b/:buildId` to the tree, which moves this content into the
tree's empty state and the Diagnostics drawer, is deferred to the task that builds those two.

## Purpose

- **User:** a player who has just created or imported a build.
- **Question it answers:** "Is this my character, and was everything calculated?"
- **Leads to:** reading the sidebar, fixing what Diagnostics reports, editing the character, or
  starting another build.

## Hierarchy

1. **The stats sidebar** (left): the numbers. It stays the source of truth for every value.
2. **The bento overview** (main), read left to right, top to bottom:
   1. the **identity tile**: is this my character (name, class, ascendancy, level, art), and the
      Edit character action;
   2. the **Resistances tile**: the one verdict a new or imported build most often fails, led by
      "2 of 4 at cap";
   3. **Attributes**, **Defences** and **Diagnostics**: what else was calculated, and whether
      anything could not be;
   4. **Coming next**: what this early version does not do yet (new builds and imports alike).

The overview does not repeat the KPI tiles from 1024px up, where the sidebar shows them. Below
1024px, Stats is a collapsed disclosure above the bento and a **Pools** tile carries the KPIs and
comes second.

## Layout

### Wide (1280px and up)

```
┌──────────────────────────────────────────────────────────────────────────────────────────┐
│ [tc] theory-craft │ (m) Infernalist build  Witch · Infernalist · Level 1 │  [⌕ Search  Ctrl K]  + New build  Import │ glass chrome 56
├──────────────┬───────────────────────────────────────────────────────────────────────────┤
│ Stats  [Ltd] │  ┌──────────────────────────────┐ ┌──────────────────────────────┐        │
│ ┌────┬────┐  │  │ scrim ▓▓▓▓▓▓▓▓▓▓▓▒▒░░  ascend-│ │ Resistances        Breakdown │        │
│ │Life│ ES │  │  │ (med 64)              ancy   │ │ 2 of 4  at cap               │ BentoGrid
│ │ 65 │ 0  │  │  │ Infernalist build     art    │ │ • Fire               −50%    │ 4 cols, 16 gap
│ │╱╲_•│----│  │  │ (Witch)(Infernalist)(Lv 1)   │ │ [·························|·] │
│ ├────┼────┤  │  │ Created just now             │ │ ⚠ 125% below the 75% cap     │
│ │Mana│Spir│  │  │ [✎ Edit character]           │ │ • Cold … (4 rows)            │
│ └────┴────┘  │  └──────────────────────────────┘ └──────────────────────────────┘        │
│ Attributes ⌄ │  ┌──────────────┐┌──────────────┐ ┌──────────────────────────────┐        │
│ …            │  │ Attributes   ││ Defences     │ │ Diagnostics       0 problems │        │
│ Resistances  │  │ • Strength 7 ││ • Armour   0 │ │ (✓) No problems found        │        │
│ [meters]     │  │ • Dex      7 ││ • Evasion  7 │ │     Every modifier …         │        │
│              │  │ • Int     15 ││ • ES       0 │ │     Calculated in 1 ms · WASM engine│ │
│ Calculated … │  └──────────────┘└──────────────┘ └──────────────────────────────┘        │
│              │  ┌─────────────────────────────────────────────────────────────────┐      │
│              │  │ Coming next                                   What's supported  │      │
│              │  │ [▦ Passive tree] [◇ Skills] [⛨ Items]  (dashed; tree is a link)     │      │
│              │  └─────────────────────────────────────────────────────────────────┘      │
├──────────────┴───────────────────────────────────────────────────────────────────────────┤
│ ● Engine ready · Tree 0_5 · PoB 0ed218c5                          About · Support the project │ glass chrome 28
└──────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Sidebar:** see [stats-sidebar.md](stats-sidebar.md). Glass panel (no blur) on the backdrop,
  sticky under the top bar.
- **Main:** transparent over the backdrop, 28px top and 32px side padding, BentoGrid max 1120px.
- **Tiles** (BentoTile, see [components.md](../components.md#bentogrid-and-bentotile)):

| Tile | Span (wide) | Content | Effects |
|---|---|---|---|
| Identity | 2 × 2, min-height 300px | The ascendancy's card art (or the class's) fills the tile from 30% to the right edge; a horizontal scrim (`ink.950` 0.92 → 0.84 at 54% → 0 at 82%) keeps the left 52%, where all text sits, at or above `art.scrimFloor`. In it, bottom-aligned: a `md` ClassMedallion, the build name as the page `h1` (`title-screen`), the identity Chips, the origin caption, and **Edit character** (secondary). | Spotlight, Parallax, art zoom 1.04 |
| Resistances | 2 × 2 | Header "Resistances" and a "Breakdown" link (Calcs). The verdict "{n} of 4" in `kpi` type plus "at cap" in `text.muted`. Then the four ResistanceMeter bento rows (Fire, Cold, Lightning, Chaos). | Spotlight; meters tween and glow at cap |
| Pools | 4 × 1, narrow and medium below 1024px only | The four KpiTiles (Life, Energy shield, Mana, Spirit) in a row (2 × 2 on narrow), with count-up and sparklines. | As KpiTile |
| Attributes | 1 × 1 | Strength, Dexterity, Intelligence: a 6px stat mark, the label, the value at 20/24 600 right-aligned; the highest in `text.primary`, the others `text.secondary`. | Spotlight; values count up |
| Defences | 1 × 1 | Armour, Evasion, Energy shield, as Attributes. | Spotlight; values count up |
| Diagnostics | 2 × 1 | The verdict row: a 44px status emblem (`status.positive` check on `positiveBg`, or `status.warning` alert on `warningBg`), the title "No problems found" or "{n} warnings", one line of body (the first message), and the caption "Calculated in {ms} ms · {Engine}". The count on the header's right. "View all" opens the Diagnostics drawer when there are any. | Spotlight |
| Coming next | 4 × 1 | Three dashed tiles (Passive tree, Skills, Items) with a 24px icon, the name and a caption; "What's supported" link on the right. Passive tree links to the tree screen, captioned "View the allocated passives"; Skills and Items read "Coming in a later version". | None |

### Medium (768–1279px) and narrow

The drawer and the stats sheet below are as designed, not built. What ships below 1024px is in
[stats-sidebar.md](stats-sidebar.md#medium-and-narrow) ("Below 1024px").

- **Medium:** the sidebar docks at 280px from 1024px; the grid has 4 columns from 1024px and 2
  below. Below 1024px the sidebar is a drawer and the **Pools** tile appears (span 2).
- **Narrow:** one column, 12px gaps, 16px padding. Order: Identity (art at 25% behind a full
  0.84 scrim), Pools, Resistances, Attributes, Defences, Diagnostics, Coming next (its three tiles
  stack). The stats sheet's peek bar (glass chrome, 64px) shows Life, ES and Mana.

## Data

| Field | Source | Format |
|---|---|---|
| Build name | `LoadedBuild.name` (new builds: from the flow; imports: the file name, else "{Ascendancy or Class} build") | Plain text, ellipsised at one line with the full name in a tooltip |
| Class, ascendancy, level | `LoadedBuild.character` | Chips; "Level 1"; "No ascendancy" |
| Origin and time | `LoadedBuild.origin`, `createdAt` | "Created just now" / "Imported 5 minutes ago" (relative, absolute local time in a tooltip) |
| Stats | `CalcResult.output` | See the sidebar spec |
| Attributes tile | `output.Str`, `Dex`, `Int` | Whole numbers, grouped (`1,234`) |
| Defences tile | `output.Armour`, `Evasion`, `EnergyShield` | Whole numbers, grouped |
| Resistances tile | `output.{Fire,Cold,Lightning,Chaos}Resist`, `…ResistOverCap`, `Missing…Resist` | Signed whole percent with a real minus (`−50%`). The cap is value + `Missing…Resist` when below it, else value; "Capped" when `Missing…Resist` is 0; "Capped, {OverCap}% over" when `OverCap` > 0; "{Missing}% below the {cap}% cap" otherwise. The verdict counts capped rows. |
| Sparkline history | build store, this session only | The last 12 committed values per KPI; not persisted |
| Identity art | art manifest | `ascendancy:{internalId}` card-640, else `class:{name}`; fallback: no art, the tile is plain glass |
| Diagnostics | `CalcResult.diagnostics` | See DiagnosticsList |

For imports, `character` comes from the engine: `CalcResult` gains `character: { className,
ascendancyName: string | null, level }`, which the setup stage already knows after resolving the
ids. The WASM engine does not report it yet. Until it does, imported builds
show the name only and no chips.

## Edit character

- **New builds:** opens the New build flow at step 3 with the current choices
  (`/new/details?class=…&ascendancy=…&level=…&edit=<buildId>`). The footer's primary says "Save
  changes", and Back still reaches steps 1 and 2. Saving recalculates the same build id and returns
  here with the toast "Updated {name}".
- **Imported builds:** the button is shown with `aria-disabled="true"` and the tooltip "Editing
  imported builds comes with the passive tree." Changing the class of a build with an allocated tree
  needs tree pathing (M4-04).

## States

| State | What shows |
|---|---|
| **Unknown build id** | Redirect to `/` with the toast "That build isn't saved in this browser." |
| **New build, calculated** | All tiles; Diagnostics usually "No problems found"; origin caption "Created just now" |
| **Imported build** | All tiles; origin caption "Imported just now"; Edit character is `aria-disabled` |
| **No art** (fallback mode, art off, image failed, forced colours) | The identity tile is plain glass with a monogram medallion; same layout |
| **Loading** (first calculation after Create or Import) | The tile frames render at once with Skeleton bodies (shimmer); the sidebar shows its skeleton. Focus waits for the `h1`. |
| **Recalculating** (after Edit character) | Values stay; the sidebar header shows its 2px progress bar after 300ms; when the result lands, changed values count up, meters tween, sparklines grow a point and the KPI sweep plays |
| **Calculation failed** | The sidebar's error state; Diagnostics shows the engine error |
| **Diagnostics present** | The Diagnostics tile shows the warning emblem, "{n} warnings", the first message and "View all"; the header count is a warning or error Badge, and the status bar shows the count |

## Copy

- Tile titles: "Resistances", "Pools", "Attributes", "Defences", "Diagnostics", "Coming next".
  Links: "Breakdown", "View all", "What's supported". Verdict: "{n} of 4" + "at cap". Meter
  captions: "Capped", "Capped, {n}% over", "{n}% below the {cap}% cap".
- Header action: "Edit character". Tooltip on imports: "Editing imported builds comes with the
  passive tree."
- Coming next tile (replaces 2.0's ReadyPanel, and is shown for imports too): tiles "Passive
  tree" (a link, "View the allocated passives"), "Skills" and "Items" (each "Coming in a later
  version"); link "What's supported". It is not
  dismissible in M1: it is a fact about the app, not a notice about the build.
- Diagnostics title: "Diagnostics"; count "0 problems", "1 warning", "2 errors · 5 warnings".
- `<title>`: "{Build name} · theory-craft".

## Keyboard and screen readers

- Tab order: top bar → sidebar → identity tile (Edit character) → Resistances (Breakdown) →
  Diagnostics (View all) → Coming next (What's supported). The DOM order is Identity, Pools
  (hidden on wide), Resistances, Attributes, Defences, Diagnostics, Coming next at every width,
  so reading order never depends on CSS `order`.
- Each tile is a `<section>` labelled by its `h2`; the identity tile is labelled by the `h1`.
- Meters are `role="meter"` with `aria-valuetext` ("−50%, 125% below the 75% cap").
- On arrival from Create or Import, focus moves to the build name (`h1`), and the shell's polite
  live region announces "Calculated".
- The identity chips are text, not buttons, until BuildIdentity editing ships.

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `build-new` | 1440×900 | New Witch, Decide later, level 1 (fallback; M1 baseline) |
| `build-imported` | 1440×900 | `custom-defences-monk-l50-unsupported-line` with its warning |
| `build-new-narrow` | 390×844 | New Witch, sheet at peek |
| `build-imported-capped` | 1440×900 | `resist-max-mercenary-l90`: 2 of 4 capped, glow on the cold and chaos meters |
| `build-loading` | 1440×900 | Engine held: tile skeletons (static under reduced motion) |
| `build-hover-identity` | 1440×900 | Pointer over the identity tile (spotlight; parallax is off under reduced motion) |
