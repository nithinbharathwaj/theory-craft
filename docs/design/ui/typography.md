# Typography

Four open-licensed families, all self-hosted. No font is loaded from a third-party CDN at runtime.
That keeps the app private and working offline (PWA), and it keeps the screenshot tests deterministic.

## Families

| Role | Family | Why | Licence | Reserved Font Name |
|---|---|---|---|---|
| Display | **Cinzel** (variable, wght 400–900) by Natanael Gama | Roman inscriptional capitals. Its lowercase is drawn as small capitals, which echoes the in-game item and node names. It reads as gothic and carved without being a blackletter. | SIL OFL 1.1 | none |
| UI and numbers | **Source Sans 3** (variable, wght 200–900) by Paul D. Hunt, Adobe | A humanist sans that stays clear at 12–14px. Its **default figures are tabular lining**: all ten digits measure 472 units wide, checked in the font file. Columns of numbers align without any feature switch. | SIL OFL 1.1 | "Source" |
| Flavour text | **Cormorant Garamond** Italic 500 by Christian Thalmann | Italic flavour text on uniques and keystones. It gives a calligraphic contrast to Cinzel. | SIL OFL 1.1 | none |
| Code | **Source Code Pro** (variable) by Adobe | Build codes, stat keys, diagnostic IDs. Matches Source Sans metrics. | SIL OFL 1.1 | "Source" |

### Licence verification (checked 2026-12-09)

| Family | Licence file | Upstream source | Self-hosting |
|---|---|---|---|
| Cinzel | [OFL.txt](https://github.com/googlefonts/Cinzel/blob/master/OFL.txt), [google/fonts OFL.txt](https://github.com/google/fonts/blob/main/ofl/cinzel/OFL.txt): "Copyright 2020 The Cinzel Project Authors", OFL 1.1, no RFN (the RFN "Cinzel Decorative" covers only the decorative sibling, which we do not use) | [googlefonts/Cinzel](https://github.com/googlefonts/Cinzel) (`fonts/variable/Cinzel[wght].ttf`) | Allowed. Subsetting is allowed because there is no RFN. Package: [`@fontsource-variable/cinzel`](https://www.npmjs.com/package/@fontsource-variable/cinzel) (OFL-1.1); the latin subset is 25.9 KB. |
| Source Sans 3 | [LICENSE.md](https://github.com/adobe-fonts/source-sans/blob/release/LICENSE.md): OFL 1.1, "with Reserved Font Name 'Source'" | [adobe-fonts/source-sans release 3.052R](https://github.com/adobe-fonts/source-sans/releases/tag/3.052R), `WOFF2/VF/SourceSans3VF-Upright.ttf.woff2` (170 KB) | Allowed **unmodified**. Under OFL FAQ 2.6, subsetting is modification, and a modified version cannot use the RFN "Source". So we ship Adobe's own WOFF2 files byte for byte and do not subset them. |
| Cormorant Garamond | [google/fonts OFL.txt](https://github.com/google/fonts/blob/main/ofl/cormorantgaramond/OFL.txt): "Copyright 2015 the Cormorant Project Authors", OFL 1.1, no RFN | [CatharsisFonts/Cormorant](https://github.com/CatharsisFonts/Cormorant) v4.002 | Allowed, including subsetting. Package: [`@fontsource/cormorant-garamond`](https://www.npmjs.com/package/@fontsource/cormorant-garamond); the latin 500 italic is 23.9 KB. |
| Source Code Pro | [LICENSE.md](https://github.com/adobe-fonts/source-code-pro/blob/release/LICENSE.md): OFL 1.1, RFN "Source" | [adobe-fonts/source-code-pro release 2.042R-u/1.062R-i/1.026R-vf](https://github.com/adobe-fonts/source-code-pro/releases), `WOFF2/VF/SourceCodeVF-Upright.ttf.woff2` (90 KB) | Allowed **unmodified**, for the same reason as Source Sans 3. |

**Obligations.** The OFL requires that the licence travels with the fonts. `apps/web/public/fonts/`
holds each family's `OFL.txt` next to its files, and the About screen lists the four families with
their licence links. Fonts are never sold on their own, which the OFL forbids and which we would not do anyway.

The OFL FAQ was read at <https://openfontlicense.org/ofl-faq/> (entries 2.2.1 and 2.5–2.8 cover webfont
conversion, optimisation and subsetting).

## Loading

| File | Loaded | Size |
|---|---|---|
| Source Sans 3 upright VF (Adobe, unmodified) | `<link rel="preload">`, `font-display: swap` | 170 KB |
| Cinzel latin VF (Fontsource) | preload, `font-display: swap` | 26 KB (+15 KB latin-ext on demand via `unicode-range`) |
| Cormorant Garamond 500 italic latin | on first tooltip or item card, `font-display: optional` | 24 KB |
| Source Code Pro upright VF (Adobe, unmodified) | on first use (import, diagnostics), `font-display: swap` | 90 KB |
| Source Sans 3 italic | not loaded | — |

- The service worker caches all four, so loads after the first are local.
- Fallback stacks are in `font.family.*`. `size-adjust` fallbacks (`Arial` → Source Sans 3 at 93%,
  `Georgia` → Cinzel at 88%) keep layout shift under 0.02 CLS during swap.
- Playwright screenshots wait for `document.fonts.ready` and fail if any `@font-face` did not load.

## Type roles

Use these roles; do not invent sizes. The tokens are in `font.*`.

| Role | Family | Size / line-height | Weight | Tracking, case | Use |
|---|---|---|---|---|---|
| `display-hero` | Cinzel | 48 / 1.15 | 600 | 0.04em | Import page title only |
| `display-title` | Cinzel | 24 / 1.15 | 600 | 0.04em | Screen titles |
| `display-panel` | Cinzel | 20 / 1.15 | 600 | 0.04em | Panel titles, item names in cards, node names in tooltips |
| `display-small` | Cinzel | 16 / 1.3 | 700 | 0.04em | Section headers in the sidebar, dialog titles |
| `overline` | Source Sans 3 | 12 / 1.3 | 600 | 0.08em, UPPERCASE | Group labels ("Defence", "Offence"), table group headers |
| `body` | Source Sans 3 | 14 / 1.45 | 400 | 0 | Default |
| `body-strong` | Source Sans 3 | 14 / 1.45 | 600 | 0 | Emphasis, button labels |
| `dense` | Source Sans 3 | 13 / 1.3 | 400 | 0 | Sidebar rows, tables, mod lines |
| `caption` | Source Sans 3 | 12 / 1.3 | 400 | 0 | Meta, timestamps, hints |
| `kpi` | Source Sans 3 | 32 / 1.15 | 600 | -0.01em | KPI values |
| `value` | Source Sans 3 | 13 or 14 / 1.3 | 600 | 0 | Stat values in rows |
| `flavour` | Cormorant Garamond Italic | 16 / 1.3 | 500 | 0 | Flavour text |
| `code` | Source Code Pro | 13 / 1.45 | 400 | 0 | Build codes, keys |

Rules:

- **Numbers are never set in Cinzel.** Its figures are proportional (advance widths from 344 to 596
  units), so they jitter when values change. KPIs, values, deltas and counters use Source Sans 3.
- Every element that shows a number sets `font-variant-numeric: tabular-nums lining-nums`. Source
  Sans 3 is tabular by default, so this is a no-op today, but it keeps alignment if the font changes.
  Numbers in prose may opt into `proportional-nums`.
- Value columns are right-aligned. Units follow the number with a thin space (`1,234 m`, `75%`);
  percent signs stay attached.
- **Cinzel appears at 16px and above only**, because its small capitals get muddy below that. The
  overline style uses the sans.
- Use at most two weights per view: 400 and 600. Use 700 only for `display-small`.
- Cinzel has no lowercase letterforms, so we do not force `text-transform: uppercase`; the source
  text keeps its natural case (for example "Fast Acting Toxins").
- Line length for prose (About, empty states) is at most 68ch.
- `overline` and `display-*` letter-spacing is applied with CSS, not baked into strings.
