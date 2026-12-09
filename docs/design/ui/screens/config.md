# Screen: Config

Route `/b/:id/config`. Ships in M5-26. It is driven by the option metadata ported from PoB's
`Modules/ConfigOptions.lua` (M5-22), so the options and their wording match PoB.

## Purpose

- **User:** a player setting the combat situation the numbers assume (enemy, buffs, charges,
  conditions).
- **Question it answers:** "Under what assumptions are my stats calculated, and what if they change?"
- **Leads to:** changing an assumption and seeing its effect in the sidebar.

## Hierarchy

1. **What is changed from the defaults.** This is what makes these numbers differ from a fresh build.
2. The options relevant to this build, in PoB's sections.
3. Everything else, behind "Show all options".

## Layout

### Wide

```
┌ sidebar ┬───────────────────────────────────────────────────────────────────────────────┐
│         │ CONFIGURATION       [⌕ Find an option      ]  ☐ Changed only   ☐ Show all     │
│         │ 4 options changed from the defaults · Reset all…                              │
│         ├──────────────────────────────────────┬────────────────────────────────────────┤
│         │ GENERAL                            ⌄ │ ENEMY STATS                          ⌄ │ Panels, 2-col masonry
│         │ Character level            [ 92 ]    │ Enemy level              [ 83 ] ●      │
│         │ Resistance penalty  [Act 10 −60% ▾] │ Enemy is a boss   [Pinnacle boss ▾] ● │
│         │ SKILL OPTIONS                      ⌄ │ Enemy physical damage reduction [ 0 ] │
│         │ …                                    │ FOR EFFECTIVE DPS                    ⌄ │
│         │ WHEN IN COMBAT                     ⌄ │ Enemy is Shocked               ☑  ●   │
│         │ Are you always on full Life?  ☐      │ …                                      │
│         │ Number of Frenzy Charges   [ 3 ] ●   │ CUSTOM MODIFIERS                     ⌄ │
│         │                                      │ [ textarea, one mod per line ]         │
└─────────┴──────────────────────────────────────┴────────────────────────────────────────┘
```

- Sections are collapsible Panels in PoB's order: General, Skill options, When in combat, For
  effective DPS, Enemy stats, Custom modifiers.
- Two columns at wide widths, filled as masonry (shortest column first) without reordering sections
  within a column.
- **Each option row** (36px):
  - the label (PoB's text) and an optional help icon whose tooltip carries PoB's tooltip text;
  - the control on the right: Checkbox, Number input (with Slider for bounded ranges), Select or text;
  - a "changed" marker: a 6px `gold.300` dot with the visually hidden text "changed from the default";
  - on hover or focus, a reset icon button "Reset to default ({value})".
- A summary line under the title counts changed options, and "Reset all…" opens a confirm dialog.
- **Relevance:** by default only the options PoB would show for this build are visible (its `ifSkill`,
  `ifFlag` and similar metadata). "Show all" reveals the rest at 70% opacity with the note "Doesn't
  affect this build".

### Medium

One column. The filters wrap under the title.

### Narrow

One column. Sections are collapsed by default except "Changed" (a virtual section that lists only
changed options, shown first). Controls go below their labels when the label exceeds 60% of the width.

## Data

| Element | Source |
|---|---|
| Options, types, defaults, ranges, help text, relevance rules | M5-22 metadata (data port of `ConfigOptions.lua`) |
| Current values | build document `<Config>` |
| Effect | Recalculate on change (debounced 250ms for typing in number fields) |
| Custom modifiers | Parsed by the engine's mod parser; each line gets a parse result |

## States

| State | What shows |
|---|---|
| **Loading** | Panel skeletons |
| **Empty search** | "No options match “{q}”." with a **Clear search** button |
| **Changed only, none changed** | "Everything is at its default." |
| **Error: value out of range** | Input error state: "Enter a number from 1 to 100." The value is not applied. |
| **Error: custom modifier not understood** | That line shows the `mod.unsupported` colour and the "Not supported" Tag under the textarea. The rest still apply. A diagnostic is logged. |
| **Partial engine support** | Options whose effect the engine doesn't calculate yet are shown with the "Partial" Tag and the tooltip "Changing this doesn't affect the numbers yet." They are never hidden, so imported values stay visible. |
| **Assets missing** | No change |

## Copy

- Title: "Configuration". Search placeholder: "Find an option". Toggles: "Changed only", "Show all
  options".
- Summary: "{n} options changed from the defaults" / "All options at their defaults". "Reset all…".
- The reset dialog says "Reset all {n} options to their defaults?" with the buttons **Reset all**
  (danger) and **Cancel**.
- Option labels and help text come from PoB metadata verbatim, apart from sentence-casing the section names.

## Keyboard

| Keys | Action |
|---|---|
| `Tab` | Search → toggles → Reset all → each section header → its controls in order |
| `Enter` on a section header | Collapse or expand it |
| `Ctrl Backspace` on a focused control | Reset that option to its default |
| `/` | Focus search |

Every control has a programmatic label equal to the visible label. The help text is linked with
`aria-describedby`.

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `config-default` | 1440×900 | Reference fixture |
| `config-changed-only` | 1440×900 | 4 changed options |
| `config-show-all` | 1440×900 | Irrelevant options at 70% |
| `config-errors` | 1440×900 | Out-of-range number and an unparsed custom mod |
| `config-narrow` | 390×844 | Changed section first |
