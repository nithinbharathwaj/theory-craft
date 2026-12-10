# Screen: Build overview (M1)

Route `/b/:buildId` until the Tree screen exists (M4-03); after that the route redirects to the tree
and this content moves into the Tree screen's empty state and the Diagnostics drawer. It shows the
build's identity, the stats sidebar and the diagnostics.

## Purpose

- **User:** a player who has just created or imported a build.
- **Question it answers:** "Is this my character, and was everything calculated?"
- **Leads to:** reading the sidebar, fixing what Diagnostics reports, editing the character, or
  starting another build.

## Hierarchy

1. **The stats sidebar** (left): the answer.
2. **The build header:** name, class, ascendancy, level, and the Edit character action.
3. **For a new build, a "ready" panel** that says what this early version calculates.
4. **Diagnostics:** what could not be calculated, or "No problems found".

## Layout

### Wide (1280px and up)

```
┌──────────────────────────────────────────────────────────────────────────────────────┐
│ [tc] theory-craft │ Infernalist build  Witch · Infernalist · Level 1 │   + New build  Import │ top bar 56
├──────────────┬───────────────────────────────────────────────────────────────────────┤
│ Stats    [i] │  [medallion] Infernalist build                    [✎ Edit character] │ BuildHeader
│ ┌────┬────┐  │           (Witch) (Infernalist) (Level 1)  Created just now           │
│ │Life│ ES │  │  ┌─────────────────────────────────────────────────────────────────┐  │
│ ├────┼────┤  │  │ (✓) Your Witch is ready                       What's supported │  │ ReadyPanel
│ │Mana│Spir│  │  │     The sidebar shows a level 1 Witch with nothing allocated…   │  │ (new builds)
│ └────┴────┘  │  │ ┌ Passive tree ┐ ┌ Skills ┐ ┌ Items ┐   coming in a later version│  │
│ Attributes ⌄ │  └─────────────────────────────────────────────────────────────────┘  │
│ • Strength 7 │  ┌ Diagnostics ───────────────────────────────────── 0 problems ┐     │
│ …            │  │ (✓) No problems found                                         │     │
│ Resistances  │  └───────────────────────────────────────────────────────────────┘     │
├──────────────┴───────────────────────────────────────────────────────────────────────┤
│ status bar 28                                                                         │
└──────────────────────────────────────────────────────────────────────────────────────┘
```

- **Sidebar:** see [stats-sidebar.md](stats-sidebar.md).
- **Main:** `surface.base`, 32px padding, content max width 1040px, 20px between blocks.
- **BuildHeader:** a `md` ClassMedallion (the ascendancy's art, or the class's), then the build name
  in `title-screen` with the identity Chips under it ("Witch", "Infernalist", "Level 1"; a build
  that decided later shows "No ascendancy" in `text.muted`), then a caption ("Created just now" for
  new builds, "Imported just now" for imports). **Edit character** (secondary, pencil icon) sits on
  the right.
- **ReadyPanel** (new builds only, until the tree ships): a Panel with a 48px `status.positive`
  check emblem, the title "Your {Class} is ready" in `title-panel`, a `body` line, a ghost "What's
  supported" link, and three dashed "coming later" tiles (Passive tree, Skills, Items). It is
  dismissible with a close icon button; dismissal is remembered per build.
- **Diagnostics:** the DiagnosticsList in a Panel titled "Diagnostics" with the count on the right.

### Medium and narrow

- **Medium:** the sidebar docks at 280px from 1024px; below, it is a drawer (see [shell.md](shell.md)).
  The ReadyPanel's tiles stack.
- **Narrow:** the sidebar is the bottom sheet. The BuildHeader stacks: medallion and name on one
  row, chips under, Edit character as a full-width secondary button. The ReadyPanel tiles are
  hidden; its body text stays.

## Data

| Field | Source | Format |
|---|---|---|
| Build name | `LoadedBuild.name` (new builds: from the flow; imports: the file name, else "{Ascendancy or Class} build") | Plain text, ellipsised at one line with the full name in a tooltip |
| Class, ascendancy, level | `LoadedBuild.character` | Chips; "Level 1"; "No ascendancy" |
| Origin and time | `LoadedBuild.origin`, `createdAt` | "Created just now" / "Imported 5 minutes ago" (relative, absolute local time in a tooltip) |
| Stats | `CalcResult.output` | See the sidebar spec |
| Diagnostics | `CalcResult.diagnostics` | See DiagnosticsList |

For imports, `character` comes from the engine: `CalcResult` gains `character: { className,
ascendancyName: string | null, level }`, which the setup stage already knows after resolving the
ids. The mock reads it from the fixture TOML's `character` line. Until it is there, imported builds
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
| **New build, calculated** | Header, ReadyPanel, Diagnostics (usually empty) |
| **Imported build** | Header, Diagnostics; no ReadyPanel |
| **Recalculating** (after Edit character) | Values stay; the sidebar header shows its 2px progress bar after 300ms |
| **Calculation failed** | The sidebar's error state; Diagnostics shows the engine error |
| **Diagnostics present** | The Panel header count is a warning or error Badge, and the status bar shows the count |

## Copy

- Header action: "Edit character". Tooltip on imports: "Editing imported builds comes with the
  passive tree."
- ReadyPanel: title "Your {Class} is ready"; body "The sidebar shows a level {n} {Class} with
  nothing allocated or equipped. This early version calculates base stats; the rest comes next.";
  link "What's supported"; tiles "Passive tree", "Skills", "Items", each "Coming in a later
  version"; close button "Dismiss".
- Diagnostics title: "Diagnostics"; count "0 problems", "1 warning", "2 errors · 5 warnings".
- `<title>`: "{Build name} · theory-craft".

## Keyboard and screen readers

- Tab order: top bar → sidebar → BuildHeader (Edit character) → ReadyPanel link and Dismiss →
  Diagnostics.
- On arrival from Create or Import, focus moves to the build name (`h1`), and the shell's polite
  live region announces "Calculated".
- The identity chips are text, not buttons, until BuildIdentity editing ships.

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `build-new` | 1440×900 | New Witch, Decide later, level 1 (fallback; M1 baseline) |
| `build-imported` | 1440×900 | `custom-defences-monk-l50-unsupported-line` with its warning |
| `build-new-narrow` | 390×844 | New Witch, sheet at peek |
