# Typography

Four open-licensed families, all self-hosted. No font is loaded from a third-party CDN at runtime.
That keeps the app private and working offline (PWA), and it keeps the screenshot tests deterministic.

## Families

| Role | Family | Why | Licence | Reserved Font Name |
|---|---|---|---|---|
| Names | **Cinzel** (variable, wght 400–900) by Natanael Gama | Roman inscriptional capitals. Its lowercase is drawn as small capitals, which echoes the in-game item and node names. In 2.0 it names game things only (classes, ascendancies, items, passives, skills) and sets the wordmark; app headings use the sans. | SIL OFL 1.1 | none |
| UI, headings and numbers | **Source Sans 3** (variable, wght 200–900) by Paul D. Hunt, Adobe | A humanist sans that stays clear at 12–14px and holds up as a tight, heavy title at 28–40px, so one family runs the whole app. Its **default figures are tabular lining**: all ten digits measure 472 units wide, checked in the font file. Columns of numbers align without any feature switch. | SIL OFL 1.1 | "Source" |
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

Use these roles; do not invent sizes. The tokens are in `font.*`, and each role is a utility class
in `apps/web/src/styles/base.css` with the same name.

### App text (Source Sans 3)

| Role | Size / line-height (px) | Weight | Tracking | Use |
|---|---|---|---|---|
| `title-hero` | 52 / 56 (34 / 40 narrow) | 700 | −0.025em | The Start page title only. Its highlighted words use `effect.gradient.text` (2.1) |
| `title-screen` | 28 / 36 (22 / 28 narrow) | 600 | −0.01em | Screen and step titles, the build name in the build header |
| `title-panel` | 18 / 24 | 600 | −0.01em | Panel titles, choice card titles (22 / 28 on Start) |
| `title-small` | 16 / 24 | 600 | 0 | Sidebar header, dialog titles, the "Decide later" card |
| `lead` | 16 / 1.55 | 400 | 0 | The line under a screen or step title, choice card bodies |
| `body` | 14 / 1.45 | 400 | 0 | Default |
| `body-strong` | 14 / 1.45 | 600 | 0 | Emphasis, button labels, field labels |
| `dense` | 13 / 1.35 | 400 | 0 | Sidebar rows, tables, mod lines, card attribute lines |
| `label` | 12 / 16 | 600 | 0 | Sentence-case group labels ("Attributes", "Or open an example"), KPI labels, context labels |
| `caption` | 12 / 16 | 400 | 0 | Meta, timestamps, hints |
| `overline` | 12 / 16 | 600 | 0.06em, UPPERCASE | Table group headers in Calcs only |
| `kpi` | 28 / 32 | 600 | −0.02em | KPI values |
| `value` | 13 or 14 / 1.35 | 600 | 0 | Stat values in rows |
| `code` | Source Code Pro 13 / 1.45 | 400 | 0 | Build codes, keys |

### Game names (Cinzel)

| Role | Size / line-height (px) | Weight | Tracking | Use |
|---|---|---|---|---|
| `name` | 18 / 24 (16 / 20 in the flow footer) | 600 | 0.02em | Class and ascendancy names on cards, node names in tooltips, skill names, item names in compact rows |
| `name-lg` | 22 / 28 | 600 | 0.02em | Item names in full item cards, the class and ascendancy on the details summary |
| `wordmark` | 17 / 24 | 600 | 0.04em | "theory-craft" in the top bar |
| `flavour` | Cormorant Garamond Italic 16 / 1.35 | 500 | 0 | Flavour text |

Rules:

- **Cinzel names game things; the sans runs the app.** If a heading would read the same in any
  other app ("Diagnostics", "Choose a class", "Stats"), it is the sans. If it is a proper name from
  the game ("Witch", "Infernalist", "Hrimnor's Hymn", "Fast Acting Toxins"), it is Cinzel.
  User-written text (build names) is never Cinzel.
- **Numbers are never set in Cinzel.** Its figures are proportional (advance widths from 344 to 596
  units), so they jitter when values change. KPIs, values, deltas, levels and counters use Source
  Sans 3. "Witch · Infernalist" may be Cinzel; "Level 1" next to it is the sans.
- Every element that shows a number sets `font-variant-numeric: tabular-nums lining-nums`. Source
  Sans 3 is tabular by default, so this is a no-op today, but it keeps alignment if the font changes.
  Numbers in prose may opt into `proportional-nums`.
- Value columns are right-aligned. Units follow the number with a thin space (`1,234 m`, `75%`);
  percent signs stay attached.
- **Cinzel appears at 16px and above only**, because its small capitals get muddy below that.
- **Sentence case everywhere** in app text, including titles, buttons and group labels. Uppercase is
  kept for the `overline` role in Calcs tables, where it separates groups inside dense tables.
- Use at most two weights per view: 400 and 600. 700 is used only by `title-hero`.
- Cinzel has no lowercase letterforms, so we do not force `text-transform: uppercase`; the source
  text keeps its natural case (for example "Fast Acting Toxins").
- Line length for prose (About, empty states, leads) is at most 68ch.
- Letter-spacing is applied with CSS, not baked into strings.
