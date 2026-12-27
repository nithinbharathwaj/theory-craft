import { type KeyboardEvent, useId, useRef, useState } from "react";

import type { ItemRarity, ItemRead } from "../../engine/contract.ts";
import { cx } from "../../ui/cx.ts";
import { Tag } from "../../ui/Tag.tsx";
import { itemName, rarityClass } from "./ItemCard.tsx";
import { slotLabel } from "./itemArt.tsx";
import styles from "./Items.module.css";

export interface ListedItem {
  readonly id: number;
  readonly text: string;
  readonly read: ItemRead | undefined;
  readonly slot: string | undefined;
  readonly socketed: boolean;
}

type Show = "all" | "equipped" | "unequipped";
type Sort = "name" | "slot" | "rarity";

const RARITY_ORDER: readonly ItemRarity[] = ["RELIC", "UNIQUE", "RARE", "MAGIC", "NORMAL"];

interface ItemListProps {
  readonly items: readonly ListedItem[];
  readonly selected: number | undefined;
  readonly onSelect: (id: number) => void;
  readonly onPreview: (id: number | undefined) => void;
  readonly onEquip: (id: number) => void;
}

function name(item: ListedItem): string {
  const read = item.read;
  if (read === undefined) return "Reading…";
  return read.kind === "Item" ? itemName(read) : "Unreadable item";
}

function rarityRank(item: ListedItem): number {
  return item.read?.kind === "Item" ? RARITY_ORDER.indexOf(item.read.rarity) : RARITY_ORDER.length;
}

function compare(sort: Sort): (a: ListedItem, b: ListedItem) => number {
  const byName = (a: ListedItem, b: ListedItem) => name(a).localeCompare(name(b));
  switch (sort) {
    case "name":
      return byName;
    case "slot":
      return (a, b) =>
        (a.slot === undefined ? 1 : 0) - (b.slot === undefined ? 1 : 0) ||
        (a.slot ?? "").localeCompare(b.slot ?? "") ||
        byName(a, b);
    case "rarity":
      return (a, b) => rarityRank(a) - rarityRank(b) || byName(a, b);
  }
}

function meta(item: ListedItem): string {
  const base = item.read?.kind === "Item" && item.read.title !== null ? item.read.baseName : "";
  const where = item.slot === undefined ? "" : slotLabel(item.slot);
  return [base, where].filter((part) => part !== "").join(" · ");
}

function shown(items: readonly ListedItem[], filter: string, show: Show): ListedItem[] {
  const needle = filter.trim().toLowerCase();
  return items.filter((item) => {
    const placed = item.slot !== undefined || item.socketed;
    if (show === "equipped" && !placed) return false;
    if (show === "unequipped" && placed) return false;
    return needle === "" || item.text.toLowerCase().includes(needle);
  });
}

export function ItemList({ items, selected, onSelect, onPreview, onEquip }: ItemListProps) {
  const filterId = useId();
  const showId = useId();
  const sortId = useId();
  const [filter, setFilter] = useState("");
  const [show, setShow] = useState<Show>("all");
  const [sort, setSort] = useState<Sort>("slot");
  const [focused, setFocused] = useState(0);
  const rows = useRef(new Map<number, HTMLButtonElement>());
  const list = shown(items, filter, show).toSorted(compare(sort));
  const active = Math.min(focused, Math.max(list.length - 1, 0));

  const keyDown = (index: number, id: number, event: KeyboardEvent) => {
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step !== 0) {
      event.preventDefault();
      const next = Math.min(Math.max(index + step, 0), list.length - 1);
      setFocused(next);
      const target = list[next];
      if (target !== undefined) rows.current.get(target.id)?.focus();
    } else if (event.key === "Enter") {
      event.preventDefault();
      onSelect(id);
    } else if (event.key === "e" || event.key === "E") {
      event.preventDefault();
      onEquip(id);
    }
  };

  return (
    <section className={styles.all} aria-labelledby={`${filterId}-title`}>
      <h2 id={`${filterId}-title`} className={styles.columnTitle}>
        All items ({items.length})
      </h2>
      <div className={styles.listControls}>
        <label htmlFor={filterId} className="visually-hidden">
          Filter items
        </label>
        <input
          id={filterId}
          type="search"
          placeholder="Filter"
          value={filter}
          className={styles.control}
          onChange={(event) => {
            setFilter(event.target.value);
          }}
        />
        <label htmlFor={showId} className="visually-hidden">
          Show
        </label>
        <select
          id={showId}
          value={show}
          className={styles.control}
          onChange={(event) => {
            const value = event.target.value;
            if (value === "all" || value === "equipped" || value === "unequipped") setShow(value);
          }}
        >
          <option value="all">All items</option>
          <option value="equipped">Equipped</option>
          <option value="unequipped">Not equipped</option>
        </select>
        <label htmlFor={sortId} className="visually-hidden">
          Sort by
        </label>
        <select
          id={sortId}
          value={sort}
          className={styles.control}
          onChange={(event) => {
            const value = event.target.value;
            if (value === "name" || value === "slot" || value === "rarity") setSort(value);
          }}
        >
          <option value="slot">Slot</option>
          <option value="name">Name</option>
          <option value="rarity">Rarity</option>
        </select>
      </div>
      {list.length === 0 ? (
        <p className="caption">No items match.</p>
      ) : (
        <ul
          className={styles.itemList}
          onMouseLeave={() => {
            onPreview(undefined);
          }}
        >
          {list.map((item, index) => {
            const read = item.read;
            return (
              <li key={item.id}>
                <button
                  type="button"
                  ref={(element) => {
                    if (element === null) rows.current.delete(item.id);
                    else rows.current.set(item.id, element);
                  }}
                  tabIndex={index === active ? 0 : -1}
                  aria-current={selected === item.id || undefined}
                  className={cx(styles.itemRow, read?.kind === "Item" && rarityClass(read.rarity))}
                  onFocus={() => {
                    setFocused(index);
                    onPreview(item.id);
                  }}
                  onBlur={() => {
                    onPreview(undefined);
                  }}
                  onMouseEnter={() => {
                    onPreview(item.id);
                  }}
                  onClick={() => {
                    onSelect(item.id);
                  }}
                  onKeyDown={(event) => {
                    keyDown(index, item.id, event);
                  }}
                >
                  <span className={styles.itemRowName}>{name(item)}</span>
                  <span className={styles.itemRowMeta}>
                    {meta(item)}
                    {item.socketed && <Tag tone="info">Socketed in tree</Tag>}
                    {item.slot === undefined && !item.socketed && (
                      <Tag tone="info">Not equipped</Tag>
                    )}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
