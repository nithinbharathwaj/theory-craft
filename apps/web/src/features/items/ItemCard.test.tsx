import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { ItemRead, ParsedItem } from "../../engine/contract.ts";
import { ItemCard } from "./ItemCard.tsx";
import { ItemArtProvider, itemArt } from "./itemArt.tsx";

const RING: ParsedItem = {
  kind: "Item",
  rarity: "RARE",
  name: "Doom Spiral, Ruby Ring",
  title: "Doom Spiral",
  baseName: "Ruby Ring",
  base: { type: "Ring", subType: null, tags: ["default", "ring"] },
  quality: 5,
  itemLevel: 80,
  corrupted: true,
  doubleCorrupted: false,
  mirrored: false,
  sanctified: false,
  lines: [
    { section: "Explicit", text: "+20 to maximum Life", flags: ["crafted"], supported: true },
    { section: "Implicit", text: "+8% to Fire Resistance", flags: ["implicit"], supported: true },
    { section: "Rune", text: "+5% to Cold Resistance", flags: ["rune"], supported: true },
    { section: "Explicit", text: "Grants a sense of doom", flags: [], supported: false },
  ],
};

function sections() {
  return screen.getAllByRole("list").map((list) =>
    within(list)
      .getAllByRole("listitem")
      .map((item) => item.textContent),
  );
}

describe("ItemCard", () => {
  it("shows a rare's rarity, name and base, then its sections in tooltip order", () => {
    render(<ItemCard read={RING} text="" />);

    expect(screen.getByText("Rare")).toBeVisible();
    expect(screen.getByRole("heading", { level: 2, name: "Doom Spiral" })).toBeVisible();
    expect(screen.getByText("Ruby Ring")).toBeVisible();
    expect(sections()).toEqual([
      ["Quality: +5%", "Item Level: 80"],
      ["+5% to Cold Resistance"],
      ["+8% to Fire Resistance"],
      ["+20 to maximum Life (crafted)", "Grants a sense of doomNot supported"],
      ["Corrupted"],
    ]);
    expect(screen.getAllByRole("separator")).toHaveLength(4);
  });

  it("names a magic item by its name line alone, hides a zero quality and says it was corrupted twice", () => {
    const magic: ItemRead = {
      ...RING,
      rarity: "MAGIC",
      name: "Ruby Ring of the Whale",
      title: null,
      quality: 0,
      itemLevel: null,
      doubleCorrupted: true,
      lines: [],
    };
    render(<ItemCard read={magic} text="" />);

    expect(screen.getByRole("heading", { level: 2, name: "Ruby Ring of the Whale" })).toBeVisible();
    expect(screen.queryByText("Ruby Ring")).not.toBeInTheDocument();
    expect(sections()).toEqual([["Twice Corrupted"]]);
  });

  it("shows text the engine could not read as an unreadable item with the reason and raw text", () => {
    render(<ItemCard read={{ kind: "Unreadable", reason: "NoBase" }} text={"Rarity: Rare\nOdd"} />);

    expect(screen.getByRole("heading", { level: 2, name: "Unreadable item" })).toBeVisible();
    expect(screen.getByText("No line names an item base in the game data.")).toBeVisible();
    expect(screen.getByText(/Rarity: Rare\s+Odd/)).toBeVisible();
  });

  it("shows a busy card while the item is being read", () => {
    render(<ItemCard read={undefined} text="" />);

    expect(screen.getByRole("article")).toHaveAttribute("aria-busy", "true");
  });

  it("frames the header and separators with the rarity's art when the asset package has it", () => {
    const art = itemArt((name) => `/assets/${name}.webp`);
    render(
      <ItemArtProvider art={art}>
        <ItemCard read={RING} text="" />
      </ItemArtProvider>,
    );

    const header = screen.getByRole("heading", { level: 2 }).parentElement;
    expect(header?.style.backgroundImage).toBe(
      'url("/assets/itemsheaderrareleft.webp"), url("/assets/itemsheaderrareright.webp"), url("/assets/itemsheaderraremiddle.webp")',
    );
    expect(screen.getAllByRole("separator")[0]?.style.backgroundImage).toBe(
      'url("/assets/itemsseparatorrare.webp")',
    );
  });
});

describe("itemArt", () => {
  it("names PoB's header, separator and slot images and falls back when one is missing", () => {
    const art = itemArt((name) => (name === "itemsheaderfoilright" ? undefined : name));

    expect(art.header("UNIQUE")).toEqual({
      left: "itemsheaderuniqueleft",
      middle: "itemsheaderuniquemiddle",
      right: "itemsheaderuniqueright",
    });
    expect(art.header("RELIC")).toBeUndefined();
    expect(art.separator("NORMAL")).toBe("itemsseparatorwhite");
    expect(art.slotIcon("Ring 1")).toBe("icon_ring_left");
    expect(art.slotIcon("Flask 1")).toBeUndefined();
  });
});
