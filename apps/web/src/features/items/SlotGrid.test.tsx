import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ParsedItem } from "../../engine/contract.ts";
import type { SlotName } from "../../lib/build/items.ts";
import { ItemArtProvider, itemArt } from "./itemArt.tsx";
import { type SlotContent, SlotGrid } from "./SlotGrid.tsx";

const RING: ParsedItem = {
  kind: "Item",
  rarity: "UNIQUE",
  name: "Andvarius, Gold Ring",
  title: "Andvarius",
  baseName: "Gold Ring",
  base: { type: "Ring", subType: null, tags: ["default", "ring"] },
  quality: null,
  itemLevel: null,
  corrupted: false,
  doubleCorrupted: false,
  mirrored: false,
  sanctified: false,
  lines: [],
};

const CONTENTS: ReadonlyMap<SlotName, SlotContent> = new Map<SlotName, SlotContent>([
  ["Ring 1", { text: "ring", read: RING }],
  ["Belt", { text: "belt", read: { kind: "Unreadable", reason: "NoBase" } }],
  ["Amulet", { text: "amulet", read: undefined }],
]);

function renderGrid(selected?: SlotName) {
  const onSelect = vi.fn<(slot: SlotName) => void>();
  const onUnequip = vi.fn<(slot: SlotName) => void>();
  render(
    <SlotGrid contents={CONTENTS} selected={selected} onSelect={onSelect} onUnequip={onUnequip} />,
  );
  return { onSelect, onUnequip };
}

function slot(name: string | RegExp) {
  return within(screen.getByRole("grid", { name: "Equipped items" })).getByRole("button", { name });
}

describe("SlotGrid", () => {
  it("names each slot by its item and rarity, or as empty, in the in-game order", () => {
    renderGrid("Ring 1");

    const rows = screen.getAllByRole("row");
    expect(rows.map((row) => within(row).getAllByRole("gridcell").length)).toEqual([4, 4, 2, 5, 2]);
    expect(slot("Ring 1, Andvarius, Unique")).toBeVisible();
    expect(slot("Belt, Unreadable item")).toBeVisible();
    expect(slot("Amulet, Reading…")).toBeVisible();
    expect(slot("Life flask, empty")).toBeVisible();
    expect(slot("Off hand set 2, empty")).toBeVisible();
    expect(slot(/^Ring 1/).parentElement).toHaveAttribute("aria-selected", "true");
  });

  it("starts the one tab stop on the selected slot and selects a slot on click", () => {
    const { onSelect } = renderGrid("Ring 1");
    expect(slot(/^Ring 1/)).toHaveAttribute("tabindex", "0");
    expect(slot("Weapon, empty")).toHaveAttribute("tabindex", "-1");

    fireEvent.click(slot("Boots, empty"));

    expect(onSelect).toHaveBeenCalledWith("Boots");
  });

  it.each([
    ["Weapon, empty", "ArrowRight", "Helmet, empty"],
    ["Helmet, empty", "ArrowLeft", "Weapon, empty"],
    ["Amulet, Reading…", "ArrowRight", "Body armour, empty"],
    ["Belt, Unreadable item", "ArrowDown", "Ring 2, empty"],
    ["Ring 2, empty", "ArrowUp", "Gloves, empty"],
    ["Charm 3, empty", "ArrowDown", "Off hand set 2, empty"],
    ["Gloves, empty", "Home", "Weapon, empty"],
    ["Gloves, empty", "End", "Off hand set 2, empty"],
  ])("from %s, %s moves focus to %s", (from, key, to) => {
    renderGrid();
    slot(from).focus();

    fireEvent.keyDown(slot(from), { key });

    expect(slot(to)).toHaveFocus();
    expect(slot(to)).toHaveAttribute("tabindex", "0");
    expect(slot(from)).toHaveAttribute("tabindex", "-1");
  });

  it("keeps focus at the grid's edges", () => {
    renderGrid();
    slot("Weapon, empty").focus();

    fireEvent.keyDown(slot("Weapon, empty"), { key: "ArrowUp" });
    fireEvent.keyDown(slot("Weapon, empty"), { key: "ArrowLeft" });

    expect(slot("Weapon, empty")).toHaveFocus();
  });

  it("Delete unequips a filled slot and does nothing on an empty one", () => {
    const { onUnequip } = renderGrid();

    fireEvent.keyDown(slot("Helmet, empty"), { key: "Delete" });
    fireEvent.keyDown(slot(/^Ring 1/), { key: "Delete" });

    expect(onUnequip.mock.calls).toEqual([["Ring 1"]]);
  });

  it("shows PoB's slot silhouette in asset mode", () => {
    render(
      <ItemArtProvider art={itemArt((name) => `/a/${name}.webp`)}>
        <SlotGrid contents={CONTENTS} selected={undefined} onSelect={vi.fn()} onUnequip={vi.fn()} />
      </ItemArtProvider>,
    );

    expect(slot(/^Ring 1/).querySelector("img")).toHaveAttribute("src", "/a/icon_ring_left.webp");
    expect(slot("Life flask, empty").querySelector("img")).toBeNull();
  });
});
