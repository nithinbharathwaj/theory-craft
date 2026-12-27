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
3. **Grouped stat rows** in PoB's `displayStats` order (groups and rows alike), so PoB users find
   things where they expect.
4. **Footer:** calculation time, and a note when some stats aren't calculated yet.

## Layout

### Wide (docked, 320px; 280–420px)

```
┌ Stats ──────────────── [Limited support] ⋯ ┐  header 48: title-small "Stats", tags, menu
│ Main skill  [Lightning Arrow ▾]            │  Select (M3+)
│ ┌───────────────────────────────────────┐  │
│ │ ■ Hit DPS                              │  │  KPI, spans 2 cols (M3+)
│ │ 184,320.5      ▲ +2.1%                 │  │
│ └───────────────────────────────────────┘  │
│ ┌──────────────────┐ ┌──────────────────┐  │  KpiTile grid, 8px gap
│ │ ■ Life           │ │ ■ Energy shield  │  │  label + 8px stat mark
│ │ 4,812            │ │ 1,020            │  │  kpi 28/32
│ │ Unreserved 3,950 │ │                  │  │  caption
│ └──────────────────┘ └──────────────────┘  │
│ ┌──────────────────┐ ┌──────────────────┐  │
│ │ ■ Mana  1,204    │ │ ■ Spirit  100    │  │
│ └──────────────────┘ └──────────────────┘  │
│ ⚠ 1 issue                                › │  Banner (warning), opens list
│ Attributes                               ⌄ │  label group header, collapsible
│ • Strength                       152       │  StatRow: mark, label, value, 48px gutter
│ • Dexterity                      281       │
│ • Intelligence                    98       │
│ Life and mana                            ⌄ │
│ • Total Life                   4,812       │
│ • Unreserved Life              3,950       │
│ …                                          │
│ Resistances                              ⌄ │
│ • Fire Resistance                 75% (+12%)│  ResistanceMeter: two lines
│ [■■■■■■■■■■■■■■■■■■■■■■■■■■■■■■|·····]      │
│ • Cold Resistance              ⚠ 61%       │
│ [■■■■■■■■■■■■■■■■■■■■■■    ·   |·····]      │
├────────────────────────────────────────────┤
│ Calculated in 4 ms                         │  caption footer 36, sticky
└────────────────────────────────────────────┘
```

- Glass panel (2.1: `effect.glass.panel`, no blur, sticky under the top bar; fallback
  `surface.raised`) with a 1px white inner edge at 6% on the right. The header is 48px with 16px side
  padding and a 1px `border.subtle` bottom edge; the scroll area has 12px padding and 16px between
  groups; the footer is 36px with a 1px `border.subtle` top edge.
- The stats body is a focusable region named "Build stats" only while it overflows (`useOverflows`).
- The sidebar scrolls as one region. The header and footer stick. The KPI grid scrolls away, but
  while it is out of view a one-line **KPI strip** sticks under the header ("Life 4,812 · ES 1,020 ·
  DPS 184.3K").
- **Group headers** are 32px rows: the group name in `label` `text.muted`, sentence case, with a 16px
  chevron on the right. They replace 1.x's uppercase overlines.
- **One value column.** Every row, resistance rows included, ends its value on the same vertical line,
  48px from the right edge; the 48px gutter holds over-cap figures and delta chips.
- **Labels are neutral** (`text.secondary`) with a 6px stat mark; KPI labels have an 8px mark. In 1.x
  the labels themselves were coloured. The words keep PoB's labels verbatim.

### Medium and narrow

- **Below 1024px:** Stats is a collapsed disclosure above the bento (the "Stats" heading is its
  toggle). The [Pools tile](build-overview.md) carries the KPIs there.
- **Medium (as designed, not built):** the same content in a drawer or docked at 280px (see [shell.md](shell.md)).
- **Narrow (as designed, not built):** a bottom sheet (`surface.raised`, `radius.lg` top corners, `elevation.4`). The peek (88px) shows the KPI strip with up to 3 KPIs; half height shows
  the KPI grid and Issues; full height shows everything. Delta chips still appear in the peek strip when
  previewing, so the effect of a tap on the tree is visible without opening the sheet.

## Groups and rows

The row list is a typed port of PoB's `displayStats` (`Modules/BuildDisplayStats.lua`): label,
stat key, `fmt`, colour, `condFunc`, `warnFunc`, `overCapStat`, `lowerIsBetter`, `compPercent`. PoB's
empty-entry separators become our group headers:

| Group | Rows (PoB order) | Ships |
|---|---|---|
| Offence | Average hit, attack and cast rate, crit, hit chance, Hit DPS, DoT and ailment DPS, combined DPS, costs | M3 |
| Attributes | Strength, Dexterity, Intelligence; "… Required" rows when unmet (warning); Devotion, Tribute | **M1** |
| Hit pool | Effective Hit Pool, max hit per damage type | M4 |
| Accuracy | MH and OH Accuracy, only with Precise Technique (warning when below Life) | M4 |
| Nightguard | Total Nightguard, Reserved Nightguard | M4 |
| Spirit | Total Spirit, Unreserved Spirit | **M1** |
| Life and mana | Total Life, %Inc Life, Unreserved Life, recovery rows; Total Mana, Unreserved Mana, recovery rows | **M1** (totals and unreserved) |
| Energy shield | Energy Shield, recoverable, recovery rows; Runic Ward and its recovery; Guard | **M1** (total) |
| Rage | Rage, Rage Regen | M4 |
| Recovery | Total Degen, Total Net Recovery, net Life, Mana, Runic Ward and ES recovery | M4 |
| Defences | Evasion, Deflection, Armour, Physical damage reduction, Block, Spell suppression | **M1** (Armour, Evasion) |
| Resistances | Fire, Cold, Lightning, Chaos (immune variant) as ResistanceMeter rows, with over-cap | **M1** |
| Other | Movement speed modifier, presence radius; Full DPS and Full DoT DPS last | M4 |

The groups follow PoB's separators in order. Two adjacent PoB blocks share one group where their
rows belong together: Devotion and Tribute sit in Attributes, and Runic Ward and Guard sit in Energy
shield. Life and Mana, two PoB blocks, are one group as in M1. PoB's Movement, Presence and Full DPS
blocks share Other, with Full DPS last as in PoB.

Rows that need a main-skill flag (`flag` in PoB) stay hidden until the engine reports the main
skill's flags. PoB's commented-out "potentially useful mods" block (Quantity Multiplier, Stored
Uses, the Duration, Projectile and Bounce rows, Aura and Curse effect, Item Quantity and Rarity) is
not displayed by PoB, so it is not ported. Not yet ported: the `SkillDPS` list and the
`*CostWarningList` messages.

**KPI tiles in 2.1** count up after a committed change, play the change sweep, and grow a
Sparkline of this session's values (see [components.md](../components.md#kpitile)).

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
| **New build** (from the New build flow) | The base stats of an empty character: for a level 1 Witch, Life 65, Energy shield 0, Mana 67, Spirit 100; Str 7, Dex 7, Int 15; Evasion 7; Fire, Cold and Lightning −50% and Chaos 0%, each below cap with the warning icon. Rows without a condition are hidden at zero, as in `displayStats.ts` today, so Armour and the Energy shield group do not appear. Nothing marks the build as new here; the build header does that. |
| **Loading** (first calculation) | KPI and row skeletons in final positions. The header says "Calculating…". |
| **Recalculating** | Values stay. The header shows a 2px indeterminate bar after 300ms. Nothing flickers. |
| **Error** (calculation failed or engine restarted) | Last good values at 60% opacity. A Banner at the top says "Showing the last good result. The latest change couldn't be calculated." with the actions **Retry** and **Details** (Diagnostics). |
| **Partial engine support** | A row affected by an `unsupported-mechanic` diagnostic shows the "Partial" Tag (`≈`) after the value. A headline stat the engine doesn't compute at all shows `—` with the caption "Not calculated yet". Other unsupported rows are hidden. The footer says "Some stats aren't calculated yet". A Coverage link to the parity scoreboard follows once that page exists (M7-04). |
| **Limited import support** (M1) | An info Tag "Limited support" in the sidebar header. It is a button that opens a Popover repeating the Import notice and showing the count of `unparsed-mod` diagnostics, with a link to Diagnostics. |
| **Warnings** (`warnFunc`) | They are collected into the Issues banner ("2 issues"). It expands in place to a list of messages, each linking to its source. The affected row is in the warning state. |
| **Empty group** (no rows pass `condFunc`) | The group header is hidden |
| **Assets missing** | No change; the sidebar uses no game art |

## Copy

- Header: "Stats" (sentence case, `title-small`). Menu items: "Compact rows", "Collapse all groups", "Expand all groups".
- Group headers: "Offence", "Attributes", "Hit pool", "Accuracy", "Nightguard", "Spirit",
  "Life and mana", "Energy shield", "Rage", "Recovery", "Defences", "Resistances", "Other".
- Row labels: PoB's labels verbatim (for example "Total Life", "Unreserved Mana", "Fire Resistance"),
  so the numbers can be checked against PoB side by side.
- Issues banner: "1 issue" / "{n} issues".
- Footer: "Calculated in {ms} ms". The partial note is "Some stats aren't calculated yet".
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
