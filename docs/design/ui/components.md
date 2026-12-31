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
- **Surfaces and edges** (2.1): a panel or card on the page is a GlassSurface (see
  [Effects](#5-effects)): `effect.glass.panel` with the 1px `effect.gradient.edge` and the inner
  highlight, at most `elevation.1` at rest. Tiles inside it use `effect.glass.sunken`. Chrome and
  floating layers use the chrome and float glass. With glass off, the 2.0 surfaces and 1px
  borders apply unchanged. Gold (and its ember gradient) is reserved for "active or chosen".
- **Focus ring** (all components): a 2px `border.focus` outline with a 2px offset plus the
  `effect.glow.focus` halo, shown on `:focus-visible` only. On chamfered or clipped elements, it
  is drawn on an inner wrapper. Forced colours: `Highlight`, no halo.
- **Disabled** (all components): `aria-disabled="true"` (never only the `disabled` attribute on
  things that need a tooltip explaining why), `text.muted`, a dashed `border.subtle` outline where a
  border exists, no hover, and `cursor: not-allowed`.
- **Loading** (all components): a skeleton in the final layout's size (`surface.hover` block,
  `radius.xs` for text lines and the component's own radius for blocks, the `effect.gradient.shimmer`
  band sweeping every `duration.shimmer`, static under reduced motion). Never use a spinner for content; spinners appear only inside
  buttons and inputs.
- **Hit targets** are at least 24×24px, and at least 44×44px under `(pointer: coarse)`.

---

## 1. Primitives

### Button

| Variant | Fill | Text | Border | Use |
|---|---|---|---|---|
| `primary` | `effect.gradient.accent` (gold to ember) | `text.onAccent`, 600 | none; a 1px white inner highlight at 35% on the top edge | One per view: the main action ("Import build") |
| `secondary` | transparent | `text.primary` | `border.control` | Most actions |
| `ghost` | transparent | `text.secondary` | none | Toolbars, low emphasis |
| `danger` | transparent | `status.negative` | `status.negative` | Destructive (delete build) |
| `icon` | transparent | `text.secondary` | none | 32×32, always has `aria-label` and a tooltip |

Sizes are `sm` 28, `md` 36 (default) and `lg` 44px; horizontal padding is 10/14/18px, the label is
`body-strong` (15px in `lg`), icons are 16px with an 8px gap, and the radius is 8px (2.1; was
`radius.sm`). Buttons with a trailing arrow ("Next: Ascendancy →") move the arrow 3px right on
hover with `easing.glide` (not under reduced motion).

**Primary in 2.1.** Three layers inside `overflow: hidden`: the gradient fill; a `::before` with
`effect.gradient.accentHover` faded in on hover (gradients cannot transition, opacity can); and
a `::after` sheen band (`effect.gradient.sheen`) that sits at `translateX(-120%)` and sweeps to
`120%` once per hover over `duration.sheen`. The label and icon sit above all three. Every
gradient stop is in the contrast check with `text.onAccent` (4.82:1 at worst, ember.500), and
the sheen only lightens the fill, so it only raises contrast.

| State | Treatment |
|---|---|
| hover | Primary: `effect.gradient.accentHover` fades in over `duration.fast`, one sheen sweep, `effect.glow.accent` under it. Others: `surface.hover`, text steps up one level. 90ms. |
| focus-visible | Focus ring and halo; primary also keeps `effect.glow.accent` |
| active | Primary: `effect.gradient.accentActive`. Others: `surface.selected`. The button scales to 0.97 over `duration.fast` (2.1; was a 1px move). Reduced motion: colour only. |
| disabled | Primary becomes an `ink.700` fill with `text.muted`: no gradient, sheen or glow. Others follow the general rule. A tooltip says why ("Paste a build code first"). |
| loading | A 14px spinner replaces the leading icon. The label stays and the width is locked. `aria-busy="true"`. Clicks are ignored. No sheen. |
| forced colours | `ButtonFace` fill, `ButtonText` label and a 2px `ButtonText` border; the gradient, sheen and glow are removed. |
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
paste, typing, or a dropped `.xml` / `.txt` file; a planner file (a `.build` or `.json` file, or a
`.xml` / `.txt` file that sniffs as planner JSON) starts the planner import instead of filling the area ([screens/planner-import.md](screens/planner-import.md)). While a file is dragged over it, the area shows a
dashed `border.accent` and the text "Drop to import". The character count sits bottom-right in `caption`.
States are the same as Input. Its error message names the problem (see [screens/import.md](screens/import.md)).

### File drop overlay

Shown over `main` while a drag carrying files is over a page that accepts a drop anywhere (Start).

- Fixed, inset 16px, `zIndex.popover`, opaque `accent.subtle` fill, `radius.lg`, a 2px dashed
  `border.accent`. Centred: a 24px `file-up` icon in `text.accent`, a `title-small` title in
  `text.primary` and a `dense` body in `text.secondary`.
- It appears on `dragenter` with `Files` in `dataTransfer.types` and hides on `dragleave` of the
  window, on drop, or on Esc. Fade over `duration.fast`; none under reduced motion.
- `aria-hidden`: the page must offer a keyboard path to the same action (a file picker).
  Forced colours: a `Highlight` dashed border on `Canvas`.
- Not shown under `(pointer: coarse)`.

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

- **Chip** (interactive: filters, toggles, quick picks): 28px (32px in the New build flow; 44px hit
  area on coarse pointers), pill radius, 1px `border.default`, `body-strong` at 13px in
  `text.secondary`, 12px padding. Selected chips use the `accent.subtle` fill (opaque), a 1px
  `border.accent`, `text.accent`, `effect.glow.selected` at half strength (2.1) and, where the chip
  is a filter, a leading check icon. Quick-pick chips that mirror a field (the level chips) carry
  `aria-pressed` instead of the icon.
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

- `effect.glass.float` (frosted; fallback `surface.overlay`), 1px `border.default`, `elevation.3`,
  `radius.sm`, 8/12px padding, 320px max width, `dense` type.
- It opens after 300ms on hover and immediately on keyboard focus, and closes on Esc, blur or pointer
  leave (with 100ms of grace). The trigger has `aria-describedby`.
- Tooltips are never interactive and never hold the only copy of important information. Use a Popover for
  anything clickable.
- Enter: opacity plus a 4px slide from the trigger side, `duration.base`. Under reduced motion it fades only.

### Popover and Menu

Click-triggered, `effect.glass.float` (fallback `surface.overlay`), 1px `border.default`,
`radius.md`, `elevation.3`, 4px inner padding; items are 32px rows (40px when they carry a
medallion) with `radius.sm` hover wells and a 2px `border.accent` left rule on the active item
(2.1). Menus use `role="menu"` with arrow-key roving,
typeahead, Esc to close and focus returned to the trigger. Destructive items sit last, after a
divider, in `status.negative` with an icon.

**`ui/Menu` (M1):** a ghost button with `aria-haspopup="menu"`, `aria-expanded` and `aria-controls`.
Opening moves focus to the first item. Arrow keys wrap; Home, End and typeahead (first letter)
move too. Esc closes and returns focus to the button; Tab or a press outside closes without moving
focus. A loading or error message shows as an `aria-disabled` menu item, which focus skips.

### Dialog

- Centred, 560px default width (or 720px), `effect.glass.float` (fallback `surface.overlay`), 1px
  `border.default`, `elevation.4`, `radius.lg`, 24px padding. Enters with a fade and an 8px drop
  plus `scale(0.98 → 1)` over `duration.moderate` with `easing.glide` (fade only under reduced
  motion).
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

The default container. It is a GlassSurface (2.1: `effect.glass.panel`, the gradient edge, the
inner highlight; fallback `surface.raised` with a 1px `border.default`), `elevation.1` and
`radius.md` (16px for BentoTiles and the Import and details forms); the body has 20px padding
(16px on narrow widths). Panels are not interactive and have no hover effect; BentoTile is the
interactive variant.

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

An inline message across the top of a panel or screen: the status `…Bg` fill (opaque, never
glass: its text pairs are checked on the `…Bg` colours), `radius.md`, 12/16px
padding, a 20px icon in the status colour, a title in `body-strong`, a body in `dense`
`text.secondary`, and up to two actions (ghost buttons, `sm`). No stripe and no border: the fill,
the icon and the title carry the status.

- Info and warning banners are `role="status"`; error banners are `role="alert"` only when they appear
  because of a user action.
- A banner may be dismissible, but if it is, the information is still reachable from Diagnostics.

### Toast

Short confirmation of something that already happened.

- 360px, `effect.glass.float` (frosted; fallback `surface.overlay`), 1px `border.default`,
  `radius.md` + 2px, `elevation.3`, a 20px status icon,
  one-line title, optional body,
  an optional single action ("Undo", "View"), and a close button.
- Position: bottom-right on wide and medium widths. On narrow widths the stack is full width at
  the bottom, above the status bar, or above the step actions in `/new/*` (the `--toast-clearance`
  custom property sets the gap).
- At most 3 are stacked: past 3, the oldest success or info toast is dropped (never a warning,
  an error or the toast with focus), and older persistent toasts collapse to their title. Past 5
  persistent toasts, the older ones fold into one "+N more" row that shows them all. The stack
  scrolls within the space between the top bar and the status bar.
- Success and info toasts dismiss after 5s. The timer pauses on hover and focus. Warning and error
  toasts persist.
- Announcements: the toasts themselves carry no live role. The Notifications region always holds
  two visually hidden live regions, `role="status"` (polite) and `role="alert"` (assertive, for
  errors); a new toast's title and body are written into the matching one, which is cleared first
  so a repeated message is announced again.
- Closing a toast from the keyboard moves focus to the previous toast, else to the main content.
- Toasts are never the only place an error is reported: the error also goes to Diagnostics.
- Enter: an 8px rise, `scale(0.98 → 1)` and a fade over `duration.moderate` with `easing.glide`.
  Exit: a 90ms fade. Under reduced motion it fades only.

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
- Tiles sit in a 2-column grid with 8px gaps. Each tile is `effect.glass.sunken` (fallback
  `surface.sunken`) with a 1px white inner ring at 6%, 10px radius and 12px padding.
- **Value change (2.1):** after a committed change the value counts from the old to the new
  number over `duration.countUp` with `easing.glide` (see CountUp), and a 2px
  `effect.gradient.progress` sweep crosses the bottom edge and fades (900ms). The tile's
  accessible name holds the new value at once. Reduced motion: the value swaps; no sweep.
- **Markup:** the counting figure is `aria-hidden` text beside a visually hidden copy of the final
  value. The sweep plays only after a committed change (not on first render) and is hidden under
  reduced motion and forced colours. The sidebar remounts per build id, so switching builds never
  counts or sweeps. The build store keeps 12 values per KPI for at most 20 builds (least recently
  used builds drop first).
- **Trend (2.1, sparkline-ready):** a 28px Sparkline row under the value shows this session's
  committed values of that stat, oldest to newest, up to 12 points. Until there are two points it
  shows a 1px dashed `border.default` baseline with the tooltip "The trend appears after the build
  changes". It never shows simulated or invented history.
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
  - the fill in `effect.gradient.meter` (2.1: `chart.meterFillStart` gold.500 to gold.200, one
    hue, lighter at the data end; was solid `chart.meterFill`), anchored left, with a 4px rounded
    data end on the right only;
  - the domain is 0 to 90%;
  - the cap marker is a 2px `chart.capMarker` line at the current maximum resistance, extending 3px
    above and below the track, with a 1px `chart.capGap` either side where it crosses the fill.
- **One hue for all four rows.** The element is named on the label, so colour adds nothing to the bar.
- **Below cap:** an alert icon before the value, and the tooltip "12% below the 75% cap".
  **Negative:** an empty bar, the value in `status.warning` with an icon, and the tooltip "Below 0%".
  **Over cap or at cap:** a full bar to the marker with `effect.glow.cap` on the fill (2.1), and
  the over-cap value shown as text. The glow is decoration: "Capped" (bento) or the `(+21%)`
  over-cap text and the bar reaching the marker carry the meaning.
- **Accessibility:** `role="meter"` with `aria-valuemin`, `aria-valuemax` and `aria-valuenow`, and
  `aria-valuetext` ("75%, capped, 12% over cap"). The row is also a StatRow button, so the meter sits
  inside the button's accessible description, not as a separate tab stop.
- **Changed state:** the fill tweens over `duration.countUp` with `easing.glide`, and the glow
  fades in or out with it; under reduced motion it jumps.
- **Bento variant (2.1):** the Resistances BentoTile uses the same meter at 8px with a 4px
  radius, the value right-aligned on the label row, and a caption line under the bar: a
  `circle-check` icon in `status.positive` and "Capped" or "Capped, 21% over" in
  `text.secondary`; or an alert icon and "12% below the 75% cap" in `text.muted`.
- **Forced colours:** fill `CanvasText`, cap marker `Highlight`, no gradient or glow.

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
| `tree-version` | error | "This build uses passive tree 0_4, and theory-craft currently supports passive tree 0_5. Open it in the current Path of Building, convert the tree, then export it again." (copy per [Import](screens/import.md)) |
| `unsupported-mechanic` | warning | "Triggered skills are not calculated yet. DPS ignores Cast on Critical." |
| `unparsed-mod` | warning | "1 modifier on Doom Spiral isn't understood and was ignored: ‘…’" |
| `non-finite-stat` | warning | "Total Life couldn't be calculated (the result was infinite), so it isn't shown." |
| `unknown-item` / `unknown-gem` | warning | "‘Lightning Arow’ isn't a known gem." |
| `requirement` | warning | "You do not meet the Strength requirement of Hrimnor's Hymn." |
| `pruned-nodes` | info | "2 passive nodes aren't connected to the tree and were left out." |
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

- A dialog 640px wide, 14vh from the top (a full-screen sheet on narrow widths), on
  `effect.glass.float` (frosted; fallback `surface.overlay`) with a 1px `border.default`,
  `elevation.4` and 16px radius, over a `rgba(0,0,0,0.6)` scrim. It enters with the Dialog motion.
- **Input:** 56px tall, 16px text, no border, a 1px `border.subtle` divider under it, a leading
  20px search icon, a trailing `Esc` Kbd, and the placeholder "Search nodes, items, gems, stats or
  commands" (M1, before the tree and items exist: "Search classes, examples or commands").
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

**M1 scope (2.1):** the palette ships before the tree, so in M1 it searches three groups:
Commands, Examples (the bundled fixtures: "Open example: Mercenary", context "Level 90"), and
Classes ("New Witch build", context the class's ascendancies; it opens `/new/ascendancy?class=…`).
The M1 commands are New build, Import build and About; M7-05 adds "Import planner file…"
(context ".build"), which opens the file picker directly ([planner-import.md](screens/planner-import.md#entry-points)).
With an empty query it shows the commands, the examples and three classes. The top bar's
"Search" button opens it, with its `Ctrl K` Kbd visible on wide layouts.

**M1 behaviour:**

- It is portalled to `body` and makes the rest of the page `inert` while open.
- The dialog handles keys across its whole surface, and a pointer press keeps focus in the input.
- The `Esc` Kbd is also a pointer-only close button (`tabIndex` −1, named "Esc to close").
- No results: "No matches for “{q}”. Try a class, an example or a command."
- A failed example opens an error toast titled "Couldn't open the example". Its body is the
  [import](screens/import.md#copy) error copy, or "Something went wrong while opening it. Try
  again or reload the page." for an unexpected error.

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
| hover / focus | The active option has `surface.hover`, `radius.sm` and a 2px `border.accent` left rule. Pointer hover moves the active option. Focus stays in the input (`aria-activedescendant`). |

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

- A GlassSurface with the Spotlight (2.1), 16px radius, `elevation.1`, 24px padding (20px
  narrow), min-height 260px (none on narrow widths). Rows: a 64px top row, 14px, title (22/28,
  600), 14px, body (grows), action row.
- **Top row:** on New build, the ClassMedallion stack: the class medallions the art has at
  `size.emblem.stack` (56px), in the class step's order, each overlapping the previous by 10px with a 2px
  `surface.raised` ring (5 on narrow widths). It is decorative (`aria-hidden`). In fallback mode it
  is one 48px tile with the `plus` icon. On Import, a 48px tile with `clipboard-paste` (an action,
  so an icon).
- The whole card is one `<a>`. The button-shaped element is a `<span aria-hidden="true">` styled as
  a Button (`primary` on the New build card, `secondary` on Import), so the card has one tab stop.

| State | Treatment |
|---|---|
| default | As above |
| hover | (2.1) Rises `effect.hover.liftChoice` (3px) with `elevation.lift`; the Spotlight lights the fill and the edge; optional Tilt (at most 4°); the medallion stack fans out (each medallion moves `index × 5px` right); the presentational button shows its hover (gradient, sheen, glow) and its arrow moves 3px right. Reduced motion: the spotlight, the edge light and the button colour only. |
| focus-visible | Focus ring and halo around the card (16px + 3px offset). Focus shows no lift or tilt. |
| active | Back to 0px rise and no tilt |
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

- **Box:** the `<label>` holds the radio, a hidden text label, the **frame** and two
  pseudo-elements. The frame has `aspect-ratio: size.artCard.aspect` (5 / 6), 12px radius,
  `overflow: hidden`, `isolation: isolate`, a 1px white inner ring at 8%, `elevation.1`, and
  `surface.sunken` with a faint ember glow at the top. Layers inside the frame, bottom to top: the
  art, the art Spotlight (`effect.spotlight.art`, `mix-blend-mode: screen`), the scrim, the text,
  the indicator. The label's `::before` is the **ring** (2px, inset −3px, so it sits outside the
  frame, against the page) and its `::after` is the pre-rendered `elevation.lift` shadow.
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
- **"Decide later":** the same box with a dashed 1px `border.strong`, transparent fill, no shadow,
  no scrim, no art effects; centred: the `circle-dashed` icon (32px, `text.accent`), the title in
  `title-small` (sans) and a `dense` caption. It lifts, glows and shows the ring like the others.

| State | Treatment |
|---|---|
| default | As above |
| hover | (2.1) The card rises `effect.hover.liftCard` (4px) over `duration.slow` with `easing.glide`; the lift shadow fades in; the art scales to `effect.hover.artZoom` (1.06) and drifts up to 6px against the pointer (Parallax); the art Spotlight follows the pointer; the HoverRing (`effect.gradient.ringActive`) fades in and turns once every `duration.ring`; optional Tilt (at most 4°). The text block and the indicator do not move relative to the frame. Reduced motion: the ring appears static and the spotlight follows; nothing moves. |
| focus-visible | Focus ring around the card (2px `border.focus`, 6px offset so it clears the ring, 12px radius + offset), when the radio has `:focus-visible`. No lift on focus alone. |
| selected | The ring shows `effect.gradient.ringSelected` (gold.200 to ember.400, both 3:1 on the page), still; `effect.glow.selected` around the frame; the indicator fills with `effect.gradient.accent` and shows the check; the name turns `text.accent`. Three non-glow cues (ring, check, name colour), so colour is never the only one. Nothing else on the page dims. |
| selected + hover | The selected ring turns into the rotating `ringActive`, plus every hover effect |
| loading (art) | The fallback surface and the text; the art fades in over `duration.fast` when decoded |
| loading (data) | A skeleton with the card's aspect ratio and radius, with two text lines at the bottom |
| entering (2.1) | When a step renders, the cards fade and rise 10px in reading order, 30ms apart, over `duration.slow`. Reduced motion: a 90ms fade, no stagger. |
| invalid (group) | The fieldset's message shows below the grid; cards do not change colour |
| disabled | Not used. A choice that can't be made is not shown. |
| forced colors | Art, scrim, spotlight, ring and glows hidden; border `CanvasText`; the check glyph is hidden unless selected; selected: 3px `Highlight` border and the indicator filled with `Highlight` |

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

- An `<ol aria-label="Steps">`. Each item is a 28px round marker, a 10px gap and the label in
  `body-strong`; items are joined by 56px × 2px connectors (16px on narrow widths), each a
  `border.default` track with an `effect.gradient.progress` fill and a soft ember glow (2.1). The
  connectors are `aria-hidden` list items with `role="none"`.
- **Progress (2.1):** a connector is filled when the step before it is completed. The fill is
  `transform: scaleX(0 → 1)` from the left over `duration.deliberate` with `easing.glide`. Going
  back empties it the same way. The stepper keeps its own view-transition name, so a step change
  never cross-fades it; only the connector moves. Reduced motion: it jumps.
- **Marker states:**
  - completed: `effect.gradient.accent` with a 16px `text.onAccent` check and a 3px page-coloured
    ring plus a soft ember glow; label `text.secondary`; the item is a link to that step;
  - current: a 2px `border.accent` ring, `effect.glow.current`, the number in `text.accent`; label
    `text.primary`; `aria-current="step"`;
  - upcoming: a 1px `border.control` ring, the number and label in `text.muted`; not a link.
- An optional step shows the caption "optional" after its label.
- Each item's accessible name is "Step {n} of {total}, {label}, {completed | current | not started}".
- Narrow: all markers, only the current label.
- Forced colors: markers use 1px `CanvasText` borders (not shadows, which are dropped); current
  uses a 3px `Highlight` border; completed fills with `Highlight`; connectors are `GrayText`
  tracks with `Highlight` fills.

### FlowFooter

The sticky action bar of a stepped flow.

- The last row of the flow's full-height grid (`grid-template-rows: auto 1fr auto`; only the middle
  row scrolls), at `zIndex.sticky`. Height `size.flowFooter` (72px), or 64px plus
  `env(safe-area-inset-bottom)` on narrow widths. `effect.glass.chrome` (frosted, so the cards
  show through as they scroll under it; fallback `surface.raised`), an `effect.gradient.hairline`
  top edge, and `elevation.2` cast upwards (`0 -8px 24px rgba(0,0,0,0.36)`).
- Its content is aligned to the flow's column (`size.flowMax`). Left: the summary (a `sm`
  ClassMedallion, the choice so far in `name` at 16/20, a `caption` line). Right: Back (`ghost`,
  `lg`, leading arrow) and the primary action (`primary`, `lg`).
- Step 1 has no Back. Narrow: no summary; Back is a 44×44 icon button with `aria-label="Back"`;
  the primary fills the remaining width.
- `role="group"` with `aria-label="Step actions"`.

---

## 5. Effects

The 2.1 effects layer ([tokens.md](tokens.md#modern-effects)). Effects are small, composable
pieces that the components above opt into; none of them carries meaning on its own, and each
says what it does under reduced motion, reduced transparency, forced colours and coarse pointers.

**Two switches on `<html>`** drive all of them, and they are the single source of truth: an
explicit choice in Settings beats the system setting in both directions. CSS and scripts read
the switches, never the media queries; the only media-query copies are no-JS fallbacks scoped to
`:root:not([data-motion])` or `:root:not([data-glass])`.

- `data-motion="full" | "reduce"`: set from Settings → "Reduce motion" if the user chose, else
  from `prefers-reduced-motion`.
- `data-glass="on" | "off"`: set from Settings → "Reduce transparency" if the user chose, else
  from `prefers-reduced-transparency`.

A third, `data-tilt="on" | "off"`, is Settings → "Tilt cards" (default on) and is forced off on
coarse pointers. An inline script in `index.html` sets all three before first paint, so there is
no flash of motion. Forced colours are handled with `@media (forced-colors: active)` in each
component.

### Backdrop

The animated aurora behind the app.

- A fixed, `aria-hidden` layer at `z-index: -2` on `surface.canvas`, holding three blobs:
  `effect.aurora.ember` (80vmax, top left), `.arcane` (70vmax, top right) and `.gold` (60vmax,
  bottom centre). Each blob is its own element with `will-change: transform` and drifts with an
  `alternate` keyframe of `translate3d` and `scale` (at most 14vw / 14vh, scale 0.92 to 1.12) over
  64s, 80s and 72s with `ease-in-out`. Above them, at `z-index: -1`, a static noise layer
  (`effect.noise`'s SVG as a 160px tile, white, `effect.aurora.noiseOpacity`, normal blend).
- `body` is transparent so the layer shows through; `html` keeps `surface.canvas` for overscroll.
- Rendered once by the shell, outside the route outlet, so it never re-mounts on navigation.

| State | Treatment |
|---|---|
| default | Drifting, on every route except the tree |
| tree route | `display: none` (the canvas has its own vignette) |
| reduced motion | `animation: none`: a still aurora |
| reduced transparency / glass off | Blobs and noise hidden; `surface.base` behind everything |
| forced colours | Hidden |
| print | Hidden |

**Contrast:** `color.backdrop.floor` is the brightest any backdrop pixel can be, and every text
role passes on it. Changing a blob's alpha or the noise opacity means recomputing the floor.

### GlassSurface

A container treatment, not a component of its own: a `.glass` class (or a `glass` prop on Panel,
ChoiceCard, BentoTile, the sidebar) plus `.glass-chrome` and `.glass-float` for the frosted kinds.

| Kind | Fill | Blur | Fallback | Floor (contrast) | Used by |
|---|---|---|---|---|---|
| panel | `effect.glass.panel` | none | `surface.raised` | `glass.panelFloor` | Panels, ChoiceCards, BentoTiles, the details form and summary, the Import panel, example links, the sidebar |
| sunken | `effect.glass.sunken` | none | `surface.sunken` | darker than its panel | KPI tiles |
| chrome | `effect.glass.chrome` | `effect.glass.blur` | `surface.base` | `glass.chromeFloor` | Top bar, status bar, FlowFooter, bottom sheet, the narrow peek bar |
| float | `effect.glass.float` | `effect.glass.blur` | `surface.overlay` | `glass.floatFloor` | Toasts, menus, popovers, tooltips, the palette, dialogs |

- **Edge:** a `::before` pseudo-element at `inset: 0` with `padding: 1px`, `border-radius:
  inherit`, the background `var(--ring, effect.gradient.edge)` and the mask
  `linear-gradient(#000 0 0) content-box exclude, linear-gradient(#000 0 0)` (with the
  `-webkit-mask-composite: xor` form for Safari). The mask leaves only the 1px border, so a
  translucent fill never shows the edge gradient through it. Components override `--ring` (the
  Spotlight does).
- **Highlight:** `box-shadow: effect.glass.highlight, elevation.1`.
- **Fallback chain:** `@supports not (backdrop-filter: blur(1px))` → the opaque fallback;
  `[data-glass="off"]` → the opaque fallback; forced colours → `Canvas` with a 1px `CanvasText`
  border and no edge or shadow.
- **Placement rule:** panel glass is used only over the backdrop. Anything that can overlap page
  content uses chrome or float glass, whose floors assume pure white behind them.

### Spotlight

A soft light that follows the pointer across a card.

- Opt in with `data-fx="spot"` and the `.spot` class. The PointerFx handler writes `--mx` and
  `--my` (px, relative to the card) on the hovered card only.
- **Fill:** a `::after` at `z-index: -1` (under the content) with `effect.spotlight.fill`, at
  opacity 0, fading to 1 on hover over `duration.moderate`. Its peak is
  `glass.panelSpotFloor`, which every text role passes on.
- **Edge:** on hover, `--ring` becomes `effect.spotlight.edge, effect.gradient.edge`, so the 1px
  edge brightens near the pointer.
- **Art variant:** inside an ArtOptionCard frame, a span with `effect.spotlight.art` and
  `mix-blend-mode: screen`, between the art and the scrim. The scrim floor is computed over white,
  so text contrast is unaffected.

| State | Treatment |
|---|---|
| default | Off (opacity 0) |
| hover (fine pointer) | Follows the pointer |
| keyboard focus | Off: focus has its own ring; the light needs a pointer position |
| coarse pointer, pen | Off (the handler ignores non-mouse pointers) |
| reduced motion | Still follows: a light under the pointer is feedback, not motion. The edge light too. |
| forced colours | Hidden |

### PointerFx: Lift, Tilt and Parallax

One small TypeScript module (`apps/web/src/ui/fx/pointerFx.ts`, about 40 lines) and CSS.

- **Listener:** one passive `pointermove` on `document`, ignored unless `pointerType === "mouse"`
  and `(hover: hover) and (pointer: fine)`. It is throttled to one `requestAnimationFrame`. On each
  frame it finds `event.target.closest("[data-fx]")`; when that changes it resets the old card and
  caches the new card's `getBoundingClientRect()` (refreshed on scroll). It writes, on that card
  only: `--mx`, `--my`; if `data-fx` has `tilt` and tilt is on, `--rx` and `--ry` (degrees, at
  most `effect.hover.tiltDeg` each way) and the class `tilting`; if it has `parallax`, `--px` and
  `--py` (at most `effect.hover.parallaxPx` each way, against the pointer). Under reduced motion
  it writes `--mx` and `--my` only.
- **Lift:** CSS only. `:hover` sets `--lift` to `effect.hover.liftCard` or `.liftChoice`; the
  card's transform is `perspective(effect.hover.perspective) translateY(var(--lift))
  rotateX(var(--rx)) rotateY(var(--ry))` with a `transform` transition of `duration.slow`
  `easing.glide`. While `.tilting`, the transition shortens to 60ms linear so the card tracks the
  pointer without lag. The shadow growth is a pseudo-element holding `elevation.lift` whose
  `opacity` goes 0 → 1; no `box-shadow` is animated.
- **Parallax and zoom:** the art `<img>` has `transform: translate(var(--px), var(--py))
  scale(var(--zoom))`; hover sets `--zoom` to `effect.hover.artZoom`. Transition 520ms
  `easing.glide` (120ms linear while tilting).

| State | Lift | Tilt | Parallax and zoom |
|---|---|---|---|
| hover (fine pointer) | Yes | If on | Yes |
| focus-visible | No | No | No |
| active (pressed) | Back to 0 | Reset | Stays |
| pointer leaves | Returns over `duration.slow` | Returns | Returns over 520ms |
| reduced motion | 0px | Off | Off |
| coarse pointer | No hover, so none | Off | Off |
| forced colours | Transforms stay harmless; shadows and art are hidden anyway | | |

Tilt is the one optional effect: Settings → "Tilt cards", default on. It is limited to the
Start ChoiceCards and the ArtOptionCards; never tables, rows, panels or bento tiles.

### HoverRing

The gradient ring around an ArtOptionCard.

- The label's `::before`: `inset: -3px`, `padding: 2px`, radius 15px, the same mask as the glass
  edge, `opacity: 0`, `z-index` above the frame. Hover fades it in over `duration.moderate` with
  `effect.gradient.ringActive` and runs `ring-spin` (`to { --tc-angle: 360deg }`, linear,
  infinite, `duration.ring`). `--tc-angle` is registered with
  `@property --tc-angle { syntax: "<angle>"; inherits: false; initial-value: 0deg; }` so it
  interpolates; without `@property` support the ring shows, still.
- Selected: `opacity: 1` with `effect.gradient.ringSelected`, still. Selected and hovered: the
  rotating `ringActive`.
- Only one ring turns at a time (only the hovered card), so the per-frame repaint is one ring.

| State | Treatment |
|---|---|
| default | Hidden |
| hover | Rotating conic ring |
| selected | Still gradient ring, plus `effect.glow.selected` on the frame |
| selected + hover | Rotating ring |
| reduced motion | The ring appears on hover but does not turn (`animation: none`) |
| forced colours | Hidden; the selected card has a 3px `Highlight` border instead |

### CountUp

Animates a number from its old value to its new one after a **committed** change (never during
a hover preview, where DeltaChips show the change instead).

- `countUp(element, from, to, format, deps)`: a `requestAnimationFrame` loop over
  `duration.countUp` with `easing.glide` (`1 − 2^(−10t)`), writing `format(round(value))` to the
  element's text and ending on exactly `format(to)`. The duration is read from
  `--tc-motion-duration-countUp`, which is 0 under reduced motion, so the value swaps at once.
  `deps` supplies the frame scheduler and the duration (the browser defaults are exported; tests
  inject fakes). It returns `shown()` and `cancel()`.
- `useCountUp(value, format, { formatKey, deps })` returns a ref for an empty element that the
  hook owns (React renders no text into it). The first render shows the value as is. A new
  `value` cancels the running tween and starts from the currently shown value. The latest
  `format` is always used, so an inline function is fine; change `formatKey` (a string, default
  `""`) when the format itself changes (the number format setting), and the value swaps at once.
- The figure keeps `font-variant-numeric: tabular-nums` so its width does not jitter.
- **Accessibility:** the element is `aria-hidden` during the tween; the tile or row's accessible
  name already holds the final value, and the shell's polite live region announces the summary
  ("Total Life 1,187, up 1,122"). Screen readers never hear intermediate numbers.
- Used by KpiTile, StatRow (`changed` state), ResistanceMeter values and the bento figures.

| State | Treatment |
|---|---|
| committed change | Counts over 640ms |
| same value | Nothing |
| first render, or arriving on the screen | No count: the value is shown as is |
| reduced motion | Swaps at once |
| format change (number format setting) | Swaps at once |

### Sparkline

A tiny line of one stat's values over the session, in a KpiTile.

- 28px tall, full tile width, `viewBox` 100×28 with a 5px vertical inset,
  `preserveAspectRatio="none"` with `vector-effect:
  non-scaling-stroke`: a 2px `chart.spark` line with round joins, and an 8px `gold.300` dot with a
  2px tile-coloured ring on the newest point. No axes, no area fill, no labels: the tile's value
  is the label.
- **Data:** the build store keeps, per build and per KPI, the last 12 committed values of the
  session (not persisted). The y range is the min to max of those points; a flat series runs
  through y=14. The newest-point dot is an HTML element over the SVG, so it stays round.
- **Hover layer:** each point has a full-height hit column; hovering shows a float-glass tooltip
  "{label} {value} · change {n}" at the pointer, with n counting from 1. Keyboard users get the same numbers in the accessible
  name.
- **Accessibility:** `role="img"` with `aria-label="Life this session: 65, 1,187, 683"`. The
  values also appear, as a list, in the stat's Calcs breakdown (the table view).
- **Empty** (fewer than 2 points): a 1px dashed `border.default` baseline, `aria-hidden`.

### BentoGrid and BentoTile

The build overview's layout ([screens/build-overview.md](screens/build-overview.md)).

- **BentoGrid:** CSS grid, `repeat(4, minmax(0, 1fr))` on wide, 2 columns on medium, 1 on narrow;
  `grid-auto-rows: minmax(120px, auto)`; 16px gap (12px narrow); max width 1120px. Tiles declare
  their span (`col`, `row`); on narrow every tile spans 1 and the order is set by the screen spec.
- **BentoTile:** a GlassSurface panel with 16px radius, 20px padding, a header row (`h2` in
  `body-strong` `text.secondary`, optional `caption` link or count on the right) and a body.
  Interactive tiles (with a drill-down) add the Spotlight; the identity tile adds Parallax and a
  1.04 art zoom. Tiles never tilt and never lift.

| State | Treatment |
|---|---|
| default | As above |
| hover (interactive tile) | Spotlight fill and edge light |
| focus-visible | Focus ring on the tile's link or button, not the tile |
| loading | The tile frame stays; its body is a Skeleton (a 40% text line and a block of the tile's height) |
| empty | The tile's own empty text (each tile spec says what) |
| error | The tile body shows "Couldn't calculate this." with the last good value at 60% opacity, as Panel |
| reduced motion | No parallax or zoom; spotlight stays |
| forced colours | `Canvas`, 1px `CanvasText` border, art hidden |

### Transitions (routes and steps)

- Navigation inside the app calls `document.startViewTransition(update)` when it exists and
  motion is full; otherwise it updates and adds an `enter` class to the new `<main>` (a fade and
  10px rise over `duration.slow`, `easing.glide`).
- Old content fades out over 90ms (`easing.exit`); new content fades in and rises 10px over
  280ms (`easing.glide`).
- Persistent chrome has its own `view-transition-name` and no animation, so it never
  cross-fades: `topbar`, `sidebar`, `stepper`, `flowfoot`. Only one element may carry each name
  at a time.
- Focus moves to the new screen's `h1` after the update (as before); the transition does not
  delay it.
- Reduced motion: no view transition; a 90ms opacity fade on the new content.
- A navigation started while a transition runs skips the running one (`transition.skipTransition()`).

### GradientText

`effect.gradient.text` clipped to the glyphs (`background-clip: text`, transparent fill). Used
for the highlighted words of the Start title only ("Plan **your build**"). Each stop passes AA
on `color.backdrop.floor` and on `surface.base`. Forced colours: `color: CanvasText`,
`-webkit-text-fill-color: CanvasText`, no background, or the text would vanish.
