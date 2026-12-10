# Accessibility: contrast and colour

This file records the WCAG 2.2 contrast of every text/background token pair in
[`tokens.json`](tokens.json). The tables are generated; edit the tokens, not the tables.

## How the check works

- The script is [`scripts/contrast.mjs`](scripts/contrast.mjs). It has no dependencies (Node 18+).
- It reads `tokens.json`, resolves aliases, and checks three groups listed under `contrast`:
  1. **Text on surfaces.** Every text role (`textRoles`) on every surface (`surfaces`). This is a
     full matrix, so a new text token is checked against every background at once. It needs 4.5:1.
  2. **Component text pairs.** Text on the coloured fills that components use (buttons, chips,
     banners, meter track). It needs 4.5:1.
  3. **Non-text pairs.** Control boundaries, focus ring, chart marks and tree marks (SC 1.4.11).
     They need 3:1.
- Ratios are compared unrounded. The tables truncate to two decimals.
- A pair may be declared in `contrast.largeOnly` to pass at 3:1. It is then marked **AA large** and
  may only be used at 24px regular or 18.66px bold or larger. **There are no such exceptions today.**
- All colour tokens that carry text are opaque. Alpha is used for decoration (glows, shadows,
  vignette, noise) and, from 2.1, for glass surfaces and the backdrop. Every translucent surface
  that text can sit on has an opaque **floor** in `color.glass` or `color.backdrop`: the surface
  composited at its alpha over the brightest thing that can be behind it, rounded towards
  lighter. The floors are in `contrast.surfaces`, so every text role is checked on them.

Commands (wired up in M1-25 as `pnpm tokens:contrast`):

```sh
node docs/design/ui/scripts/contrast.mjs                                   # exit 1 on any failure
node docs/design/ui/scripts/contrast.mjs --write docs/design/ui/a11y-contrast.md
node docs/design/ui/scripts/contrast.mjs --check docs/design/ui/a11y-contrast.md   # CI: table not stale
```

## Rules that the numbers do not cover

- **Never colour alone.** Rarity also shows as a word in the item card header ("Rare", "Unique").
  Deltas carry a sign and an arrow. Status chips carry an icon and a word. Allocation on the tree
  changes fill, outline and glow, not just hue. Stat labels name the stat; the colour is extra.
- **Red and green.** Positive and negative deltas are green and red, as players expect. They are
  safe for colour-blind users because the sign (+/−) and the arrow (▲/▼) carry the meaning.
- **Shared hues.** `stat.life`, `stat.str` and `status.negative` are all reds, and `stat.dex`,
  `stat.evasion` and `status.positive` are all greens. They never share a shape: stat colours are
  small square marks beside a label (8px on KPI tiles, 6px on rows), status colours are chips, icons
  and banners only. Stat colours stay in `contrast.textRoles` (4.5:1), stricter than the 3:1 a mark
  needs, so a mark is always clearly visible.
- **Stat marks are extra.** The label always names the stat in `text.secondary`; the mark is
  `aria-hidden` and adds nothing a screen reader or a colour-blind reader needs.
- **Selected option cards** change in three ways at once: the fill (`surface.selected`), a 2px
  `border.accent` outline (3:1 against both the card and the page) and a checked indicator with a
  check glyph. The name also turns `text.accent`. None of these is needed alone.
- **Text on game art** never sits on the image. It sits on `effect.artScrim`, whose lightest
  possible result over pure white is `color.art.scrimFloor` (`#363433`), so the pairs above hold for
  any art. The radio indicator on art has its own 0.72 backdrop (`color.art.indicatorFloor`). The
  selected outline is drawn outside the art, against the page. In forced colours the art is hidden.
- **Steps** in the Stepper differ by shape as well as colour: a check glyph (completed), a 2px ring
  and `aria-current` (current), a 1px ring (upcoming).
- **Links** use `text.accent` and are always underlined (SC 1.4.1).
- **Disabled controls** keep `text.muted` (which passes AA). They are marked disabled with
  `aria-disabled`, a dashed `border.subtle` outline and no hover.
- **Charts** use one hue (gold), so there is no categorical palette to separate. The node-power
  ramp (`color.chart.ramp`) was validated as an ordinal ramp on the 2.0 `surface.canvas`
  (`#0f0d0c`): monotone lightness, every step at least 0.06 OKLCH L apart, faint end 2.15:1 on the
  canvas, hue spread 14°.
- **Glass and gradients (2.1).** Panel glass may only sit on the backdrop; anything that can
  float over content uses chrome or float glass, whose floors assume pure white behind. Banners
  stay opaque. The spotlight's brightest point is its own floor (`glass.panelSpotFloor`). Every
  gradient stop that carries text (the primary button, the gradient title) or marks a state (the
  selected ring, the stepper connector, the meter) is checked on its own. The sheen only
  lightens the primary fill, which only raises the dark label's contrast. Glows never carry a
  state: each glowing state also has a ring, a check, a word or a filled bar.
- **Arcane violet** is decoration only (the backdrop and the turning hover ring). It is not a
  text, state or data colour, so it is not in the text matrix.
- **Forced colours** (Windows high contrast). Noise, vignette, the backdrop and aurora, glass, shadows,
  glows, spotlights, hover rings and gradients are removed; gradient text falls back to
  `CanvasText`. Borders use `CanvasText`, focus uses `Highlight`, and the tree draws
  allocated nodes with a thicker outline as well as a fill, so state survives the palette swap.
  Selected option cards get a 3px `Highlight` border and a `Highlight` indicator; stat marks become
  `CanvasText` squares (they carry no meaning, so a uniform colour is correct); emblem rings are
  dropped and glyphs use `CanvasText`. Class and ascendancy art is hidden and the cards use their
  monogram fallback.
- **Text spacing and zoom.** Layouts must survive 200% zoom and the SC 1.4.12 spacing overrides
  without clipping. Numbers never truncate; labels wrap or ellipsise with the full text in a tooltip.

## Results

<!-- contrast:begin -->
Generated by `scripts/contrast.mjs` from `tokens.json`. Do not edit by hand.

**Result:** 545 of 545 pairs pass; 0 fail; 0 large-text exceptions.

### Text on surfaces (needs 4.5:1)

Each cell is the ratio, then AA or AAA (7:1 or more). Text roles run down, surfaces across.

| Text token | Hex | surface.canvas<br>`#0f0d0c` | surface.base<br>`#181715` | surface.sunken<br>`#131210` | surface.raised<br>`#1f1d1b` | surface.overlay<br>`#262422` | surface.hover<br>`#2e2c2a` | surface.selected<br>`#322819` | backdrop.floor<br>`#3d2a2a` | glass.panelFloor<br>`#26201f` | glass.panelSpotFloor<br>`#342c28` | glass.chromeFloor<br>`#302f2d` | glass.floatFloor<br>`#2d2b29` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| text.primary | `#f5f3f0` | 17.50 AAA | 16.17 AAA | 16.90 AAA | 15.17 AAA | 13.96 AAA | 12.55 AAA | 13.04 AAA | 12.13 AAA | 14.48 AAA | 12.33 AAA | 12.07 AAA | 12.73 AAA |
| text.secondary | `#d9d7d4` | 13.49 AAA | 12.47 AAA | 13.03 AAA | 11.69 AAA | 10.76 AAA | 9.68 AAA | 10.06 AAA | 9.35 AAA | 11.17 AAA | 9.51 AAA | 9.31 AAA | 9.81 AAA |
| text.muted | `#b6b4b1` | 9.37 AAA | 8.66 AAA | 9.05 AAA | 8.12 AAA | 7.47 AAA | 6.72 AA | 6.98 AA | 6.49 AA | 7.75 AAA | 6.60 AA | 6.46 AA | 6.81 AA |
| text.accent | `#f9c87b` | 12.53 AAA | 11.58 AAA | 12.10 AAA | 10.86 AAA | 9.99 AAA | 8.99 AAA | 9.34 AAA | 8.68 AAA | 10.37 AAA | 8.83 AAA | 8.64 AAA | 9.11 AAA |
| status.positive | `#74d08a` | 10.27 AAA | 9.49 AAA | 9.92 AAA | 8.90 AAA | 8.19 AAA | 7.37 AAA | 7.66 AAA | 7.12 AAA | 8.50 AAA | 7.24 AAA | 7.08 AAA | 7.47 AAA |
| status.negative | `#f2786a` | 7.08 AAA | 6.54 AA | 6.83 AA | 6.13 AA | 5.64 AA | 5.07 AA | 5.27 AA | 4.90 AA | 5.86 AA | 4.99 AA | 4.88 AA | 5.15 AA |
| status.warning | `#f2a548` | 9.46 AAA | 8.74 AAA | 9.13 AAA | 8.20 AAA | 7.54 AAA | 6.78 AA | 7.05 AAA | 6.55 AA | 7.83 AAA | 6.66 AA | 6.52 AA | 6.88 AA |
| status.info | `#86b6ea` | 9.13 AAA | 8.43 AAA | 8.81 AAA | 7.91 AAA | 7.28 AAA | 6.55 AA | 6.80 AA | 6.32 AA | 7.55 AAA | 6.43 AA | 6.30 AA | 6.64 AA |
| rarity.normal | `#d2cdc4` | 12.25 AAA | 11.32 AAA | 11.83 AAA | 10.61 AAA | 9.77 AAA | 8.78 AAA | 9.13 AAA | 8.48 AAA | 10.13 AAA | 8.63 AAA | 8.45 AAA | 8.91 AAA |
| rarity.magic | `#9097ff` | 7.43 AAA | 6.87 AA | 7.18 AAA | 6.44 AA | 5.93 AA | 5.33 AA | 5.54 AA | 5.15 AA | 6.15 AA | 5.24 AA | 5.13 AA | 5.41 AA |
| rarity.rare | `#f2e26a` | 14.64 AAA | 13.53 AAA | 14.14 AAA | 12.69 AAA | 11.68 AAA | 10.50 AAA | 10.91 AAA | 10.14 AAA | 12.11 AAA | 10.32 AAA | 10.10 AAA | 10.65 AAA |
| rarity.unique | `#d98a48` | 7.08 AAA | 6.55 AA | 6.84 AA | 6.14 AA | 5.65 AA | 5.08 AA | 5.28 AA | 4.91 AA | 5.86 AA | 4.99 AA | 4.89 AA | 5.15 AA |
| rarity.gem | `#6fcabd` | 10.02 AAA | 9.26 AAA | 9.68 AAA | 8.68 AAA | 7.99 AAA | 7.19 AAA | 7.47 AAA | 6.94 AA | 8.29 AAA | 7.06 AAA | 6.91 AA | 7.29 AAA |
| rarity.currency | `#b8ab8b` | 8.52 AAA | 7.87 AAA | 8.23 AAA | 7.38 AAA | 6.80 AA | 6.11 AA | 6.35 AA | 5.90 AA | 7.05 AAA | 6.00 AA | 5.88 AA | 6.20 AA |
| mod.explicit | `#9097ff` | 7.43 AAA | 6.87 AA | 7.18 AAA | 6.44 AA | 5.93 AA | 5.33 AA | 5.54 AA | 5.15 AA | 6.15 AA | 5.24 AA | 5.13 AA | 5.41 AA |
| mod.implicit | `#9097ff` | 7.43 AAA | 6.87 AA | 7.18 AAA | 6.44 AA | 5.93 AA | 5.33 AA | 5.54 AA | 5.15 AA | 6.15 AA | 5.24 AA | 5.13 AA | 5.41 AA |
| mod.enchant | `#b8daf1` | 13.23 AAA | 12.23 AAA | 12.78 AAA | 11.47 AAA | 10.55 AAA | 9.49 AAA | 9.86 AAA | 9.17 AAA | 10.95 AAA | 9.32 AAA | 9.13 AAA | 9.62 AAA |
| mod.rune | `#b8daf1` | 13.23 AAA | 12.23 AAA | 12.78 AAA | 11.47 AAA | 10.55 AAA | 9.49 AAA | 9.86 AAA | 9.17 AAA | 10.95 AAA | 9.32 AAA | 9.13 AAA | 9.62 AAA |
| mod.fractured | `#b8a46c` | 7.90 AAA | 7.30 AAA | 7.63 AAA | 6.85 AA | 6.30 AA | 5.67 AA | 5.89 AA | 5.47 AA | 6.54 AA | 5.57 AA | 5.45 AA | 5.75 AA |
| mod.desecrated | `#7fcf7f` | 10.27 AAA | 9.49 AAA | 9.92 AAA | 8.90 AAA | 8.19 AAA | 7.37 AAA | 7.66 AAA | 7.12 AAA | 8.50 AAA | 7.24 AAA | 7.09 AAA | 7.47 AAA |
| mod.corrupted | `#f27a7a` | 7.23 AAA | 6.68 AA | 6.98 AA | 6.27 AA | 5.77 AA | 5.19 AA | 5.39 AA | 5.01 AA | 5.99 AA | 5.10 AA | 4.99 AA | 5.26 AA |
| mod.unsupported | `#f2786a` | 7.08 AAA | 6.54 AA | 6.83 AA | 6.13 AA | 5.64 AA | 5.07 AA | 5.27 AA | 4.90 AA | 5.86 AA | 4.99 AA | 4.88 AA | 5.15 AA |
| mod.flavour | `#e6a77a` | 9.39 AAA | 8.67 AAA | 9.06 AAA | 8.13 AAA | 7.49 AAA | 6.73 AA | 7.00 AAA | 6.50 AA | 7.77 AAA | 6.61 AA | 6.47 AA | 6.83 AA |
| stat.life | `#ec7660` | 6.76 AA | 6.25 AA | 6.53 AA | 5.86 AA | 5.39 AA | 4.85 AA | 5.04 AA | 4.68 AA | 5.59 AA | 4.76 AA | 4.66 AA | 4.92 AA |
| stat.mana | `#9097ff` | 7.43 AAA | 6.87 AA | 7.18 AAA | 6.44 AA | 5.93 AA | 5.33 AA | 5.54 AA | 5.15 AA | 6.15 AA | 5.24 AA | 5.13 AA | 5.41 AA |
| stat.es | `#8fe3ef` | 13.29 AAA | 12.28 AAA | 12.83 AAA | 11.52 AAA | 10.60 AAA | 9.53 AAA | 9.91 AAA | 9.21 AAA | 11.00 AAA | 9.37 AAA | 9.17 AAA | 9.67 AAA |
| stat.spirit | `#f2cf78` | 12.89 AAA | 11.91 AAA | 12.45 AAA | 11.17 AAA | 10.28 AAA | 9.25 AAA | 9.61 AAA | 8.93 AAA | 10.67 AAA | 9.09 AAA | 8.89 AAA | 9.38 AAA |
| stat.rage | `#f39a3a` | 8.76 AAA | 8.09 AAA | 8.46 AAA | 7.59 AAA | 6.99 AA | 6.28 AA | 6.53 AA | 6.07 AA | 7.25 AAA | 6.17 AA | 6.04 AA | 6.37 AA |
| stat.str | `#ec7660` | 6.76 AA | 6.25 AA | 6.53 AA | 5.86 AA | 5.39 AA | 4.85 AA | 5.04 AA | 4.68 AA | 5.59 AA | 4.76 AA | 4.66 AA | 4.92 AA |
| stat.dex | `#86d886` | 11.24 AAA | 10.39 AAA | 10.85 AAA | 9.74 AAA | 8.97 AAA | 8.06 AAA | 8.38 AAA | 7.79 AAA | 9.30 AAA | 7.92 AAA | 7.75 AAA | 8.17 AAA |
| stat.int | `#9097ff` | 7.43 AAA | 6.87 AA | 7.18 AAA | 6.44 AA | 5.93 AA | 5.33 AA | 5.54 AA | 5.15 AA | 6.15 AA | 5.24 AA | 5.13 AA | 5.41 AA |
| stat.armour | `#d2cdc4` | 12.25 AAA | 11.32 AAA | 11.83 AAA | 10.61 AAA | 9.77 AAA | 8.78 AAA | 9.13 AAA | 8.48 AAA | 10.13 AAA | 8.63 AAA | 8.45 AAA | 8.91 AAA |
| stat.evasion | `#86d886` | 11.24 AAA | 10.39 AAA | 10.85 AAA | 9.74 AAA | 8.97 AAA | 8.06 AAA | 8.38 AAA | 7.79 AAA | 9.30 AAA | 7.92 AAA | 7.75 AAA | 8.17 AAA |
| stat.physical | `#d2cdc4` | 12.25 AAA | 11.32 AAA | 11.83 AAA | 10.61 AAA | 9.77 AAA | 8.78 AAA | 9.13 AAA | 8.48 AAA | 10.13 AAA | 8.63 AAA | 8.45 AAA | 8.91 AAA |
| stat.fire | `#ef8c48` | 7.86 AAA | 7.26 AAA | 7.59 AAA | 6.81 AA | 6.27 AA | 5.63 AA | 5.85 AA | 5.44 AA | 6.50 AA | 5.54 AA | 5.42 AA | 5.71 AA |
| stat.cold | `#7fa8ea` | 8.02 AAA | 7.41 AAA | 7.74 AAA | 6.95 AA | 6.40 AA | 5.75 AA | 5.98 AA | 5.56 AA | 6.64 AA | 5.65 AA | 5.53 AA | 5.83 AA |
| stat.lightning | `#ddd35e` | 12.51 AAA | 11.56 AAA | 12.08 AAA | 10.84 AAA | 9.98 AAA | 8.97 AAA | 9.32 AAA | 8.67 AAA | 10.35 AAA | 8.81 AAA | 8.63 AAA | 9.10 AAA |
| stat.chaos | `#e870bd` | 6.90 AA | 6.38 AA | 6.67 AA | 5.98 AA | 5.51 AA | 4.95 AA | 5.14 AA | 4.78 AA | 5.71 AA | 4.86 AA | 4.76 AA | 5.02 AA |

### Component text pairs (needs 4.5:1)

| Use | Text | Background | Ratio | Result |
|---|---|---|---:|---|
| Primary button label | text.onAccent `#1a1209` | accent.fill `#d99f36` | 7.90 | AAA |
| Primary button label, hover | text.onAccent `#1a1209` | accent.fillHover `#ebb353` | 9.78 | AAA |
| Primary button label, pressed | text.onAccent `#1a1209` | accent.fillActive `#b48226` | 5.43 | AA |
| Selected chip, active filter | text.accent `#f9c87b` | accent.subtle `#2b1f0d` | 10.40 | AAA |
| Selected chip label | text.primary `#f5f3f0` | accent.subtle `#2b1f0d` | 14.53 | AAA |
| Positive delta chip | status.positive `#74d08a` | status.positiveBg `#13291a` | 8.18 | AAA |
| Negative delta chip | status.negative `#f2786a` | status.negativeBg `#3a1611` | 5.88 | AA |
| Warning chip, diagnostics badge | status.warning `#f2a548` | status.warningBg `#33240f` | 7.32 | AAA |
| Info chip | status.info `#86b6ea` | status.infoBg `#132235` | 7.56 | AAA |
| Error banner body | text.primary `#f5f3f0` | status.negativeBg `#3a1611` | 14.55 | AAA |
| Warning banner body | text.primary `#f5f3f0` | status.warningBg `#33240f` | 13.54 | AAA |
| Info banner body | text.primary `#f5f3f0` | status.infoBg `#132235` | 14.49 | AAA |
| Success toast body | text.primary `#f5f3f0` | status.positiveBg `#13291a` | 13.94 | AAA |
| Error banner detail | text.secondary `#d9d7d4` | status.negativeBg `#3a1611` | 11.22 | AAA |
| Warning banner detail | text.secondary `#d9d7d4` | status.warningBg `#33240f` | 10.44 | AAA |
| Info banner detail | text.secondary `#d9d7d4` | status.infoBg `#132235` | 11.17 | AAA |
| Success toast detail | text.secondary `#d9d7d4` | status.positiveBg `#13291a` | 10.75 | AAA |
| Selected chip count | text.secondary `#d9d7d4` | accent.subtle `#2b1f0d` | 11.20 | AAA |
| Value printed inside a meter track | text.primary `#f5f3f0` | chart.meterTrack `#302a20` | 12.83 | AAA |
| Class or ascendancy name on card art (worst case under the scrim) | text.primary `#f5f3f0` | art.scrimFloor `#363433` | 11.18 | AAA |
| Selected card name on card art (worst case) | text.accent `#f9c87b` | art.scrimFloor `#363433` | 8.00 | AAA |
| Focus line on card art (worst case) | text.secondary `#d9d7d4` | art.scrimFloor `#363433` | 8.62 | AAA |
| Attribute line and ascendancy caption on card art (worst case) | text.muted `#b6b4b1` | art.scrimFloor `#363433` | 5.98 | AA |
| 2.1 primary button label on gradient.accentHover, gold end | text.onAccent `#1a1209` | gold.200 `#f9c87b` | 11.96 | AAA |
| 2.1 primary button label on gradient.accentHover, ember end | text.onAccent `#1a1209` | ember.300 `#ff9955` | 8.76 | AAA |
| 2.1 primary button label on gradient.accent, ember end | text.onAccent `#1a1209` | ember.400 `#ef7f2b` | 6.82 | AA |
| 2.1 primary button label on gradient.accentActive, ember end | text.onAccent `#1a1209` | ember.500 `#ca6719` | 4.81 | AA |
| 2.1 gradient title text (gradient.text), first stop, on the page | gold.100 `#ffdfac` | backdrop.floor `#3d2a2a` | 10.49 | AAA |
| 2.1 gradient title text (gradient.text), last stop, on the page | ember.300 `#ff9955` | backdrop.floor `#3d2a2a` | 6.35 | AA |
| 2.1 gradient title text with the backdrop off | ember.300 `#ff9955` | surface.base `#181715` | 8.47 | AAA |

### Non-text pairs (needs 3:1, WCAG 1.4.11)

| Use | Foreground | Background | Ratio | Result |
|---|---|---|---:|---|
| Input boundary vs its interior | border.control `#92908e` | surface.sunken `#131210` | 5.88 | pass |
| Input boundary vs panel | border.control `#92908e` | surface.raised `#1f1d1b` | 5.28 | pass |
| Input boundary vs dialog | border.control `#92908e` | surface.overlay `#262422` | 4.86 | pass |
| Input boundary, hover | border.controlHover `#b6b4b1` | surface.raised `#1f1d1b` | 8.12 | pass |
| Focus ring | border.focus `#ffdfac` | surface.canvas `#0f0d0c` | 15.14 | pass |
| Focus ring | border.focus `#ffdfac` | surface.base `#181715` | 13.99 | pass |
| Focus ring | border.focus `#ffdfac` | surface.raised `#1f1d1b` | 13.12 | pass |
| Focus ring | border.focus `#ffdfac` | surface.overlay `#262422` | 12.07 | pass |
| Focus ring | border.focus `#ffdfac` | surface.hover `#2e2c2a` | 10.86 | pass |
| Focus ring | border.focus `#ffdfac` | surface.selected `#322819` | 11.28 | pass |
| Primary button shape vs panel | accent.fill `#d99f36` | surface.raised `#1f1d1b` | 7.17 | pass |
| Primary button shape vs page | accent.fill `#d99f36` | surface.base `#181715` | 7.64 | pass |
| Selected tab indicator, checked checkbox | border.accent `#d99f36` | surface.raised `#1f1d1b` | 7.17 | pass |
| Meter fill vs track | chart.meterFill `#ebb353` | chart.meterTrack `#302a20` | 7.51 | pass |
| Meter fill vs panel | chart.meterFill `#ebb353` | surface.raised `#1f1d1b` | 8.88 | pass |
| Cap marker (extends 3px beyond the track) | chart.capMarker `#f5f3f0` | surface.raised `#1f1d1b` | 15.17 | pass |
| 1px gap either side of the cap marker where it crosses the fill | chart.capGap `#1f1d1b` | chart.meterFill `#ebb353` | 8.88 | pass |
| Cap marker over track | chart.capMarker `#f5f3f0` | chart.meterTrack `#302a20` | 12.83 | pass |
| Contribution bar vs panel | chart.barFill `#d99f36` | surface.raised `#1f1d1b` | 7.17 | pass |
| Contribution bar vs hovered row | chart.barFill `#d99f36` | surface.hover `#2e2c2a` | 5.93 | pass |
| Unallocated connection | tree.edge `#6c6152` | tree.background `#0f0d0c` | 3.20 | pass |
| Allocated connection | tree.edgeAllocated `#f9c87b` | tree.background `#0f0d0c` | 12.53 | pass |
| Path preview | tree.edgePath `#ffefd4` | tree.background `#0f0d0c` | 17.12 | pass |
| Deallocation preview | tree.edgeRemove `#f2786a` | tree.background `#0f0d0c` | 7.08 | pass |
| Unallocated node outline | tree.nodeStroke `#857a69` | tree.background `#0f0d0c` | 4.60 | pass |
| Unallocated node outline on group disc | tree.nodeStroke `#857a69` | tree.groupDisc `#171513` | 4.32 | pass |
| Allocated node body | tree.nodeFillAllocated `#d99f36` | tree.background `#0f0d0c` | 8.27 | pass |
| Search match ring | tree.searchMatch `#7fe0d6` | tree.background `#0f0d0c` | 12.49 | pass |
| Ascendancy node ring | tree.ascendancyRing `#d98a48` | tree.background `#0f0d0c` | 7.08 | pass |
| Keyboard node cursor | tree.keyboardCursor `#ffdfac` | tree.background `#0f0d0c` | 15.14 | pass |
| Status icon | status.positive `#74d08a` | surface.raised `#1f1d1b` | 8.90 | pass |
| Status icon | status.negative `#f2786a` | surface.raised `#1f1d1b` | 6.13 | pass |
| Status icon | status.warning `#f2a548` | surface.raised `#1f1d1b` | 8.20 | pass |
| Status icon | status.info `#86b6ea` | surface.raised `#1f1d1b` | 7.91 | pass |
| Upcoming step marker, segmented control boundary on the page | border.control `#92908e` | surface.base `#181715` | 5.63 | pass |
| Current step marker on the page | border.accent `#d99f36` | surface.base `#181715` | 7.64 | pass |
| Completed step marker on the page | accent.fill `#d99f36` | surface.base `#181715` | 7.64 | pass |
| Selected option card outline against its own fill | border.accent `#d99f36` | surface.selected `#322819` | 6.16 | pass |
| Selected option card outline against the unselected card fill | border.accent `#d99f36` | surface.raised `#1f1d1b` | 7.17 | pass |
| Check badge on a selected option card | accent.fill `#d99f36` | surface.selected `#322819` | 6.16 | pass |
| Monogram on a fallback medallion | text.accent `#f9c87b` | surface.raised `#1f1d1b` | 10.86 | pass |
| Radio indicator ring on card art (worst case) | text.primary `#f5f3f0` | art.indicatorFloor `#535151` | 7.11 | pass |
| Checked indicator on card art (worst case) | accent.fill `#d99f36` | art.indicatorFloor `#535151` | 3.36 | pass |
| Selected art card outline (drawn outside the art) against the page | border.accent `#d99f36` | surface.base `#181715` | 7.64 | pass |
| 2.1 selected card ring (gradient.ringSelected), gold end, on the page | gold.200 `#f9c87b` | backdrop.floor `#3d2a2a` | 8.68 | pass |
| 2.1 selected card ring and primary button shape, ember end, on the page | ember.400 `#ef7f2b` | backdrop.floor `#3d2a2a` | 4.95 | pass |
| 2.1 selected card ring, ember end, backdrop off | ember.400 `#ef7f2b` | surface.canvas `#0f0d0c` | 7.14 | pass |
| 2.1 stepper connector fill (gradient.progress), gold end | gold.300 `#ebb353` | backdrop.floor `#3d2a2a` | 7.10 | pass |
| 2.1 meter gradient, dark end, on the track | chart.meterFillStart `#b48226` | chart.meterTrack `#302a20` | 4.16 | pass |
| 2.1 meter gradient, light end, on the track | gold.200 `#f9c87b` | chart.meterTrack `#302a20` | 9.18 | pass |
| 2.1 sparkline stroke on a glass tile | chart.spark `#92908e` | glass.panelFloor `#26201f` | 5.04 | pass |
| 2.1 sparkline current point | gold.300 `#ebb353` | glass.panelFloor `#26201f` | 8.48 | pass |
| 2.1 focus ring on the page | border.focus `#ffdfac` | backdrop.floor `#3d2a2a` | 10.49 | pass |
| 2.1 focus ring on a hovered glass card | border.focus `#ffdfac` | glass.panelSpotFloor `#342c28` | 10.67 | pass |
| 2.1 focus ring in the top bar or flow footer | border.focus `#ffdfac` | glass.chromeFloor `#302f2d` | 10.44 | pass |
| 2.1 focus ring in the palette, menus and toasts | border.focus `#ffdfac` | glass.floatFloor `#2d2b29` | 11.01 | pass |
| 2.1 input boundary on a glass panel | border.control `#92908e` | glass.panelFloor `#26201f` | 5.04 | pass |
| 2.1 input boundary in a glass dialog | border.control `#92908e` | glass.floatFloor `#2d2b29` | 4.43 | pass |
| 2.1 upcoming step marker on the page | border.control `#92908e` | backdrop.floor `#3d2a2a` | 4.22 | pass |
<!-- contrast:end -->
