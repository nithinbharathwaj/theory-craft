import { Gem, Shield, Sparkles } from "lucide-react";
import { type KeyboardEvent, useRef, useState } from "react";

import type { ItemRead } from "../../engine/contract.ts";
import type { SlotName } from "../../lib/build/items.ts";
import { cx } from "../../ui/cx.ts";
import { itemName, rarityClass, rarityWord } from "./ItemCard.tsx";
import { SLOTS, type SlotInfo, useItemArt } from "./itemArt.tsx";
import styles from "./Items.module.css";

const ROWS: readonly (readonly SlotName[])[] = [
  ["Weapon 1", "Helmet", "Weapon 2", "Amulet"],
  ["Body Armour", "Gloves", "Boots", "Belt"],
  ["Ring 1", "Ring 2"],
  ["Flask 1", "Flask 2", "Charm 1", "Charm 2", "Charm 3"],
  ["Weapon 1 Swap", "Weapon 2 Swap"],
];

const ORDER: readonly SlotName[] = ROWS.flat();

export interface SlotContent {
  readonly text: string;
  readonly read: ItemRead | undefined;
}

interface SlotGridProps {
  readonly contents: ReadonlyMap<SlotName, SlotContent>;
  readonly selected: SlotName | undefined;
  readonly onSelect: (slot: SlotName) => void;
  readonly onUnequip: (slot: SlotName) => void;
}

function info(slot: SlotName): SlotInfo {
  const found = SLOTS.find((entry) => entry.name === slot);
  if (found === undefined) throw new Error(`no slot info for ${slot}`);
  return found;
}

function title(content: SlotContent): { readonly name: string; readonly rarity: string } {
  const read = content.read;
  if (read === undefined) return { name: "Reading…", rarity: "" };
  if (read.kind === "Unreadable") return { name: "Unreadable item", rarity: "" };
  return { name: itemName(read), rarity: rarityWord(read.rarity) };
}

function Glyph({ slot }: { readonly slot: SlotName }) {
  const art = useItemArt();
  const icon = art.slotIcon(slot);
  if (icon !== undefined) return <img src={icon} alt="" className={styles.slotIcon} />;
  const Fallback = slot.startsWith("Charm") ? Sparkles : slot.startsWith("Flask") ? Gem : Shield;
  return <Fallback size={24} strokeWidth={1.5} aria-hidden="true" />;
}

function position(slot: SlotName): { readonly row: number; readonly column: number } {
  const row = ROWS.findIndex((names) => names.includes(slot));
  return { row, column: ROWS[row]?.indexOf(slot) ?? 0 };
}

function moved(slot: SlotName, key: string): SlotName | undefined {
  const { row, column } = position(slot);
  const at = (r: number, c: number) => {
    const names = ROWS[r];
    return names === undefined ? undefined : names[Math.min(c, names.length - 1)];
  };
  switch (key) {
    case "ArrowRight":
      return ORDER[ORDER.indexOf(slot) + 1];
    case "ArrowLeft":
      return ORDER[ORDER.indexOf(slot) - 1];
    case "ArrowDown":
      return at(row + 1, column);
    case "ArrowUp":
      return at(row - 1, column);
    case "Home":
      return ORDER[0];
    case "End":
      return ORDER.at(-1);
    default:
      return undefined;
  }
}

export function SlotGrid({ contents, selected, onSelect, onUnequip }: SlotGridProps) {
  const [focused, setFocused] = useState<SlotName>(selected ?? "Weapon 1");
  const cells = useRef(new Map<SlotName, HTMLButtonElement>());

  const keyDown = (slot: SlotName, event: KeyboardEvent) => {
    if (event.key === "Delete" && contents.has(slot)) {
      event.preventDefault();
      onUnequip(slot);
      return;
    }
    const next = moved(slot, event.key);
    if (next === undefined) return;
    event.preventDefault();
    setFocused(next);
    cells.current.get(next)?.focus();
  };

  return (
    <div role="grid" aria-label="Equipped items" className={styles.grid}>
      {ROWS.map((names, row) => (
        <div role="row" key={row} className={styles.gridRow}>
          {names.map((slot) => {
            const content = contents.get(slot);
            const { label } = info(slot);
            const shown = content === undefined ? undefined : title(content);
            const read = content?.read;
            return (
              <div role="gridcell" key={slot} aria-selected={selected === slot}>
                <button
                  type="button"
                  ref={(element) => {
                    if (element === null) cells.current.delete(slot);
                    else cells.current.set(slot, element);
                  }}
                  tabIndex={focused === slot ? 0 : -1}
                  className={cx(
                    styles.slot,
                    content === undefined && styles.slotEmpty,
                    read?.kind === "Item" && rarityClass(read.rarity),
                    selected === slot && styles.slotSelected,
                  )}
                  onFocus={() => {
                    setFocused(slot);
                  }}
                  onClick={() => {
                    onSelect(slot);
                  }}
                  onKeyDown={(event) => {
                    keyDown(slot, event);
                  }}
                >
                  <span className={styles.well}>
                    <Glyph slot={slot} />
                  </span>
                  <span className="visually-hidden">
                    {shown === undefined
                      ? `${label}, empty`
                      : [label, shown.name, shown.rarity].filter((part) => part !== "").join(", ")}
                  </span>
                  <span className={styles.slotLabel} aria-hidden="true">
                    {label}
                  </span>
                  <span className={styles.slotName} aria-hidden="true">
                    {shown?.name ?? "Empty"}
                  </span>
                </button>
              </div>
            );
          })}
        </div>
      ))}
    </div>
  );
}
