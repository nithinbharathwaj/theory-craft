# Screen: Calcs (breakdowns)

Route `/b/:id/calcs?stat=<key>`. The "why is this number what it is" screen. It ships as the M4-06
breakdown-lite: the engine's `explain(key)` gives ModDB `tabulate` results with sources. Per ADR-0004 §7,
we render our own structured breakdowns, never PoB's display strings.

## Purpose

- **User:** a player (or contributor) checking a number, often because it disagrees with PoB or the game.
- **Question it answers:** "Where does this stat come from, and which sources matter most?"
- **Leads to:** finding the item, node, gem or config option to change, and jumping to it.

## Hierarchy

1. **The answer:** the stat's final value and its formula on one line.
2. **The evidence:** the sources grouped by how they apply (base, increased, more, override), largest
   first.
3. **The detail:** each source's tags and conditions, and anything not counted.

## Layout

### Wide

```
┌ sidebar ┬──────────────────────────────────────────────────────────────────────────────┐
│         │ CALCULATIONS (display-title)                    Mode [In combat ▾] (M5)      │
│         ├──────────────────────┬───────────────────────────────────────────────────────┤
│         │ [⌕ Find a stat     ] │ TOTAL LIFE                                    4,812   │ kpi
│         │ ATTRIBUTES           │ (  260 base  + 1,000 flat ) × (1 + 182% inc) × 1.15   │ formula strip
│         │  Strength            │   more  = 4,812                                       │
│         │ LIFE AND MANA        │ ──────────────────────────────────────────────────────│
│         │ ▸Total Life    4,812 │ FLAT  +1,000                       [Tree][Items][Gems]│ source filter chips
│         │  Total Mana    1,204 │  +80  Ruby Ring · Ring 1           ■■■■■■            │ BreakdownTable
│         │ …                    │  +60  Heart of the Warrior · Tree  ■■■■              │
│         │                      │ INCREASED  +182%                                      │
│         │  stat index 280px    │  +30% Constitution · Tree          ■■■■■■            │
│         │                      │ MORE  ×1.15                                           │
│         │                      │  ×1.15 Vitality · Gem              ■■■■■■            │
│         │                      │ NOT COUNTED (2)  ⚠                                    │
│         │                      │  "…" Doom Spiral · Not supported                     │
└─────────┴──────────────────────┴───────────────────────────────────────────────────────┘
```

- **Stat index** (left, 280px): a search Input, then the stats grouped as in the sidebar. Each entry is
  a link showing its value. The selected entry has `surface.selected` and a gold left rule.
- **Breakdown panel** (right, flexible, at most 800px of readable width):
  1. **Header:** the stat label in `display-panel` and the value in `kpi` type, right-aligned.
  2. **Formula strip:** one line of tokens, each a small box showing a number and its role ("base",
     "flat", "inc", "more"), in `value` type. The operators (×, +, =) are in `text.muted`. It wraps at
     operators. It is not a chart; it is the equation PoB users know.
  3. **Source filter chips:** Tree, Items, Skills, Config and Base (multi-select). The counts are on the
     chips.
  4. **BreakdownTable** sections in a fixed order: Base, Flat, Increased and reduced, More and less,
     Override, Not counted. Each section header is an `overline` with the section total. The rows:

| Column | Content | Format |
|---|---|---|
| Value | Signed contribution: `+80`, `+30%`, `−10%`, `×1.15` | `value`, tabular, right-aligned, 72px |
| Source | Source name as a link, then the kind in `caption`: "Ruby Ring · Ring 1", "Constitution · Tree", "Vitality · Gem", "Enemy is Shocked · Config" | `dense`; rarity colour for item names |
| Tags | Conditions or tags as small Tags ("While on full life", "Attack") | `caption` |
| Share | ContributionBar of the absolute value within its section | 80px, one hue, `aria-hidden` |

- Sorted by absolute value, descending. Sections with more than 12 rows show the top 12 and a "Show all
  {n}" button.
- **Why ranked bars in one hue:** the job is comparing magnitudes within a section, and the source
  names are already in the rows. A pie or a coloured stack would add colour without adding meaning
  (see the [dataviz rules in tokens.md](../tokens.md#tree-and-chart)).

### Medium

The stat index collapses into a Combobox ("Stat: Total Life ▾") above the panel. The panel takes the full
width.

### Narrow

As medium. The table drops the Share column, and Tags move to a second line under the source.

## Data

| Element | Source |
|---|---|
| Stat list and values | `CalcResult.output`, the same row definitions as the sidebar |
| Breakdown | `Engine.explain(key)` → `{ value, base[], flat[], inc[], more[], override[], notCounted[] }`; each entry is `{ value, source: { kind, id, name, slot? }, tags[] }` |
| Source links | `kind` routes: `tree` → `/tree` and fly to the node; `item` → `/items` with it selected; `gem` → `/skills` focused; `config` → `/config#option` |

## States

| State | What shows |
|---|---|
| **No stat selected** | The panel shows an EmptyState: "Choose a stat to see where it comes from." It defaults to `?stat=Life` when arriving from the tab. |
| **Loading** | The header value stays, and the tables show skeletons. `explain` is called per selection and cached until the next recalculation. |
| **Empty breakdown** (the stat has no sources) | "Nothing modifies this stat; it's the base value." |
| **Error** | Banner: "Couldn't break this stat down. The value in the sidebar is still correct." Actions: **Retry**, **Copy details**. |
| **Partial engine support** | The **Not counted** section lists unparsed or unsupported mods that would plausibly affect this stat, each with the "Not supported" Tag and a link to its diagnostic. The header value shows the "Partial" Tag. If the engine cannot explain the stat at all: "A breakdown for this stat isn't available yet." |
| **Stat not calculated** | The index entry shows `—`. Selecting it shows "This stat isn't calculated yet." with a link to Coverage. |
| **Assets missing** | No change (no game art here). |

## Copy

- Title: "Calculations". Index search placeholder: "Find a stat".
- Section headers: "Base", "Flat", "Increased and reduced", "More and less", "Override", "Not counted".
- Formula roles: "base", "flat", "inc", "more", "override".
- Source kinds: "Tree", "Item", "Gem", "Config", "Base", "Enemy".
- "Show all {n}", "Copy breakdown" (copies a plain-text table with sources, for bug reports).

## Keyboard

| Keys | Action |
|---|---|
| `Tab` | Index search → index list (one stop, `↑`/`↓` roving) → panel: filter chips → table rows |
| `↑` `↓` in the index | Move the selection; the panel updates after 150ms of no movement |
| `Enter` on a source link | Jump to the source |
| `Ctrl C` with a row focused | Copy that row as text |

Tables are real `<table>` elements with `<th scope="col">` and a `<caption>` per section
("Increased and reduced, total +182%"), so screen readers can navigate them.

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `calcs-life` | 1440×900 | Reference fixture, Total Life (fallback) |
| `calcs-resist` | 1440×900 | Fire Resistance with over-cap and an override |
| `calcs-filtered` | 1440×900 | Items-only filter |
| `calcs-partial` | 1440×900 | Fixture with an unparsed life mod → Not counted section |
| `calcs-error` | 1440×900 | `explain` stubbed to fail |
| `calcs-medium` | 1024×768 | Combobox index |
| `calcs-narrow` | 390×844 | Stacked rows |

E2E (M4-06): for 3 keys, the rendered section totals equal the `explain` output, and the source links
navigate correctly.
