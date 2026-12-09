# Screen: Items

Route `/b/:id/items`. View in M4 (imported items, read-only); paste and craft in M5-24.

## Purpose

- **User:** a player comparing gear or planning an upgrade.
- **Question it answers:** "What am I wearing, and would this other item be better?"
- **Leads to:** equipping, replacing or removing an item, judged by the sidebar deltas.

## Hierarchy

1. **The equipped set at a glance:** every slot, filled or empty, by rarity.
2. **The selected item** in full, compared with what it would replace.
3. The rest of the build's items, and the ways to add one (paste, craft).

## Layout

### Wide

```
┌ sidebar ┬───────────────────────────────────────────────────────────────────────────────┐
│         │ ITEMS                      Set [Main ▾]      [Paste item]  [Create item] (M5)  │
│         ├─────────────────────────────┬───────────────────────┬─────────────────────────┤
│         │ EQUIPPED                    │ ALL ITEMS (34)        │  ┌ RARE ─────────────┐  │
│         │ ┌────┐ ┌────┐ ┌────┐ ┌────┐ │ [⌕ Filter ] [Slot ▾]  │  │ Doom Spiral       │  │ ItemCard full
│         │ │Wpn1│ │Helm│ │Off1│ │Amul│ │ ▸ Doom Spiral         │  │ Ruby Ring         │  │
│         │ └────┘ └────┘ └────┘ └────┘ │   Ruby Ring · Ring 1  │  ├───────────────────┤  │
│         │ ┌────┐ ┌────┐ ┌────┐ ┌────┐ │   Hrimnor's Hymn …    │  │ +80 to max Life   │  │
│         │ │Body│ │Glov│ │Boot│ │Belt│ │   …                   │  │ …                 │  │
│         │ └────┘ └────┘ └────┘ └────┘ │                       │  ├───────────────────┤  │
│         │ ┌────┐ ┌────┐               │                       │  │ IF EQUIPPED       │  │
│         │ │Rng1│ │Rng2│  FLASKS CHARMS│                       │  │ Total Life ▲ +40  │  │
│         │ └────┘ └────┘  [L][M] [1][2][3]                     │  └───────────────────┘  │
│         │ WEAPON SET 2 [Wpn][Off]     │                       │  [Equip] [Remove]       │
└─────────┴─────────────────────────────┴───────────────────────┴─────────────────────────┘
```

- **Equipped** (left column): a slot grid in the in-game reading order.
  - Rows: Weapon 1, Helmet, Off hand 1, Amulet; then Body Armour, Gloves, Boots, Belt; then Ring 1,
    Ring 2; then Flasks (Life, Mana) and Charms (1–3); then the Weapon set 2 pair.
  - Each slot is a 72px tile: the slot silhouette (asset `icon_<slot>.png`, or fallback glyph) in a
    48px well, a rarity-coloured 2px bottom rule, and the item name in `caption` (2 lines, ellipsis).
  - Empty slots use the ItemCard `empty` variant.
- **All items** (middle): compact ItemCard rows with a filter, a slot Select and sort (Name, Slot,
  Rarity). Jewels appear here with "Socketed in tree" meta.
- **Detail** (right, 360px): the full ItemCard for the selection. If it is not equipped, the
  `compare` variant shows the item that would be replaced under it, plus an "If equipped" delta list.
  The actions are **Equip** (primary), **Remove** and, in a menu, "Copy item text" and "Delete".

### Medium

Two columns. Equipped stays on the left. The detail opens as a right Drawer (400px) when an item is
selected, and All items sits below Equipped.

### Narrow

- One column. The slot grid becomes 4 columns of 64px tiles.
- All items is a list below it.
- Selecting an item opens the detail as a full-height sheet, with the actions pinned to its bottom.

## Data

| Element | Source | Format |
|---|---|---|
| Item sets, slots, equipped ids | build document | Set names as in the build |
| Item text and parsed mods | build document; `tc-build` item model (M2) | In the game's tooltip order (see ItemCard anatomy) |
| Rarity | item model | Name colour from `rarity.*`, plus the rarity word |
| Mod support | engine diagnostics (`unparsed-mod`) | Unsupported lines tagged "Not supported" |
| Deltas | `Engine.diff(build, {equip: itemId, slot})` | DeltaChips, top 6, then "+N more" |
| Requirements | item model vs character attributes | An unmet requirement line is in `status.warning` with an icon |

## Interaction

- **Hover or focus an item** in All items: the detail pane previews it (it does not move the selection),
  and the sidebar shows deltas for equipping it in its natural slot. Rings ask which ring, defaulting
  to the weaker one by the sum of absolute deltas.
- **Click** selects it.
- **Drag** an item onto a slot equips it, as a convenience. Equip is always reachable through the
  button and the keyboard.
- **Paste** (M5-24): `Ctrl V` anywhere on the screen, or the "Paste item" button, opens a dialog with
  the parsed preview card. If an item is selected, the dialog compares the pasted item with it.
- **Create item** (M5-24): a dialog. Choose the base type (Combobox), then rarity, then
  prefixes and suffixes from the allowed mods with tier selects. The live card preview is on the right.

## States

| State | What shows |
|---|---|
| **Loading** | Slot tile skeletons and list skeletons |
| **Empty build** (no items) | The All items column shows an EmptyState: title "No items yet", body "Paste an item copied from the game or from trade.", action **Paste item** (M5; in M4 the body says "This build has no items."). |
| **Empty slot** | Dashed tile with "Empty" |
| **Error: unreadable item** | The ItemCard error state with the raw text, plus a diagnostic |
| **Error: paste not recognised** | In the paste dialog: "That doesn't look like an item. Copy it in game with Ctrl C while hovering the item." |
| **Partial engine support** | Unsupported mod lines are visible and tagged. The "If equipped" section notes "Some modifiers on this item aren't calculated" with a "Partial" Tag. |
| **Assets missing** | Slot silhouettes and card headers use fallback glyphs and the CSS frame. Layout is identical. |
| **Inactive item set** | Items only in other sets show "Not equipped" Tags |

## Copy

- Title: "Items". Set Select label: "Item set".
- Buttons: "Paste item", "Create item", "Equip", "Remove", "Copy item text", "Delete item…".
- Slot names: "Weapon", "Off hand", "Helmet", "Body armour", "Gloves", "Boots", "Amulet", "Ring 1",
  "Ring 2", "Belt", "Life flask", "Mana flask", "Charm 1", "Charm 2", "Charm 3", "Weapon set 2".
- Compare header: "Replaces {item name}" / "Slot is empty".
- Delta list header: "If equipped".

## Keyboard

| Keys | Action |
|---|---|
| `Tab` | Set Select → actions → slot grid (one tab stop, arrow keys move across the grid) → All items (one stop, `↑`/`↓`) → detail actions |
| `Enter` on a slot or list item | Select it and move focus to the detail heading |
| `E` with an item focused | Equip (ignored in text fields) |
| `Delete` with an equipped slot focused | Unequip (with an undo toast) |
| `Ctrl V` / `⌘ V` | Paste item (M5) |

The slot grid is `role="grid"` with each slot's accessible name built as "{slot}, {item name},
{rarity}" or "{slot}, empty".

## Playwright screenshots

Run in both suites, at 1440×900 unless noted.

| Name | State |
|---|---|
| `items-overview` | Reference fixture, first equipped item selected |
| `items-compare` | Hovering an unequipped ring → compare card and sidebar deltas |
| `items-rarities` | Fixture with one item of each rarity, cards in a 2×3 test page (component story) |
| `items-unsupported` | Item with an unparsed mod |
| `items-empty` | Build with no items |
| `items-paste-dialog` | Paste preview (M5) |
| `items-narrow` | 390×844: slot grid and detail sheet |
