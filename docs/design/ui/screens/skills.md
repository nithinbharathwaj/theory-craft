# Screen: Skills

Route `/b/:id/skills`. View in M4 (imported gems); editing in M5-25.

## Purpose

- **User:** a player choosing skills and supports.
- **Question it answers:** "What skills does this build use, how are they supported, and which one
  is the main skill?"
- **Leads to:** setting the main skill, enabling or disabling gems, adding or replacing supports,
  and judging each change by the sidebar.

## Hierarchy

1. **Skill list:** every skill with its supports in one compact line, and the main skill marked.
2. **The selected skill:** its gems in full, plus the Spirit it reserves.
3. Skill sets and options.

## Layout

### Wide

```
┌ sidebar ┬───────────────────────────────────────────────────────────────────────────────┐
│         │ SKILLS                         Skill set [Main ▾]           [Add skill] (M5)   │
│         ├───────────────────────────────────┬───────────────────────────────────────────┤
│         │ ★ Lightning Arrow           20/20 │ LIGHTNING ARROW               ★ Main skill │
│         │   ◆◆◆◆ 4 supports                 │ [◆ Lightning Arrow   20/20  ★]            │ GemChips
│         │ ○ Herald of Thunder    30 Spirit  │ [◇ Lightning Infusion  20/0 ]             │
│         │   ◆◆ 2 supports                   │ [◇ Fork               20/0  ]             │
│         │ ○ Wind Dancer          30 Spirit  │ [+ Add support]                  (M5)     │
│         │   …                               │ ─────────────────────────────────────────  │
│         │                                   │ Enabled ☑  Include in Full DPS ☑  Count 1  │
│         │   skill list 360px                │ Reserves — · Cost 12 Mana                  │
└─────────┴───────────────────────────────────┴───────────────────────────────────────────┘
```

- **Skill list** (left, 360px): one row per skill (socket group). The row shows:
  - the main-skill star (or an empty circle);
  - the active gem's GemChip in compact form (icon, name, level/quality);
  - a second line with up to 6 support icons and "4 supports", in `caption`;
  - on the right, Spirit reserved or the cost in `caption`, tabular.
  - A disabled skill uses the GemChip disabled treatment and the Tag "Off".
- **Detail** (right):
  - The heading is the skill name in `display-panel`, with a "Main skill" toggle button (star).
  - The gems are listed as full GemChips, the active gem first, then the supports.
  - Then come options: "Enabled", "Include in Full DPS", "Count" (Number input) and the skill part
    Select where the skill has parts.
  - Last is a summary line: Spirit reserved, cost, and "Calculated as {skill part}".
- **Gem tooltip** (hover or focus a chip): the gem card. It has a header in `rarity.gem`, tags in
  `caption`, level and quality, then the stats in `mod.explicit`, any requirements, and a note when the
  gem is not supported by the engine.

### Medium

The list and the detail stack. Selecting a skill scrolls its detail into view below the list, which
collapses to 50% height.

### Narrow

The list is full width. Selecting a skill opens the detail as a full-height sheet.

## Data

| Element | Source |
|---|---|
| Skill sets, groups, gems (name, level, quality, enabled, count) | build document |
| Gem data (tags, colour attribute, icon id) | `tc-data` gems |
| Main skill and skill part | build document; drives `CalcResult` offence |
| Spirit reserved and cost per group | `CalcResult` per-skill output (M3+) |
| Support compatibility | `tc-data` gem tags (M5); incompatible supports get the Tag "Doesn't apply" |
| Deltas | `Engine.diff(build, {toggleGem | setMainSkill | addSupport})` |

## States

| State | What shows |
|---|---|
| **Loading** | List skeletons (6 rows) and detail skeletons |
| **Empty** (no skills) | EmptyState: title "No skills yet", body "Add a skill gem to start." (M5) / "This build has no skills." (M4) |
| **No main skill** | A warning Banner above the list: "Choose a main skill to calculate damage." Each row has a "Set as main" button. |
| **Error: unknown gem** | GemChip error state, plus an `unknown-gem` diagnostic |
| **Partial engine support** | A skill whose mechanics aren't fully calculated (for example triggers) gets the "Partial" Tag on its list row and a Banner in the detail: "Damage for this skill is approximate: {mechanic} isn't calculated yet." with a link to the diagnostic. |
| **Assets missing** | Gem icons become attribute-tinted hexagon glyphs; nothing else changes |
| **Disabled gem** | Struck through, "Off" Tag, still focusable |

## Copy

- Title: "Skills". "Skill set", "Add skill", "Add support", "Main skill", "Set as main", "Enabled",
  "Include in Full DPS", "Count", "Skill part".
- Row meta: "{n} supports", "{n} Spirit", "Cost {n} Mana".
- Tags: "Off", "Doesn't apply", "Partial".

## Keyboard

| Keys | Action |
|---|---|
| `Tab` | Skill set → actions → skill list (one stop, `↑`/`↓`) → detail chips (one stop, `←`/`→`) → options |
| `Enter` on a list row | Select it and move focus to the detail heading |
| `M` with a row focused | Set as main skill |
| `Space` on a gem chip | Toggle enabled (with an undo toast) |
| `Delete` on a support chip | Remove support (M5, undo toast) |

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `skills-overview` | 1440×900 | Reference fixture, main skill selected (both suites) |
| `skills-gem-tooltip` | 1440×900 | Tooltip on a support (both) |
| `skills-disabled-gem` | 1440×900 | A disabled support (fallback) |
| `skills-no-main` | 1440×900 | Warning banner (fallback) |
| `skills-partial` | 1440×900 | Unsupported trigger skill (fallback) |
| `skills-narrow` | 390×844 | List, and detail sheet (both) |
