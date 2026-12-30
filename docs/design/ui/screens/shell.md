# Screen: App shell

The frame around every screen: top bar, navigation, stats sidebar, status bar, command palette,
toasts and global shortcuts. Shipped in M1-25 (minimal) and finished in M4-09.

## Purpose

- **User:** a player planning or checking a build.
- **Question it answers:** "What build am I looking at, is it calculated correctly, and where do I go next?"
- **Leads to:** moving between Tree, Skills, Items, Calcs and Config with the stats always in view.

## Hierarchy

1. **The build** (name, class, ascendancy, level) and **where I am** (the active tab).
2. **The stats sidebar**: always visible on wide layouts, so every change shows its effect.
3. **Health**: engine status, diagnostics count and data version, quietly in the status bar.

## Routes

| Route | Screen | Needs a build |
|---|---|---|
| `/` | [Start](start.md) (home: New build or Import; recent builds from M4-08) | no |
| `/import` | [Import](import.md) | no |
| `/import/planner` | [Planner file import](planner-import.md) review step (needs the import result in router state, else redirects to `/import`) | no |
| `/new/class`, `/new/ascendancy`, `/new/details` | [New build](new-build.md) flow (`/new` redirects to `/new/class`) | no |
| `/b/:buildId` | Redirects to Tree. In M1, before the tree exists, it shows the [build overview](build-overview.md): the sidebar, the build header and Diagnostics. | yes |
| `/b/:buildId/tree` | [Tree](tree.md) (default for a build) | yes |
| `/b/:buildId/skills` | [Skills](skills.md) | yes |
| `/b/:buildId/items` | [Items](items.md) | yes |
| `/b/:buildId/calcs` (`?stat=Life`) | [Calcs](calcs.md) | yes |
| `/b/:buildId/config` | [Config](config.md) | yes |
| `/about` | [About](about.md) | no |

Routes are relative to the deploy base path (GitHub Pages serves the app under a sub-path). Deep
links rely on the static `404.html` fallback that redirects into the app. `buildId` is the local
IndexedDB id. An unknown id redirects to `/` with the toast "That build
isn't saved in this browser."

## Layout

### Wide (≥ 1280px)

```
┌──────────────────────────────────────────────────────────────────────────────────────┐
│ [tc] theory-craft │ Lightning Deadeye ✎  Ranger · Deadeye · Level 92 │ Tree Skills Items Calcs Config │ ⌘K  + New build  Import  Export  ⋯ │  topbar 56
├──────────────┬───────────────────────────────────────────────────────────────────────┤
│ STATS        │                                                                       │
│ sidebar      │   main: route content                                                 │
│ 320px        │   (the tree canvas is full-bleed; other screens use a 12-col grid,    │
│ (280–420,    │    max 1200px, 24px gutters, 24px outer padding)                      │
│ resizable)   │                                                                       │
│              │                                                                       │
├──────────────┴───────────────────────────────────────────────────────────────────────┤
│ ● Engine ready · 4 ms │ ⚠ 2 · ⓘ 1 diagnostics │      Tree 0_5 · PoB 0ed218c5 · Game art │ About · Support the project │  status bar 28
└──────────────────────────────────────────────────────────────────────────────────────┘
```

- **Top bar** (2.1: `effect.glass.chrome`, frosted, sticky, with an `effect.gradient.hairline`
  bottom edge instead of the `border.subtle` line; 24px side padding), from left to right:
  - the brand, linking to `/`: the 30px monogram tile (2.1: `effect.gradient.accent` with a soft ember glow, 9px radius, "tc" in
    Cinzel 13/700 `text.onAccent`) and the wordmark "theory-craft" in `wordmark` type,
    `text.primary`;
  - BuildIdentity, after a 1px `border.subtle` divider;
  - the route tabs, centred in the remaining space;
  - the actions: a palette button showing "Search" with a `Ctrl K` hint, **New build** (ghost, plus
    icon), **Import** (ghost), Export (secondary), and an overflow menu.
  - On Start and Import the bar holds only the brand and an "About" ghost link. On New build flow
    routes it holds the brand and a ghost **Cancel**.
- **The overflow menu (⋯)** holds:
  - Build library
  - Settings: game art on/off, reduce motion, reduce transparency (2.1), tilt cards (2.1), number
    format, density
  - Keyboard shortcuts
  - Diagnostics
  - About theory-craft
  - Support the project ↗
- **Sidebar:** `surface.raised` with a 1px `border.subtle` right edge. It is resizable by dragging its
  edge or with the keyboard: focus the handle, then use ←/→ in 16px steps. The width is remembered.
  `[` collapses it to a 48px rail showing the KPI icons and values.
- **Main (2.1):** transparent over the aurora Backdrop on every route except the tree, whose
  canvas has `effect.vignette` and hides the backdrop. Panels on it are glass. No grain in the
  chrome; the backdrop's static noise sits under the content at 2.5%.
- **Status bar** (2.1: `effect.glass.chrome` with a hairline top edge, 28px, `caption` type, hidden on New build flow routes, where the
  FlowFooter takes its place): it acts as the footer. It shows the engine state
  ("Engine ready", "Calculating…", "Engine unavailable"). It holds the single
  persistent **"Support the project"** link (`text.muted`, underlined, external icon) at the far
  right, next to "About".

### Medium (768–1279px)

- The top bar keeps the brand, a shortened BuildIdentity ("Lightning Deadeye · Level 92"), the tabs
  and the palette button. New build, Import and Export move into the overflow menu.
- From 1024px up, the sidebar is docked at 280px. Below 1024px it is an overlay drawer opened by a
  "Stats" button at the left of the top bar, with a scrim; focus moves into the drawer. (As designed,
  not built: below 1024px Stats is a collapsed disclosure above the bento; see
  [stats-sidebar.md](stats-sidebar.md#medium-and-narrow).)
- The status bar stays.

### Narrow (< 768px)

```
┌───────────────────────────────┐
│ ≡  Lightning Deadeye    ⌕  ⋯ │ topbar 48
├───────────────────────────────┤
│                               │
│   main                        │
│                               │
├───────────────────────────────┤
│ Life 4,812 · ES 1,020 · … ⌃   │ stats sheet, peek 88
├───────────────────────────────┤
│  Tree  Skills  Items  Calcs ⋯ │ bottom nav 56
└───────────────────────────────┘
```

- The bottom nav has 5 items with icon and label: Tree, Skills, Items, Calcs and More. More opens a
  sheet with Config, Diagnostics, Build library, Settings, About and **Support the project**.
- The stats sidebar becomes a bottom **sheet**. Its peek shows the first three KPIs on one line, and
  it expands to half or full height.
- The status bar is hidden. Engine status moves to the More sheet header, and errors surface as banners.

## Components

Button, Tabs (route), BuildIdentity, Drawer and Sheet, Panel, Badge, Kbd, Menu, Dialog
(Settings, Keyboard shortcuts), CommandPalette, Toast, Banner, Skeleton; see
[components.md](../components.md).

## States

| State | What shows |
|---|---|
| **App loading** (first visit, WASM and data downloading) | The top bar renders immediately. Main shows a centred skeleton plus the caption "Loading the calculation engine… 1.8 of 3.2 MB". The progress bar is a `role="progressbar"`. |
| **No build loaded** | Route tabs are hidden. The sidebar is hidden. `/` shows Start. |
| **Engine busy** | The status bar dot pulses, with the text "Calculating…" (static under reduced motion). If a calculation takes longer than 300ms, the sidebar header shows a 2px indeterminate bar. Previous values stay. |
| **Engine crashed or timed out** | The worker respawns automatically. A toast (error, persistent) says "The calculation engine stopped and was restarted. Your build is safe." with the action **Show details** (Diagnostics). The sidebar shows the last good values with "Showing last good result". |
| **Engine failed to start** (WASM unsupported or download failed) | A full-width error banner says "The calculation engine couldn't start. Check your connection and reload." with the action **Reload**. Tree and Items stay viewable; stats show "—". |
| **Partial engine support** | The status bar diagnostics button shows the warning count. Affected stats carry the "Partial" Tag (see [stats-sidebar.md](stats-sidebar.md)). |
| **Assets missing** (package absent, fetch failed, or turned off) | The UI renders in fallback mode with no blocking message. The status bar says "Simplified graphics" with an info icon; its tooltip reads "Game art isn't available, so simplified graphics are shown. Turn it on in Settings or check your connection." One `assets-missing` info diagnostic is logged. |
| **Offline** (PWA) | The status bar shows "Offline". Everything works from cache except fetching game art for the first time. |
| **Update available** (service worker) | Info toast "A new version is ready." with the action **Reload**. It never reloads by itself. |

## Copy

- Wordmark: `theory-craft` (always lower case, never "Theory Craft").
- `<title>`: `{Build name} · theory-craft`, or `theory-craft · build planner for Path of Exile 2` on `/`.
- Meta description: "A free, source-available build planner for Path of Exile 2. Fan-made; not affiliated
  with or endorsed by Grinding Gear Games."
- Status bar items:
  - engine status: "Engine ready", "Calculating…", "Engine restarted", "Engine unavailable";
  - diagnostics: "2 errors · 5 warnings";
  - data version: "Tree 0_5 · PoB 0ed218c5";
  - art: "Game art" / "Simplified graphics";
  - "About", "Support the project".
- Skip link (first focusable element, visible on focus): "Skip to content".

**Brand guardrails:**
- no PoE2 logo;
- "Path of Exile 2" appears only descriptively and never next to the wordmark;
- the app icon and favicon are our own monogram: "tc" in Cinzel in `text.onAccent` on an
  `accent.fill` rounded square (the top bar's monogram tile);
- no ads, accounts or payment UI anywhere.

## Keyboard map (global)

| Keys | Action |
|---|---|
| `Ctrl K` / `⌘ K` | Open command palette |
| `/` | Focus the tree search (on Tree), otherwise open the palette |
| `g` then `t` `s` `i` `c` `o` | Go to Tree, Skills, Items, Calcs, Config |
| `g` then `h` / `a` | Go to Start (home) / About |
| `n` | New build (from anywhere outside the flow) |
| `i` | Import |
| `[` | Collapse or expand the stats sidebar |
| `Ctrl Z` / `Ctrl Shift Z` (`⌘` on macOS) | Undo / redo build edits |
| `Ctrl S` / `⌘ S` | Save to the build library |
| `?` | Keyboard shortcuts dialog |
| `Esc` | Close the topmost overlay (palette, dialog, sheet, tooltip) |

Single-key shortcuts are ignored while focus is in a text field, and they can be turned off in
Settings (WCAG 2.1.4).

**Tab order:** skip link → brand → BuildIdentity → route tabs → top bar actions → sidebar →
main → status bar.

## Accessibility

- Landmarks: `header` (top bar), `nav` (route tabs, labelled "Build sections"), `aside` (stats,
  labelled "Build stats"), `main`, and `footer` (status bar).
- A polite live region in the shell announces "Calculated" or "Calculation failed" only after an
  action the user took (import, allocate, equip). It never announces on hover.
- On route change, focus moves to the screen's `h1` (visually hidden on Tree), and the title updates.

## Playwright screenshots

Use the reference fixture, reduced motion, fonts loaded and DPR 1. Run every shot in both
`visual:fallback` and `visual:assets` unless marked.

| Name | Viewport | State |
|---|---|---|
| `shell-wide` | 1440×900 | Tree route, build loaded, idle |
| `shell-medium-drawer-open` | 1024×768 | Sidebar docked at 280px |
| `shell-medium-768-drawer` | 768×1024 | Stats drawer open (as designed, not built) |
| `shell-narrow` | 390×844 | Tree, sheet at peek |
| `shell-narrow-more` | 390×844 | More sheet open (shows the Support link) |
| `shell-engine-restarted` | 1440×900 | Forced worker panic → toast plus stale sidebar (fallback only) |
| `shell-assets-missing` | 1440×900 | Assets suite with the package removed → "Simplified graphics" status (assets suite only) |
| `palette-open` | 1440×900 | Palette open with the query "life" |
| `shortcuts-dialog` | 1440×900 | `?` dialog |
