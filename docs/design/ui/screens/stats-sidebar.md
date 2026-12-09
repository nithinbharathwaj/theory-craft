# Screen: Stats sidebar

The always-visible summary of the build's calculated stats, and the place where every change
shows its effect. The M1 slice ships in M1-26; the full `displayStats` port ships in M4-05; hover
deltas ship in M4-07.

## Purpose

- **User:** a player tuning a build.
- **Question it answers:** "Is this build good enough, and what does this change do to it?"
- **Leads to:** keep or undo a change, or open the breakdown of a number that looks wrong.

## Hierarchy

1. **KPI tiles:** the headline numbers. Life, Energy Shield, Mana and Spirit from M1; DPS and
   Effective Hit Pool once the engine has them.
2. **Issues:** requirement warnings and anything that makes a number untrustworthy.
3. **Grouped stat rows** in PoB's `displayStats` order, so PoB users find things where they expect.
4. **Footer:** calculation time and coverage.

## Layout

### Wide (docked, 320px; 280–420px)

```
┌ STATS ───────────────────────── ⋯ ┐  header 40: display-small "Stats", menu (density, collapse all)
│ Main skill  [Lightning Arrow ▾]    │  Select (M3+)
│ ┌──────────────┬────────────────┐  │
│ │ HIT DPS                       │  │  KPI, spans 2 cols (M3+)
│ │ 184,320.5      ▲ +2.1%        │  │
│ ├──────────────┬────────────────┤  │
│ │ LIFE         │ ENERGY SHIELD  │  │  KPI grid, surface.sunken
│ │ 4,812        │ 1,020          │  │
│ │ Unres. 3,950 │                │  │
│ ├──────────────┼────────────────┤  │
│ │ MANA         │ SPIRIT         │  │
│ │ 1,204        │ 100            │  │
│ └──────────────┴────────────────┘  │
│ ⚠ 1 issue                        › │  Banner (warning), opens list
│ ATTRIBUTES                       ⌄ │  overline group header, collapsible
│ Strength                    152    │  StatRow
│ Dexterity                   281    │
│ Intelligence                 98    │
│ LIFE AND MANA                    ⌄ │
│ Total Life                4,812    │
│ Unreserved Life           3,950    │
│ …                                  │
│ RESISTANCES                      ⌄ │
│ Fire Resistance  [■■■■■■■|]  75% (+12%) │  ResistanceMeter rows
│ Cold Resistance  [■■■■■ ·|]  ⚠ 61%      │
│ …                                  │
├────────────────────────────────────┤
│ Calculated in 4 ms · Coverage ›    │  caption footer, sticky
└────────────────────────────────────┘
```

- The sidebar scrolls as one region. The header and footer stick. The KPI grid scrolls away, but
  while it is out of view a one-line **KPI strip** sticks under the header ("Life 4,812 · ES 1,020 ·
  DPS 184.3K").
- Below 300px wide, resistance bars drop under their labels.

### Medium and narrow

- **Medium:** the same content in a drawer or docked at 280px (see [shell.md](shell.md)).
- **Narrow:** a bottom sheet. The peek (88px) shows the KPI strip with up to 3 KPIs; half height shows
  the KPI grid and Issues; full height shows everything. Delta chips still appear in the peek strip when
  previewing, so the effect of a tap on the tree is visible without opening the sheet.

## Groups and rows

The row list is a typed port of PoB's `displayStats` (`Modules/BuildDisplayStats.lua`): label,
stat key, `fmt`, colour, `condFunc`, `warnFunc`, `overCapStat`, `lowerIsBetter`, `compPercent`. PoB's
empty-entry separators become our group headers:

| Group | Rows (PoB order) | Ships |
|---|---|---|
| Offence | Average hit, attack and cast rate, crit, hit chance, Hit DPS, DoT and ailment DPS, combined DPS, costs | M3 |
| Attributes | Strength, Dexterity, Intelligence; "… Required" rows when unmet (warning) | **M1** |
| Life and mana | Total Life, %Inc Life, Unreserved Life, recovery rows; Total Mana, Unreserved Mana, recovery rows | **M1** (totals and unreserved) |
| Spirit | Total Spirit, Unreserved Spirit | **M1** |
| Energy shield | Energy Shield, recoverable, recovery rows | **M1** (total) |
| Defences | Evasion, Deflection, Armour, Physical damage reduction, Block, Spell suppression | **M1** (Armour, Evasion) |
| Hit pool | Effective Hit Pool, max hit per damage type | M4 |
| Resistances | Fire, Cold, Lightning, Chaos (immune variant) as ResistanceMeter rows, with over-cap | **M1** |
| Other | Movement speed modifier, presence radius | M4 |

**M1 KPI tiles:**
- Life (`Life`, with the secondary line `LifeUnreserved` when it is lower);
- Energy Shield (`EnergyShield`);
- Mana (`Mana`, with the secondary line `ManaUnreserved` when it is lower);
- Spirit (`Spirit`).

The KPI order never changes based on values, so the same number is always in the same place.

## Formatting

- The formatter mirrors PoB `buildMode:FormatStat` and the `fmt` strings: `d`, `.1f`, `.2f`, `d%%`,
  `+.1f%%`, `.2fs`, `.1fm`, plus `pc` and `mod` scaling and `formatNumSep` grouping.
- **The Vitest table tests against PoB-produced strings are the specification** (M4-05).
- The view layer then applies typography only:
  - it replaces `-` with a real minus `−` (U+2212);
  - it puts a thin space before `s` and `m` units;
  - it renders the over-cap suffix `(+12%)` separately in `text.muted`.
- Grouping uses `,` by default (as PoB does). Settings → Number format offers the browser locale.
- **Compact values** (`compactValue` rows and KPI tiles of 100,000 or more): `184.3K`, `1.24M`. The
  exact value is in the tooltip and accessible name.
- A value that is not a finite number shows `—` and logs a diagnostic. `NaN` never reaches the screen.

## Hover deltas (M4-07)

- **Triggers:** hovering or keyboard-focusing a tree node, an item in the picker, or a gem option.
  `Engine.diff` is called after a 60ms debounce. A stale response (a different hover id) is dropped.
- **Shown:** a DeltaChip on every visible row whose formatted value changes, and on the KPI tiles.
  Rows in collapsed groups add a count to the group header ("3 changes"). Values do not change until
  the change is committed.
- **Commit** (allocate, equip): the chips fade, values count up (StatRow `changed` state), and the
  meters tween.
- **Motion and reduced motion:** see DeltaChip and StatRow in [components.md](../components.md#2-stats).
- **Slow diff** (more than 150ms): the sidebar header shows a 2px indeterminate bar. Previous chips stay
  until replaced. A failed diff produces no chips, and the tooltip says "Couldn't preview this change".

## States

| State | What shows |
|---|---|
| **No build** | The sidebar is hidden (shell rule) |
| **Loading** (first calculation) | KPI and row skeletons in final positions. The header says "Calculating…". |
| **Recalculating** | Values stay. The header shows a 2px indeterminate bar after 300ms. Nothing flickers. |
| **Error** (calculation failed or engine restarted) | Last good values at 60% opacity. A Banner at the top says "Showing the last good result. The latest change couldn't be calculated." with the actions **Retry** and **Details** (Diagnostics). |
| **Partial engine support** | A row affected by an `unsupported-mechanic` diagnostic shows the "Partial" Tag (`≈`) after the value. A headline stat the engine doesn't compute at all shows `—` with the caption "Not calculated yet". Other unsupported rows are hidden. The footer says "Some stats aren't calculated yet · Coverage". The link goes to the project's parity scoreboard. |
| **Limited import support** (M1) | An info Tag "Limited support" in the sidebar header. It is a button that opens a Popover repeating the Import notice and showing the count of `unparsed-mod` diagnostics, with a link to Diagnostics. |
| **Warnings** (`warnFunc`) | They are collected into the Issues banner ("2 issues"). It expands in place to a list of messages, each linking to its source. The affected row is in the warning state. |
| **Empty group** (no rows pass `condFunc`) | The group header is hidden |
| **Assets missing** | No change; the sidebar uses no game art |

## Copy

- Header: "Stats". Menu items: "Compact rows", "Collapse all groups", "Expand all groups".
- Group headers: "Offence", "Attributes", "Life and mana", "Spirit", "Energy shield", "Defences",
  "Hit pool", "Resistances", "Other".
- Row labels: PoB's labels verbatim (for example "Total Life", "Unreserved Mana", "Fire Resistance"),
  so the numbers can be checked against PoB side by side.
- Issues banner: "1 issue" / "{n} issues".
- Footer: "Calculated in {ms} ms". The partial note is "Some stats aren't calculated yet · Coverage".
- Error banner: "Showing the last good result. The latest change couldn't be calculated."

## Keyboard and screen readers

| Keys | Action |
|---|---|
| `Tab` | Into the sidebar: Main skill → KPI tiles → Issues → each group header → its rows |
| `↑` `↓` | Move between rows within a group (roving tabindex; a group is one tab stop) |
| `Enter` on a row | Open its breakdown in Calcs (`/calcs?stat=Life`) |
| `Enter` on a group header | Collapse or expand |
| `[` | Collapse the sidebar to its rail (global) |

- The sidebar is `<aside aria-label="Build stats">`. Groups are `<section>`s with `h3` headers. Rows
  are buttons whose names include the value.
- **Announcements:**
  - After a committed change, a polite live region announces up to the 3 largest changes, for example
    "Total Life 4,812, up 214. Fire Resistance 75%, unchanged cap." It is throttled to once per second.
  - Hover previews are **not** announced for mouse users.
  - Keyboard previews (tree cursor, picker option) announce "Preview: Total Life up 214, Hit DPS up
    2.1%" after a 500ms settle.

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `sidebar-m1` | 1440×900 | M1 fixture: KPIs, attributes, pools, resistances (fallback; M1 acceptance) |
| `sidebar-warning` | 1440×900 | Fixture with an unmet Strength requirement → Issues banner and warning row |
| `sidebar-uncapped` | 1440×900 | Fixture with uncapped cold and negative chaos resistance |
| `sidebar-partial` | 1440×900 | Fixture with an unsupported mechanic → Partial tags and footer note |
| `sidebar-error` | 1440×900 | Engine stubbed to fail on the second calculation → stale values and banner |
| `sidebar-loading` | 1440×900 | Engine held → skeletons |
| `sidebar-deltas` | 1440×900 | Hovering a fixed notable (M4-07); chips captured after enter, with animations disabled |
| `sidebar-compact` | 1440×900 | Compact density |
| `sidebar-narrow-peek` / `-full` | 390×844 | Sheet detents |

E2E: the values in `sidebar-m1` equal the goldens for every `M1-23-smoke` fixture. The formatter Vitest tables
match PoB `fmt` output.
