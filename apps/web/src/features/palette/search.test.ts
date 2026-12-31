import { describe, expect, it } from "vitest";

import { WITCH } from "../../test/fakeEngine.ts";
import { COMMANDS, classItems, exampleItems } from "./paletteItems.ts";
import { type PaletteGroup, type PaletteItem, searchPalette } from "./search.ts";

const EXAMPLES = exampleItems([
  { id: "merc", label: "Mercenary", code: "eJxM", className: "Mercenary", level: 90 },
  { id: "witch", label: "Witch", code: "eJxW", className: "Witch", level: 50 },
]);

const CLASSES = classItems(
  ["Witch", "Mercenary", "Monk", "Ranger"].map((name, id) => ({ ...WITCH, id, name })),
);

const ITEMS: readonly PaletteItem[] = [...COMMANDS, ...EXAMPLES, ...CLASSES];

function labels(groups: readonly PaletteGroup[]): Record<string, string[]> {
  return Object.fromEntries(
    groups.map((group) => [group.name, group.matches.map((match) => match.item.label)]),
  );
}

describe("searchPalette", () => {
  it("lists the commands, the examples and three classes for an empty query", () => {
    expect(labels(searchPalette(ITEMS, "  "))).toEqual({
      Commands: [
        "New build",
        "Import build",
        "Import planner file…",
        "About theory-craft",
        "Parity scoreboard",
        "Keyboard shortcuts",
      ],
      Examples: ["Open example: Mercenary", "Open example: Witch"],
      Classes: ["New Witch build", "New Mercenary build", "New Monk build"],
    });
  });

  it("marks the matched characters of the label", () => {
    const [examples] = searchPalette(ITEMS, "Wi");

    expect(examples?.matches.map(({ item, highlight }) => [item.label, highlight])).toEqual([
      ["Open example: Witch", { start: 14, end: 16 }],
    ]);
  });

  it("ranks a match at a word start above one inside a word", () => {
    const classes = classItems(
      ["Witch", "Chieftain"].map((name, id) => ({ ...WITCH, id, name, ascendancies: [] })),
    );

    expect(labels(searchPalette(classes, "ch"))).toEqual({
      Classes: ["New Chieftain build", "New Witch build"],
    });
  });

  it("matches the context without marking the label", () => {
    const [examples] = searchPalette(ITEMS, "level 90");

    expect(examples?.matches).toEqual([{ item: EXAMPLES[0], highlight: undefined }]);
  });

  it("caps each group at six for a one-character query and lists every match from two", () => {
    const many = classItems(
      Array.from({ length: 8 }, (_, id) => ({ ...WITCH, id, name: `Class${String(id)}` })),
    );

    expect(searchPalette(many, "c")[0]?.matches).toHaveLength(6);
    expect(searchPalette(many, "cl")[0]?.matches).toHaveLength(8);
  });

  it("returns no groups when nothing matches", () => {
    expect(searchPalette(ITEMS, "zzz")).toEqual([]);
  });
});
