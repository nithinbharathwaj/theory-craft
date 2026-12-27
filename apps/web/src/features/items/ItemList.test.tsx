import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ParsedItem } from "../../engine/contract.ts";
import { ItemList, type ListedItem } from "./ItemList.tsx";

function parsed(rarity: ParsedItem["rarity"], name: string, title: string | null): ParsedItem {
  return {
    kind: "Item",
    rarity,
    name,
    title,
    baseName: "Ruby Ring",
    base: { type: "Ring", subType: null, tags: ["default", "ring"] },
    quality: null,
    itemLevel: null,
    corrupted: false,
    doubleCorrupted: false,
    mirrored: false,
    sanctified: false,
    lines: [],
  };
}

const ITEMS: readonly ListedItem[] = [
  {
    id: 1,
    text: "ring of doom",
    read: parsed("RARE", "x", "Doom Spiral"),
    slot: "Ring 1",
    socketed: false,
  },
  {
    id: 2,
    text: "amulet",
    read: parsed("MAGIC", "Azure Amulet", null),
    slot: undefined,
    socketed: false,
  },
  {
    id: 3,
    text: "jewel",
    read: parsed("UNIQUE", "x", "Grand Spectrum"),
    slot: undefined,
    socketed: true,
  },
  {
    id: 4,
    text: "odd",
    read: { kind: "Unreadable", reason: "NoBase" },
    slot: undefined,
    socketed: false,
  },
];

function renderList() {
  const props = {
    onSelect: vi.fn<(id: number) => void>(),
    onPreview: vi.fn<(id: number | undefined) => void>(),
    onEquip: vi.fn<(id: number) => void>(),
  };
  render(<ItemList items={ITEMS} selected={2} {...props} />);
  return props;
}

function names() {
  return screen.getAllByRole("listitem").map((item) => item.querySelector("span")?.textContent);
}

describe("ItemList", () => {
  it("lists every item by slot with its base, placement and selection", () => {
    renderList();

    expect(screen.getByRole("heading", { level: 2, name: "All items (4)" })).toBeVisible();
    expect(names()).toEqual(["Doom Spiral", "Azure Amulet", "Grand Spectrum", "Unreadable item"]);
    expect(screen.getByRole("button", { name: /^Doom Spiral/ })).toHaveTextContent(
      "Ruby Ring · Ring 1",
    );
    expect(screen.getByRole("button", { name: /^Grand Spectrum/ })).toHaveTextContent(
      "Socketed in tree",
    );
    expect(screen.getByRole("button", { name: /^Azure Amulet/ })).toHaveTextContent("Not equipped");
    expect(screen.getByRole("button", { name: /^Azure Amulet/ })).toHaveAttribute(
      "aria-current",
      "true",
    );
  });

  it.each([
    ["name", ["Azure Amulet", "Doom Spiral", "Grand Spectrum", "Unreadable item"]],
    ["rarity", ["Grand Spectrum", "Doom Spiral", "Azure Amulet", "Unreadable item"]],
  ])("sorts by %s", (sort, order) => {
    renderList();

    fireEvent.change(screen.getByRole("combobox", { name: "Sort by" }), {
      target: { value: sort },
    });

    expect(names()).toEqual(order);
  });

  it("filters by the item text and by placement", () => {
    renderList();

    fireEvent.change(screen.getByRole("searchbox", { name: "Filter items" }), {
      target: { value: " DOOM " },
    });
    expect(names()).toEqual(["Doom Spiral"]);

    fireEvent.change(screen.getByRole("searchbox", { name: "Filter items" }), {
      target: { value: "" },
    });
    fireEvent.change(screen.getByRole("combobox", { name: "Show" }), {
      target: { value: "unequipped" },
    });
    expect(names()).toEqual(["Azure Amulet", "Unreadable item"]);

    fireEvent.change(screen.getByRole("combobox", { name: "Show" }), {
      target: { value: "equipped" },
    });
    expect(names()).toEqual(["Doom Spiral", "Grand Spectrum"]);

    fireEvent.change(screen.getByRole("searchbox", { name: "Filter items" }), {
      target: { value: "odd" },
    });
    expect(screen.getByText("No items match.")).toBeVisible();
  });

  it("is one tab stop that arrow keys move along, previewing the focused item", () => {
    const { onPreview } = renderList();
    const doom = screen.getByRole("button", { name: /^Doom Spiral/ });
    expect(doom).toHaveAttribute("tabindex", "0");

    doom.focus();
    fireEvent.keyDown(doom, { key: "ArrowDown" });

    const amulet = screen.getByRole("button", { name: /^Azure Amulet/ });
    expect(amulet).toHaveFocus();
    expect(amulet).toHaveAttribute("tabindex", "0");
    expect(doom).toHaveAttribute("tabindex", "-1");
    expect(onPreview.mock.calls.at(-1)).toEqual([2]);
    fireEvent.keyDown(doom, { key: "ArrowUp" });
    expect(doom).toHaveFocus();
  });

  it("selects on click, equips on E and stops previewing when the pointer leaves", () => {
    const { onSelect, onEquip, onPreview } = renderList();
    const amulet = screen.getByRole("button", { name: /^Azure Amulet/ });

    fireEvent.mouseEnter(amulet);
    expect(onPreview).toHaveBeenLastCalledWith(2);
    fireEvent.click(amulet);
    fireEvent.keyDown(amulet, { key: "E" });
    fireEvent.mouseLeave(screen.getByRole("list"));

    expect(onSelect).toHaveBeenCalledWith(2);
    expect(onEquip).toHaveBeenCalledWith(2);
    expect(onPreview).toHaveBeenLastCalledWith(undefined);
  });

  it("selects the focused row on Enter", () => {
    const { onSelect } = renderList();

    fireEvent.keyDown(screen.getByRole("button", { name: /^Azure Amulet/ }), { key: "Enter" });

    expect(onSelect).toHaveBeenCalledExactlyOnceWith(2);
  });
});
