import { describe, expect, it } from "vitest";

import type { ParsedItem } from "../../engine/contract.ts";
import type { SlotName } from "../../lib/build/items.ts";
import { equipTarget, validSlots } from "./slotRules.ts";

function item(
  type: string,
  tags: readonly string[] = [],
  baseName = "Base",
  subType: string | null = null,
): ParsedItem {
  return {
    kind: "Item",
    rarity: "NORMAL",
    name: baseName,
    title: null,
    baseName,
    base: { type, subType, tags },
    quality: null,
    itemLevel: null,
    corrupted: false,
    doubleCorrupted: false,
    mirrored: false,
    sanctified: false,
    lines: [],
  };
}

const SWORD = item("One Hand Sword", ["onehand", "one_hand_weapon", "sword"]);
const GREATSWORD = item("Two Hand Sword", ["twohand", "two_hand_weapon", "sword"]);
const BOW = item("Bow", ["twohand", "bow"]);
const WAND = item("Wand", ["onehand", "one_hand_weapon"]);
const SPEAR = item("Spear", ["onehand", "one_hand_weapon", "spear"]);
const SHIELD = item("Targe", ["armour", "shield", "targe"]);
const QUIVER = item("Quiver");
const RING = item("Ring");

function holding(held: Partial<Record<SlotName, ParsedItem>>) {
  return (slot: SlotName) => held[slot];
}

const UNARMED = holding({});

describe("validSlots", () => {
  it("puts armour, jewellery and charms in the slots of their type", () => {
    expect(validSlots(item("Helmet"), UNARMED)).toEqual(["Helmet"]);
    expect(validSlots(RING, UNARMED)).toEqual(["Ring 1", "Ring 2"]);
    expect(validSlots(item("Charm"), UNARMED)).toEqual(["Charm 1", "Charm 2", "Charm 3"]);
  });

  it("puts a life flask in Flask 1 and a mana flask in Flask 2, by the base's sub type", () => {
    expect(validSlots(item("Flask", [], "Lesser Life Flask", "Life"), UNARMED)).toEqual([
      "Flask 1",
    ]);
    expect(validSlots(item("Flask", [], "Lesser Mana Flask", "Mana"), UNARMED)).toEqual([
      "Flask 2",
    ]);
    expect(validSlots(item("Flask", [], "Lesser Life Flask"), UNARMED)).toEqual([]);
  });

  it("puts a two-handed weapon in either main hand only", () => {
    expect(validSlots(GREATSWORD, UNARMED)).toEqual(["Weapon 1", "Weapon 1 Swap"]);
  });

  it("puts a one-handed weapon in a main hand or beside an unarmed or one-handed main hand", () => {
    expect(validSlots(SWORD, holding({ "Weapon 1": SWORD }))).toEqual([
      "Weapon 1",
      "Weapon 2",
      "Weapon 1 Swap",
      "Weapon 2 Swap",
    ]);
  });

  it("keeps the off hand empty beside a two-handed weapon in that weapon set only", () => {
    expect(validSlots(SHIELD, holding({ "Weapon 1": GREATSWORD }))).toEqual(["Weapon 2 Swap"]);
    expect(validSlots(SHIELD, holding({ "Weapon 1 Swap": GREATSWORD }))).toEqual(["Weapon 2"]);
  });

  it.each(["Buckler", "Targe", "Crest Shield", "Tower Shield", "Focus", "Sceptre"])(
    "puts a %s in either off hand only",
    (type) => {
      expect(validSlots(item(type), UNARMED)).toEqual(["Weapon 2", "Weapon 2 Swap"]);
    },
  );

  it("puts a quarterstaff or a staff in a main hand only, never an old Shield", () => {
    const quarterstaff = item("Quarterstaff", ["twohand", "two_hand_weapon", "warstaff"]);
    expect(validSlots(quarterstaff, UNARMED)).toEqual(["Weapon 1", "Weapon 1 Swap"]);
    expect(validSlots(item("Staff", ["twohand", "staff"]), UNARMED)).toEqual([
      "Weapon 1",
      "Weapon 1 Swap",
    ]);
    expect(validSlots(item("Shield", ["shield"]), UNARMED)).toEqual([]);
  });

  it("takes only a quiver beside a bow", () => {
    expect(validSlots(QUIVER, holding({ "Weapon 1": BOW, "Weapon 1 Swap": BOW }))).toEqual([
      "Weapon 2",
      "Weapon 2 Swap",
    ]);
    expect(validSlots(QUIVER, UNARMED)).toEqual([]);
  });

  it("takes no one-handed weapon beside a wand, and never a spear in the off hand", () => {
    expect(validSlots(SWORD, holding({ "Weapon 1": WAND }))).not.toContain("Weapon 2");
    expect(validSlots(SPEAR, UNARMED)).toEqual(["Weapon 1", "Weapon 1 Swap"]);
  });

  it("fits a jewel, or an item with no known base, in no equipment slot", () => {
    expect(validSlots(item("Jewel"), UNARMED)).toEqual([]);
    expect(validSlots({ ...RING, base: null }, UNARMED)).toEqual([]);
  });
});

describe("equipTarget", () => {
  it("is the preferred slot when the item fits it", () => {
    expect(equipTarget(RING, UNARMED, () => true, "Ring 2")).toBe("Ring 2");
  });

  it("is the first empty slot the item fits when the preferred one doesn't", () => {
    expect(equipTarget(RING, UNARMED, (slot) => slot === "Ring 2", "Helmet")).toBe("Ring 2");
  });

  it("is the item's first slot when every slot it fits is full", () => {
    expect(equipTarget(RING, UNARMED, () => false, undefined)).toBe("Ring 1");
  });

  it("is nothing for an item that fits no slot", () => {
    expect(equipTarget(item("Jewel"), UNARMED, () => true, undefined)).toBeUndefined();
  });
});
