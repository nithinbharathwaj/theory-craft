# Components

These components are the building blocks for every screen. They live in
`apps/web/src/ui/` and use [tokens](tokens.md) only. If a screen needs something not listed here, add it
to this file first.

**Conventions**

- Token names omit the `color.` prefix. For example, `surface.raised` means `--tc-color-surface-raised`.
- "Asset mode" means the game-art package is loaded; "fallback" means it is not. A component that
  changes between the two says so. Everything else looks identical in both modes.
- Icons come from [Lucide](https://lucide.dev) (ISC licence) in `currentColor`: 16px at 1.5px
  stroke, 20 or 24px at 1.75px. They are for UI actions and states (arrows, check, info, paste).
  Game art is never used as a UI icon, and icons never stand for a class or ascendancy: those use
  the game's own art (ArtOptionCard, ClassMedallion).
- **Surfaces and edges** (2.0): a component that sits on the page has a 1px border
  (`border.default` for cards and panels, `border.subtle` for tiles inside them) and at most
  `elevation.1`. Gold is reserved for "active or chosen" states.
- **Focus ring** (all components): a 2px `border.focus` outline with a 2px offset, shown on
  `:focus-visible` only. On chamfered or clipped elements, it is drawn on an inner wrapper.
- **Disabled** (all components): `aria-disabled="true"` (never only the `disabled` attribute on
  things that need a tooltip explaining why), `text.muted`, a dashed `border.subtle` outline where a
  border exists, no hover, and `cursor: not-allowed`.
- **Loading** (all components): a skeleton in the final layout's size (`surface.hover` block,
  `radius.xs` for text lines and the component's own radius for blocks, 1.2s shimmer, static under
  reduced motion). Never use a spinner for content; spinners appear only inside
  buttons and inputs.
- **Hit targets** are at least 24×24px, and at least 44×44px under `(pointer: coarse)`.

---

## 1. Primitives

### Button

| Variant | Fill | Text | Border | Use |
|---|---|---|---|---|
| `primary` | `accent.fill` | `text.onAccent`, 600 | none | One per view: the main action ("Import build") |
| `secondary` | transparent | `text.primary` | `border.control` | Most actions |
| `ghost` | transparent | `text.secondary` | none | Toolbars, low emphasis |
| `danger` | transparent | `status.negative` | `status.negative` | Destructive (delete build) |
| `icon` | transparent | `text.secondary` | none | 32×32, always has `aria-label` and a tooltip |

Sizes are `sm` 28, `md` 36 (default) and `lg` 44px; horizontal padding is 10/14/18px, the label is
`body-strong` (15px in `lg`), icons are 16px with an 8px gap, and the radius is `radius.sm` (6px).
Buttons with a trailing arrow ("Next: Ascendancy →") move the arrow 2px right on hover (not under
reduced motion).

| State | Treatment |
|---|---|
| hover | Primary: `accent.fillHover`. Others: `surface.hover`, text steps up one level. 90ms. |
| focus-visible | Focus ring |
| active | Primary: `accent.fillActive`. Others: `surface.selected`. Content moves 1px down. |
| disabled | Primary becomes an `ink.700` fill with `text.muted`. Others follow the general rule. A tooltip says why ("Paste a build code first"). |
| loading | A 14px spinner replaces the leading icon. The label stays and the width is locked. `aria-busy="true"`. Clicks are ignored. |
| error | Buttons have no error state; errors appear next to the thing that failed. |

### Link

`text.accent`, always underlined (1px, 2px offset). Hover thickens the underline to 2px. External links
carry a 12px "external" icon and `rel="noopener noreferrer"`. In-app navigation uses router links,
never `onClick` on a `div`.

### Input (text, search, number)

- 36px tall (`lg`: 44px, 16px text, used in the New build flow). `surface.sunken` interior, 1px
  `border.control`, `radius.sm`, 12px padding. Text is `body`; placeholder is `text.muted`. The
  label sits above in `body-strong` with an 8px gap; a hint sits below in `dense` `text.muted`.
- Search inputs have a leading search icon and a trailing clear button (shown when there is text) plus
  a `Kbd` hint (`/` or `Ctrl K`).
- Number inputs have a stepper (−/+ icon buttons), accept the arrow keys (Shift ×10), and right-align
  tabular figures.

| State | Treatment |
|---|---|
| hover | `border.controlHover` |
| focus-visible | Focus ring plus an `accent.fill` border |
| active (typing) | Same as focus |
| disabled | General rule. The value stays readable. |
| loading | Trailing 14px spinner (async validation, search indexing) |
| error | `status.negative` border. Below it, a 12px message with an alert icon, linked by `aria-describedby`; `aria-invalid="true"`. |
| empty | Placeholder only. Never use the placeholder as the label: labels are always visible or `aria-label`led. |

### Code area (build code / XML paste)

A textarea in `code` type, 160px minimum height, resizable vertically, `surface.sunken`. It accepts
paste, typing, or a dropped `.xml` / `.txt` file. While a file is dragged over it, the area shows a
dashed `border.accent` and the text "Drop to import". The character count sits bottom-right in `caption`.
States are the same as Input. Its error message names the problem (see [screens/import.md](screens/import.md)).

### Select and Combobox

- **Select** is used for short lists (no more than 12 options): a button showing the value and a chevron,
  opening a listbox popover (`surface.overlay`, 1px `border.default`, `radius.md`, `elevation.3`). It follows the ARIA "select-only combobox" pattern.
- **Combobox** is used for long lists (gems, base types, uniques): an input with a filtered listbox.
  It highlights matched characters with weight 600, not colour alone. It shows at most 8 visible rows
  and is virtualised beyond 200 options.
- Options may lead with an icon (a gem icon in asset mode, a glyph in fallback) and end with muted meta
  (for example, "Lv 20").
- States are as for Input. **Empty results:** "No matches. Check the spelling or clear the filter."

### Checkbox and Switch

- **Checkbox:** a 16px box with a `border.control` outline. Checked state fills it with
  `border.accent` and shows an `ink.950` check glyph. Mixed state shows a dash.
- **Switch:** 32×18px, for settings that apply immediately (asset mode, reduce motion). The label
  always sits on the right, and the state also changes the knob position, not just the colour.
- States follow the general rules. The clickable area includes the label.

### Slider

Used for config values with a range (for example, enemy level). A 4px track in `chart.meterTrack`,
fill in `chart.meterFill`, 16px thumb in `gold.100` with a `surface.canvas` 2px ring. It always pairs
with a Number input showing the exact value. Arrow keys step by 1; PageUp and PageDown step by 10.

### Chip and Tag

- **Chip** (interactive: filters, toggles, quick picks): 28px (44px hit area on coarse pointers), pill
  radius, 1px `border.default`, `body-strong` at 13px in `text.secondary`, 12px padding. Selected
  chips use the `accent.subtle` fill, a 1px `border.accent`, `text.accent` and a leading check icon.
- **Identity chips** in the build header are the same shape without interaction: `text.secondary`,
  no hover.
- **Tag** (static labels such as "Not supported", "Corrupted", "Partial"): 20px, `radius.xs`, 12px 600
  text, status or mod colour on the matching `…Bg`, and always an icon or a word.

### Badge

A count bubble (16px, pill, 12px 600 tabular) on icon buttons such as diagnostics. Its colour follows the
worst severity it counts: `status.negative` on `negativeBg`, else `warning`. Its accessible name is
included in the button label ("Diagnostics, 3 warnings").

### Kbd

Shows a keyboard shortcut: `code` type at 12px, 1px `border.default`, `radius.xs`, 0/4px padding,
`text.secondary`. Shortcuts render per platform (`Ctrl` or `⌘`).

### Tooltip

- `surface.overlay`, 1px `border.default`, `elevation.3`, `radius.sm`, 8/12px padding, 320px max
  width, `dense` type.
- It opens after 300ms on hover and immediately on keyboard focus, and closes on Esc, blur or pointer
  leave (with 100ms of grace). The trigger has `aria-describedby`.
- Tooltips are never interactive and never hold the only copy of important information. Use a Popover for
  anything clickable.
- Enter: opacity plus a 4px slide from the trigger side, `duration.base`. Under reduced motion it fades only.

### Popover and Menu

Click-triggered, `surface.overlay`, 1px `border.default`, `radius.md`, `elevation.3`, 4px inner
padding; items are 32px rows with `radius.sm` hover wells. Menus use `role="menu"` with arrow-key roving,
typeahead, Esc to close and focus returned to the trigger. Destructive items sit last, after a
divider, in `status.negative` with an icon.

### Dialog

- Centred, 560px default width (or 720px), `surface.overlay`, 1px `border.default`, `elevation.4`,
  `radius.lg`, 24px padding.
- The title is `title-small`; the footer is right-aligned with the primary action last.
- `role="dialog"`, `aria-modal`. Focus is trapped and goes first to the first field, or to the least
  destructive button. Esc closes it unless there is unsaved input (then it asks first). Focus returns
  to the trigger.
- The backdrop is `rgba(0,0,0,0.6)`; the backdrop blur is skipped under reduced transparency.
- Below `md`, dialogs become full-height sheets.

### Drawer and Sheet

- **Drawer:** slides from the left (stats sidebar on medium widths) or right (detail panes), at
  `zIndex.drawer`, taking 200ms with `easing.enter`. Swipe-to-close only applies to sheets.
- **Sheet** (narrow widths): a bottom sheet with a 4px grab handle and three detents, peek (88px),
  half and full. It supports drag, plus "Expand" and "Collapse" buttons for keyboard users.

### Tabs

Two kinds:

1. **Route tabs** (Tree, Skills, Items, Calcs, Config) are links in a `<nav>`, with `aria-current="page"`
   on the active one. The label is `body-strong` in `text.secondary`; the active label is in
   `text.primary` with a 2px `border.accent` indicator (rounded ends) under it. The indicator slides between tabs over 200ms (it jumps
   under reduced motion). Each tab shows its keyboard shortcut in its tooltip.
2. **Panel tabs** switch views inside a panel. They follow the `role="tablist"` pattern with roving
   focus: arrow keys move, Home and End jump, and activation is automatic. The look is the same at 13px.

| State | Treatment |
|---|---|
| hover | `text.primary` and a 2px `border.default` underline |
| focus-visible | Focus ring around the label |
| active (pressed) | `surface.selected` well behind the label |
| disabled | General rule. Used for "Skills (coming soon)" before a screen ships, with a tooltip. |
| loading | A route tab whose screen is loading shows the indicator at 50% opacity. |
| error | A route tab whose data has error diagnostics shows a 6px `status.negative` dot plus visually hidden text ("has errors"). |

### Panel

The default container. It has `surface.raised`, a 1px `border.default`, `elevation.1` and
`radius.md`; the body has 20px padding (16px on narrow widths).

- **Header:** 52px tall with 20px side padding: a `title-panel` title in `text.primary`, optional
  `caption` meta or a count Badge on the right, and actions on the right. There is no divider under
  the header by default; add a 1px `border.subtle` only when the body scrolls under it.
- **Variants:**
  - `collapsible`: the header becomes a disclosure button with a chevron and `aria-expanded`;
  - `flush`: no padding, for tables;
  - `inset`: `surface.sunken`, 1px `border.subtle`, `radius.sm`, for wells inside a panel.
- **Empty:** an EmptyState in the body.
- **Error:** a Banner at the top of the body; the last good content stays below it, dimmed to 60%,
  with the caption "Showing last good result".
- **Loading:** body skeletons. The header stays live.
- 1.x's chamfered header corner and gold hairline are gone; the chamfer is kept for item cards only.

### Banner

An inline message across the top of a panel or screen: the status `…Bg` fill, `radius.md`, 12/16px
padding, a 20px icon in the status colour, a title in `body-strong`, a body in `dense`
`text.secondary`, and up to two actions (ghost buttons, `sm`). No stripe and no border: the fill,
the icon and the title carry the status.

- Info and warning banners are `role="status"`; error banners are `role="alert"` only when they appear
  because of a user action.
- A banner may be dismissible, but if it is, the information is still reachable from Diagnostics.

### Toast

Short confirmation of something that already happened.

- 360px, `surface.overlay`, 1px `border.default`, `radius.md`, `elevation.3`, a 20px status icon,
  one-line title, optional body,
  an optional single action ("Undo", "View"), and a close button.
- Position: bottom-right on wide and medium widths; on narrow widths, top centre under the top bar
  (clear of the bottom nav).
- At most 3 are stacked; older ones collapse.
- Success and info toasts dismiss after 5s. The timer pauses on hover and focus. Warning and error
  toasts persist.
- Live region: `role="status"` (polite). Error toasts use `role="alert"`.
- Toasts are never the only place an error is reported: the error also goes to Diagnostics.
- Enter: an 8px slide plus fade, over 200ms. Under reduced motion it fades only.

### EmptyState

A 48px emblem tile (`surface.sunken`, 1px `border.subtle`, `radius.lg`) holding a 24px line icon in
`text.muted` (or the status colour when the empty state is good news, such as "No problems found"),
a title in `title-small`, at most two lines of `text.secondary` body, and one primary or secondary
action. It always says what to do next. Inside a panel it is laid out in a row (tile left, text
right) in an `inset` well; on its own it is centred.

### Skeleton

Blocks matching the final layout. Text lines are 60–90% of the column width, and values are 48px
blocks right-aligned. The container has `aria-busy="true"` with a visually hidden "Loading …" label.

---

## 2. Stats

### StatRow

The sidebar and the calcs summaries are built from this row.

```
| • Total Life                   4,812   ▲ +214 |
  mark  label (text.secondary)   value     extra gutter
  6px   dense                    tabular   48px: delta chip or over-cap
```

- The grid is `mark+label minmax(0, 1fr) | value auto | extra 48px`, 28px tall (24px in compact
  density), with 8px horizontal padding and `radius.sm` on the hover well. The extra gutter is
  always reserved, so a chip appearing never shifts the value, and every value in the sidebar ends
  on the same vertical line.
- **Stat mark:** a 6×6px square with `radius.xs` in the stat's `stat.*` colour, 8px before the
  label, `aria-hidden`. Rows whose stat has no `stat.*` token get no mark and keep the same indent.
- **Label:** `dense` in `text.secondary`. Long labels ellipsise, with the full text in a tooltip.
- **Value:** `value` type in `text.primary`, right-aligned and tabular. It is formatted as described
  in [screens/stats-sidebar.md](screens/stats-sidebar.md#formatting).
- **Extra:** the over-cap figure `(+12%)` in `caption` `text.muted`, left-aligned in the gutter.
  During a preview the DeltaChip replaces it, and the over-cap figure moves into the tooltip.
- **Interaction:** the whole row is a button that opens the breakdown for that stat in Calcs. On wide
  layouts it shows a chevron on hover. Its accessible name is "Total Life, 4,812. Open breakdown".

| State | Treatment |
|---|---|
| default | As above |
| hover | `surface.hover`; a chevron appears in the delta gutter when no delta is shown |
| focus-visible | Inset focus ring (2px, inside the row) |
| active | `surface.selected` |
| preview | A **DeltaChip** enters the gutter. The value does not change. |
| changed | After a committed change, the value counts up from old to new (`duration.slow`, `easing.standard`), and a 1px `gold.300` underline sweeps left to right under the row and fades. Under reduced motion the value swaps and there is no sweep. |
| warning | The value is in `status.warning`, preceded by a 14px alert icon. A tooltip gives the message (for example, "You do not meet the Strength requirement of Hrimnor's Hymn"). It is also listed in Diagnostics. |
| approximate | The value is followed by a `≈` Tag ("Partial") linking to the diagnostic that explains which mechanic is missing. Screen readers hear "approximately". |
| unsupported | The value shows `—` in `text.muted`; the tooltip says "Not calculated yet". The row is hidden unless it is a headline stat (see the sidebar spec). |
| loading | A 48px value skeleton; the label stays. |
| error | The calculation failed: the last good value stays at 60% opacity; the group header carries the "Showing last good result" caption. |
| empty | The row is not rendered (the condition is false). |
| disabled | Not used. |

### DeltaChip

Shows the change a hovered node, item or gem would make.

- A pill 20px tall with 6px padding, in 12px 600 tabular type. The content is an arrow, then the signed
  absolute change, then (for `compPercent` stats) the percentage in parentheses at weight 400:
  `▲ +214 (+4.6%)`.
- **Direction and quality are separate.** The arrow shows which way the value moves (▲ up, ▼ down). The
  colour shows whether that is good: `status.positive` on `positiveBg`, or `status.negative` on
  `negativeBg`. `lowerIsBetter` stats (costs, cast times) invert the colour, so a lower mana cost is
  `▼ −3` in green.
- No chip is shown for a zero change. Changes that round to zero at the stat's format are also
  suppressed.
- **Screen readers:** "Total Life increases by 214, 4.6 percent, better". The sidebar announces a
  summary, not every chip (see the stats sidebar spec).
- **Motion:**
  - Enter: opacity 0→1 and translateY 4px→0 over `duration.base` with `easing.emphasized`, staggered
    12ms per row, capped at 8 rows.
  - Exit: fade over 90ms.
  - Value change while visible: crossfade over 90ms.
  - Reduced motion: an opacity fade of 90ms or less, with no movement and no stagger.

### KpiTile

A headline number at the top of the sidebar.

- A `label` (12/16, 600) in `text.secondary`, preceded by an 8×8px stat mark (`radius.xs`, the
  stat's `stat.*` colour, `aria-hidden`); the value in `kpi` type (28/32, 600, −0.02em) in
  `text.primary`; an optional secondary line in `caption` `text.muted` (for example, "Unreserved
  3,950"). A DeltaChip sits under the value during preview.
- Tiles sit in a 2-column grid with 8px gaps. Each tile is `surface.sunken` with a 1px
  `border.subtle`, `radius.sm` and 12px padding.
- Values of 100,000 or more use compact form (`1.24M`), with the exact value in the tooltip and the
  accessible name.
- States are as for StatRow. When unsupported, the value is `—` with the caption "Not calculated yet".

### ResistanceMeter (meter list)

One row per resistance. This is the one place the app shows a ratio against a limit.

```
| • Fire Resistance                    75%   (+12%) |
| [■■■■■■■■■■■■■■■■■■■■■■■■■■■■■■■■■■|····]          |
| • Cold Resistance                  ⚠ 61%          |
| [■■■■■■■■■■■■■■■■■■■■■■■■    ·    |····]          |
```

- **Layout:** two lines, 44px in total (6px padding, 6px between lines). Line 1 is a StatRow (mark,
  label, value, extra gutter). Line 2 is the bar across the full row width minus the extra gutter, so
  its right end lines up with the values. A full-width bar is easier to read than a 64px inline one,
  and it leaves the PoB labels room at every sidebar width.
- **Bar:**
  - a 6px `chart.meterTrack` track with `radius.xs`;
  - the fill in `chart.meterFill`, anchored left, with a 4px rounded data end on the right only;
  - the domain is 0 to 90%;
  - the cap marker is a 2px `chart.capMarker` line at the current maximum resistance, extending 3px
    above and below the track, with a 1px `chart.capGap` either side where it crosses the fill.
- **One hue for all four rows.** The element is named on the label, so colour adds nothing to the bar.
- **Below cap:** an alert icon before the value, and the tooltip "12% below the 75% cap".
  **Negative:** an empty bar, the value in `status.warning` with an icon, and the tooltip "Below 0%".
  **Over cap:** a full bar to the marker, and the over-cap value shown as text.
- **Accessibility:** `role="meter"` with `aria-valuemin`, `aria-valuemax` and `aria-valuenow`, and
  `aria-valuetext` ("75%, capped, 12% over cap"). The row is also a StatRow button, so the meter sits
  inside the button's accessible description, not as a separate tab stop.
- **Changed state:** the fill tweens over `duration.slow`; under reduced motion it jumps.

### ContributionBar

An inline magnitude bar in breakdown tables. It is 80px wide and 6px tall, with a `chart.meterTrack`
track and a `chart.barFill` fill anchored left with a 4px rounded right end. It is scaled to the largest
row in its table. The bar is decorative: the row's number carries the value, so it is `aria-hidden`.

---

## 3. Game objects

### ItemCard

Shows one item, in the game's tooltip order, and frames it by rarity.

**Variants**

- `full`: the detail pane, tooltips and paste preview. 360px wide (320px minimum).
- `compact`: slot tiles and lists. A 48px row with the icon, the name in the rarity colour, the base
  type in `caption`, and Tags.
- `compare`: two full cards side by side, the candidate on the left, plus a delta section.

**Anatomy (full)**

1. **Header**, centred:
   - the name in `name-lg`, in the `rarity.*` colour;
   - for rare and unique items, a second line with the base type;
   - a `label` above the name with the rarity as a word ("Rare", "Unique", "Magic", "Normal").
   - In **asset mode** the header background is the game's three-slice header art for that rarity
     (`itemsheader{white,magic,rare,unique,gem}{left,middle,right}`).
   - In **fallback** it is a vertical gradient from the rarity colour at 16% over `surface.overlay`,
     with a 1px top border in the rarity colour and chamfered top corners.
2. **Sections**, divided by a 1px separator:
   - In asset mode the separator is the game's rarity separator art (`itemsseparator{…}`); in fallback
     it is `effect.hairlineGold`, or a bronze gradient for uniques.
   - The sections, in order:
     1. properties: label in `text.secondary`, value in `text.primary`, values changed by quality or
        mods in `mod.explicit`;
     2. requirements: "Requires: Level 65, 98 Dex";
     3. enchant and rune lines (`mod.enchant`, `mod.rune`);
     4. implicits (`mod.implicit`);
     5. explicits (`mod.explicit`, `mod.fractured`, `mod.desecrated`);
     6. "Corrupted" (`mod.corrupted`);
     7. flavour (`flavour` type, `mod.flavour`).
3. **Unsupported mods** show in `mod.unsupported` with a trailing "Not supported" Tag. They link to the
   diagnostic and are never hidden.
4. **Footer** (compare and tooltip only): the DeltaChip list "If equipped" (top 6 changes, then
   "+N more").

**Frame:** `surface.overlay`, `elevation.3`, chamfered top-left and bottom-right corners, and a 1px
outline in the rarity colour at 40% opacity (decorative; the rarity word carries the meaning).

| State | Treatment |
|---|---|
| default | As above |
| hover (compact) | `surface.hover` and `border.strong` |
| focus-visible | Focus ring on the inner wrapper |
| active / selected | A 2px `border.accent` outline and `surface.selected` (compact) |
| disabled | Item is in an inactive item set: 70% opacity and the Tag "Not equipped" |
| loading | Header and 6 line skeletons |
| error | The item could not be parsed: the header reads "Unreadable item" in `status.warning`, followed by the raw text in `code` and a "Report this item" link to Diagnostics |
| empty (slot) | A dashed `border.default` tile with the slot silhouette (asset: the game's `icon_<slot>.png`; fallback: a Lucide-style outline glyph) and the text "Empty". Clicking it opens the item picker. |

**Item art.** The PoB export contains slot silhouettes but **no item artwork**, so cards show the slot
silhouette (asset mode) or our glyph (fallback) in a 48px well. No item art is invented or scraped.

### GemChip

Shows one gem inside a socket group.

```
[◆] Lightning Arrow        20/20   ★
icon name (rarity.gem)     lv/q    main skill
```

- 32px tall, `radius.sm`, `surface.sunken`, 1px `border.default`.
- **Icon:** 24px. In asset mode it is the gem icon from the `gem-icons` atlas. In fallback it is a
  hexagon glyph tinted by the gem's primary attribute (`stat.str`, `stat.dex`, `stat.int`) with the
  gem's first letter in `ink.950`.
- **Name:** `dense`, `rarity.gem`. Support gems are prefixed with a 4px left rule in `border.accent`
  and the hidden text "Support".
- **Level and quality:** `caption`, tabular, `text.secondary`.
- **Main skill:** a gold star icon with the visible label "Main" on wide layouts (icon-only with
  `aria-label` on narrow ones).

| State | Treatment |
|---|---|
| hover | `surface.hover`; tooltip with the gem card |
| focus-visible | Focus ring |
| active / selected | `accent.subtle` fill, `border.accent` and `effect.glowGold` |
| disabled (gem off) | Name in `text.muted`, struck through, and an "Off" Tag. The chip stays focusable so it can be switched back on. |
| loading | A 32px skeleton |
| error | Unknown gem: a warning icon, the name in `status.warning`, and the tooltip "This gem isn't in the game data for this patch" |
| empty | An "Add gem" ghost chip with a plus icon |

### NodeTooltip (passive tree)

- **Header:**
  - In asset mode, the game's passive header art for the node kind (normal, notable, keystone,
    jewel, ascendancy).
  - In fallback, a `label` naming the kind over a 16%-tint band: small passives use `ink.600`,
    notables `gold.400`, keystones `bronze.300`, jewel sockets `rarity.gem`, ascendancy nodes
    `bronze.300`.
  - The kind is always written as a word ("Notable passive").
  - The node name is in `name`, `text.primary`.
- **Body:**
  1. stat lines in `mod.explicit`, `dense`;
  2. reminder text in `caption`, `text.muted`;
  3. keystone flavour in `flavour` type.
- **Path:** "Allocating takes 3 points (2 on the way)" or "Removing frees 5 points".
- **Deltas:** up to 5 StatRow-style lines with DeltaChips, sorted by absolute percentage change, then
  "+N more in the sidebar". During the engine call, 3 skeleton rows are shown. If the call fails:
  "Couldn't preview this change".
- **Footer hints** (in `caption`):
  - "Click to allocate · Shift-click to allocate without the path" (only when that is supported);
  - "Right-click: options";
  - on touch: "Tap again to allocate".
- **Placement:** the tooltip follows the pointer at a 16px offset and flips at viewport edges. When a
  node has keyboard focus, it is anchored beside the node instead. It is pinned while the keyboard
  cursor stays on the node.

### DiagnosticsList

The single place that explains what the engine could not do.

**Diagnostic kinds:**

| Code | Severity | Example message |
|---|---|---|
| `engine-panic` | error | "The calculation engine crashed and was restarted. Your build is safe; results may be missing." |
| `engine-timeout` | error | "The calculation took longer than 10 seconds and was stopped." |
| `tree-version` | error | "This build uses passive tree 0_4. Only 0_5 is supported." |
| `unsupported-mechanic` | warning | "Triggered skills are not calculated yet. DPS ignores Cast on Critical." |
| `unparsed-mod` | warning | "1 modifier on Doom Spiral isn't understood and was ignored: ‘…’" |
| `unknown-item` / `unknown-gem` | warning | "‘Lightning Arow’ isn't a known gem." |
| `requirement` | warning | "You do not meet the Strength requirement of Hrimnor's Hymn." |
| `assets-missing` | info | "Game art isn't available, so simplified graphics are shown." |

**Anatomy:**

- **Header:** a severity summary of chips ("2 errors", "5 warnings", "1 note"), each acting as a filter,
  plus a source filter Select (All sources, Tree, Items, Skills, Config, Engine).
- **Groups** by severity, each with a heading.
- **Each row:**
  - a severity icon with a visually hidden word;
  - the message in `body`;
  - the source as a link ("Item · Doom Spiral, Ruby Ring"), which navigates to the item, node or gem
    and focuses it;
  - the code in `code`, `text.muted`;
  - an icon button "Copy details", which copies the message, code, source and build hash as plain text
    for bug reports.

| State | Treatment |
|---|---|
| empty | Check icon. Title: "No problems found". Body: "Every modifier and mechanic in this build is calculated." |
| loading | 3 row skeletons |
| error | Banner: "Couldn't load diagnostics. Recalculate to try again." Action: **Recalculate**. |
| partial engine support | `unsupported-mechanic` rows also list the affected stats as Tags ("Hit DPS", "Total DPS") |
| hover / focus / active | Row: `surface.hover` / focus ring / `surface.selected` |

**Accessibility:** a `<section>` with `h2` "Diagnostics" and an `h3` per group; rows are list items. When
the counts change after a recalculation, a polite live region says "Diagnostics: 2 errors, 5 warnings".
The list is virtualised beyond 200 rows.

### CommandPalette

Opened with `Ctrl K` / `⌘ K`, or from the top bar. It searches everything and runs commands.

- A dialog 640px wide, 15vh from the top (a full-screen sheet on narrow widths), on `surface.overlay`
  with a 1px `border.default`, `elevation.4` and `radius.lg`.
- **Input:** 48px tall, 16px text, no border, with a leading search icon and the placeholder "Search
  nodes, items, gems, stats or commands".
- **Results** are grouped under `label` headings in this order: Commands, Go to, Passive nodes, Items,
  Gems, Stats. There are at most 6 per group until you type 2 or more characters; then all matches are
  ranked.
- **Each row:** a 16px icon (a node glyph or gem icon, per mode), the label with matched characters in
  600 weight, muted context on the right ("Notable · 3 points", "Ring 1", "Open breakdown"), and the
  shortcut as a Kbd.
- **Running a result:**
  - a node flies the tree to the node and opens its tooltip;
  - an item opens Items with that item selected;
  - a stat opens its Calcs breakdown;
  - a command runs it.
- **Footer:** "↑ ↓ to move · Enter to open · Esc to close", in `caption`.

**Built-in commands:**

- New build
- Import build
- Export build code
- Copy build code
- Open build library
- Go to Tree / Skills / Items / Calcs / Config
- Fit tree to screen
- Toggle game art
- Toggle reduced motion
- Show diagnostics
- About theory-craft

| State | Treatment |
|---|---|
| empty query | Recent items (up to 5) and the command list |
| no results | "No matches for “{query}”. Try a node name, an item name, or a command." |
| loading | While the search index is building: "Indexing the passive tree…" with an inline spinner. Commands still work. |
| error | "Search is unavailable right now. Commands still work." Only commands are listed. |
| hover / focus | The active option has `surface.hover`, `radius.sm` and a 2px `border.accent` left rule. Focus stays in the input (`aria-activedescendant`). |

**Accessibility:** the WAI-ARIA combobox pattern. The input has `role="combobox"`, `aria-expanded`,
`aria-controls` and `aria-activedescendant`. Results are a `role="listbox"` with `role="group"`
sections labelled by their headings. Tab is trapped inside the dialog. On close, focus returns to where it was.

### BuildIdentity

Sits in the top bar, after a 1px `border.subtle` divider: the build name in `body-strong`, then
"Witch · Infernalist · Level 1" in `text.muted`. The name is an editable inline field from M4; the
class, ascendancy and level become Chips that open their pickers in the editing milestones. In M1
they are read-only text. Name edits commit on Enter or blur and revert on Esc.

---

## 4. Flows

### ChoiceCard

A large link card that starts a path: the two cards on the Start page.

```
┌──────────────────────────────────┐
│ [medallion stack 56] / [tile 48] │
│ New build                        │  title-panel at 22/28
│ Choose a class and an …          │  lead at 15px, text.secondary
│                                  │
│ Class · Ascendancy · Details  [Start a new build →] │  caption · presentational button (lg)
└──────────────────────────────────┘
```

- `surface.raised`, 1px `border.default`, `radius.lg`, `elevation.1`, 24px padding (20px narrow),
  min-height 236px (none on narrow widths). Rows: a 56px top row, 12px, title, 12px, body (grows),
  action row.
- **Top row:** on New build, the ClassMedallion stack: the 8 class medallions at `size.emblem.stack`
  (56px), in the class step's order, each overlapping the previous by 10px with a 2px
  `surface.raised` ring (5 on narrow widths). It is decorative (`aria-hidden`). In fallback mode it
  is one 48px tile with the `plus` icon. On Import, a 48px tile with `clipboard-paste` (an action,
  so an icon).
- The whole card is one `<a>`. The button-shaped element is a `<span aria-hidden="true">` styled as
  a Button (`primary` on the New build card, `secondary` on Import), so the card has one tab stop.

| State | Treatment |
|---|---|
| default | As above |
| hover | `border.strong`, `elevation.2`, rises 1px; the arrow moves 2px right |
| focus-visible | Focus ring around the card (`radius.lg` + 2px) |
| active | Back to 0px rise; `surface.hover` fill |
| disabled, loading, error, empty | Not used: the cards are static links |

### OptionCard

A radio button drawn as a card. Class and ascendancy choices use its **art variant**
(ArtOptionCard); the plain card variant is for choices without game art.

```
art variant (grid; 2 columns on narrow)   plain card variant
┌──────────────────────┐                   ┌──────────────────────┐
│                  (○) │ indicator         │                    ○ │
│      class art       │ <img>, cover      │ Title                │
│                      │                   │ Caption              │
│▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│ scrim             └──────────────────────┘
│ Witch                │ name
│ Intelligence         │ body-strong (hidden on narrow)
│ Str 7 · Dex 7 · Int 15│ dense
└──────────────────────┘
```

- **Markup (both):** a `<label>` containing a visually hidden native `<input type="radio">`, the
  art or tile (`aria-hidden`; images have `alt=""`), the text, and the radio indicator
  (`aria-hidden`). Cards sit in a `<fieldset>`. The label's text is the accessible name; the art
  adds nothing a screen reader needs.

**Art variant (ArtOptionCard)**

- **Box:** `aspect-ratio: size.artCard.aspect` (5 / 6), `radius.md`, `overflow: hidden`,
  `isolation: isolate`, 1px `border.default`, `elevation.1`, background `surface.sunken`.
- **Art:** an `<img>` filling the box (`object-fit: cover`), loaded as in
  [class-art.md](class-art.md#how-the-app-loads-it).
- **Text block:** absolutely placed at the bottom, 16px side padding (12px narrow), 14px bottom
  padding (10px narrow), and `size.artCard.fadePx` (48px) of top padding. Its background is
  `effect.artScrim`, so every text pixel sits on at least 0.84 alpha of `ink.950` however tall the
  block grows (zoom, text spacing, long names). Lines, 2px apart:
  1. the name in `name` (Cinzel 18/24; 16/20 on narrow), `text.primary`;
  2. a `body-strong` line (14/20) in `text.secondary`, hidden on narrow;
  3. a `dense` line (13/18; 12/16 on narrow) in `text.muted`, with highlighted parts in
     `text.primary` at 600.
- **Indicator:** top right, 12px in (8px narrow): a 28px `effect.artIndicator` backdrop with the
  22px indicator centred: unselected a 1.5px `text.primary` ring; selected `accent.fill` with a 14px
  `text.onAccent` check (2.5px stroke).
- **Fallback** (no art, image failed, forced colours): the same box and text block with no image;
  the box shows a faint ember glow on `surface.sunken`, and an 88px monogram medallion sits centred
  in the upper part. No layout change between the modes.
- **"Decide later":** the same box with a dashed 1px `border.default`, transparent fill, no shadow,
  no scrim; centred: the `circle-dashed` icon (32px, `text.accent`), the title in `title-small`
  (sans) and a `dense` caption.

| State | Treatment |
|---|---|
| default | As above |
| hover | `border.strong`, `elevation.2`; the art scales to 1.03 over `duration.base` (none under reduced motion). The text block does not move. |
| focus-visible | Focus ring around the card (2px `border.focus`, 2px offset, `radius.md` + 2px), when the radio has `:focus-visible`. |
| selected | 1px `border.accent` border plus a 1px `border.accent` ring outside it (`box-shadow: 0 0 0 1px`), so the 2px outline sits against the page (7.64:1), not on the art; the indicator is checked; the name turns `text.accent`. Three cues, so colour is never the only one. Nothing else on the page dims. |
| selected + hover | As selected, with `elevation.2` |
| loading (art) | The fallback surface and the text; the art fades in over `duration.fast` when decoded |
| loading (data) | A skeleton with the card's aspect ratio and radius, with two text lines at the bottom |
| invalid (group) | The fieldset's message shows below the grid; cards do not change colour |
| disabled | Not used. A choice that can't be made is not shown. |
| forced colors | Art and scrim hidden; border `CanvasText`; selected: 3px `Highlight` border and the indicator filled with `Highlight` |

**Plain card variant**

- `surface.raised`, 1px `border.default`, `radius.md`, `elevation.1`, 20px padding, min-height
  196px; the text block (4px between lines). Indicator 16px from the top and right, as above but
  without the backdrop. Selected: `surface.selected` fill, the 2px accent outline (1px border plus
  1px inset shadow), the checked indicator and `text.accent` name. Hover: `border.strong`, fill
  `#24221f`, `elevation.2`. Forced colours as above.

### ClassMedallion

A round image of a class or ascendancy: the game's art in asset mode, a monogram in fallback.

- A circle at `size.emblem.*`: `xs` 32 (example links), `sm` 40 (flow footer, BuildIdentity),
  `stack` 56 (Start page), `md` 64 (build overview header), `lg` 96 (details summary). A 1px
  `border.default` ring (`box-shadow`, so the image is not inset). `aria-hidden`; `alt=""`.
- **Asset mode:** the medallion art from [class-art.md](class-art.md) (96px file up to 48px, 192px
  file above), `object-fit: cover`.
- **Fallback:** `surface.raised` with the first letter of the name in Cinzel 600 `text.accent`, at
  45% of the medallion size. The letter is decorative; the name is always written next to it.
- Shows the ascendancy when one is chosen, otherwise the class.
- If its image fails, it shows the monogram; it never shows a broken-image icon.
- The class and ascendancy glyphs and the monogram tiles of version 2.0 are retired:
  `apps/web/src/ui/emblems.ts` is replaced by a lookup of the art manifest.

### Stepper

Shows the steps of a short flow and where you are.

```
(✓) Class ──── (2) Ascendancy ──── (3) Details optional
```

- An `<ol aria-label="Steps">`. Each item is a 28px pill marker, a 10px gap and the label in
  `body-strong`; items are joined by 56px × 1px connectors (16px on narrow widths).
- **Marker states:**
  - completed: `accent.fill` with a 16px `text.onAccent` check; label `text.secondary`; the item is
    a link to that step; the connector after it is `gold.500`;
  - current: a 2px `border.accent` ring, the number in `text.accent`; label `text.primary`;
    `aria-current="step"`;
  - upcoming: a 1px `border.control` ring, the number and label in `text.muted`; not a link.
- An optional step shows the caption "optional" after its label.
- Each item's accessible name is "Step {n} of {total}, {label}, {completed | current | not started}".
- Narrow: all markers, only the current label.
- Forced colors: markers use `CanvasText` rings; current uses a 3px `Highlight` ring; completed
  fills with `Highlight`.

### FlowFooter

The sticky action bar of a stepped flow.

- The last row of the flow's full-height grid (`grid-template-rows: auto 1fr auto`; only the middle
  row scrolls), at `zIndex.sticky`. Height `size.flowFooter` (72px), or 64px plus
  `env(safe-area-inset-bottom)` on narrow widths. `surface.raised`, a 1px `border.subtle` top
  edge, and `elevation.2` cast upwards (`0 -8px 24px rgba(0,0,0,0.36)`).
- Its content is aligned to the flow's column (`size.flowMax`). Left: the summary (a `sm`
  ClassMedallion, the choice so far in `name` at 16/20, a `caption` line). Right: Back (`ghost`,
  `lg`, leading arrow) and the primary action (`primary`, `lg`).
- Step 1 has no Back. Narrow: no summary; Back is a 44×44 icon button with `aria-label="Back"`;
  the primary fills the remaining width.
- `role="group"` with `aria-label="Step actions"`.
