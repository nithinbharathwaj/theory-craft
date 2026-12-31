import type { ParsedItem } from "../../engine/contract.ts";
import { SLOT_NAMES, type SlotName } from "../../lib/build/items.ts";

type MainHand = (slot: SlotName) => ParsedItem | undefined;

const OFF_HAND_TYPES: ReadonlySet<string> = new Set([
  "Targe",
  "Buckler",
  "Crest Shield",
  "Tower Shield",
  "Focus",
  "Sceptre",
]);

function tagged(item: ParsedItem, tag: string): boolean {
  return item.base?.tags.includes(tag) ?? false;
}

function validOffHand(item: ParsedItem, main: ParsedItem | undefined): boolean {
  const type = item.base?.type;
  const mainType = main?.base?.type;
  if (mainType === "Bow") return type === "Quiver";
  if (main !== undefined && !tagged(main, "onehand")) return false;
  return (
    (type !== undefined && OFF_HAND_TYPES.has(type)) ||
    (tagged(item, "one_hand_weapon") &&
      mainType !== "Wand" &&
      mainType !== "Sceptre" &&
      type !== "Spear")
  );
}

export function isValidForSlot(item: ParsedItem, slot: SlotName, mainHand: MainHand): boolean {
  const type = item.base?.type;
  if (type === undefined) return false;
  switch (slot) {
    case "Helmet":
    case "Body Armour":
    case "Gloves":
    case "Boots":
    case "Amulet":
    case "Belt":
      return type === slot;
    case "Ring 1":
    case "Ring 2":
      return type === "Ring";
    case "Charm 1":
    case "Charm 2":
    case "Charm 3":
      return type === "Charm";
    case "Flask 1":
      return type === "Flask" && item.base?.subType === "Life";
    case "Flask 2":
      return type === "Flask" && item.base?.subType === "Mana";
    case "Weapon 1":
    case "Weapon 1 Swap":
      return tagged(item, "onehand") || tagged(item, "twohand");
    case "Weapon 2":
      return validOffHand(item, mainHand("Weapon 1"));
    case "Weapon 2 Swap":
      return validOffHand(item, mainHand("Weapon 1 Swap"));
    default: {
      const unreachable: never = slot;
      throw new Error(`unknown slot ${String(unreachable)}`);
    }
  }
}

export function validSlots(item: ParsedItem, mainHand: MainHand): SlotName[] {
  return SLOT_NAMES.filter((slot) => isValidForSlot(item, slot, mainHand));
}

export function equipTarget(
  item: ParsedItem,
  mainHand: MainHand,
  isEmpty: (slot: SlotName) => boolean,
  preferred: SlotName | undefined,
): SlotName | undefined {
  const valid = validSlots(item, mainHand);
  if (preferred !== undefined && valid.includes(preferred)) return preferred;
  return valid.find(isEmpty) ?? valid[0];
}
