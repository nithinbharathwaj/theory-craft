import { BuildXmlError } from "../library/characterXml.ts";

export const SLOT_NAMES = [
  "Weapon 1",
  "Helmet",
  "Weapon 2",
  "Amulet",
  "Body Armour",
  "Gloves",
  "Boots",
  "Belt",
  "Ring 1",
  "Ring 2",
  "Flask 1",
  "Flask 2",
  "Charm 1",
  "Charm 2",
  "Charm 3",
  "Weapon 1 Swap",
  "Weapon 2 Swap",
] as const;

export type SlotName = (typeof SLOT_NAMES)[number];

export interface BuildItem {
  readonly id: number;
  readonly text: string;
}

export interface ItemSet {
  readonly id: number;
  readonly title: string | undefined;
}

export interface BuildItems {
  readonly items: readonly BuildItem[];
  readonly sets: readonly ItemSet[];
  readonly activeSet: number | undefined;
  readonly equipped: ReadonlyMap<string, number>;
  readonly socketed: ReadonlySet<number>;
}

export type ItemEdit =
  | { readonly kind: "add"; readonly text: string; readonly slot: SlotName | undefined }
  | {
      readonly kind: "equip";
      readonly item: number;
      readonly slot: SlotName;
      readonly set: number | undefined;
    }
  | { readonly kind: "unequip"; readonly slot: SlotName; readonly set: number | undefined }
  | { readonly kind: "setActiveSet"; readonly id: number };

const EMPTY_SLOT = 0;

function parse(xml: string): XMLDocument {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  if (doc.getElementsByTagName("parsererror").length > 0) {
    throw new BuildXmlError("the build XML does not parse");
  }
  return doc;
}

function children(parent: Element, name: string): Element[] {
  return Array.from(parent.children).filter((child) => child.tagName === name);
}

function id(element: Element, name: string): number | undefined {
  const value = Number(element.getAttribute(name) ?? "");
  return Number.isInteger(value) && value > 0 ? value : undefined;
}

function itemText(element: Element): string {
  const raw = Array.from(element.childNodes)
    .filter((node) => node.nodeType === Node.TEXT_NODE || node.nodeType === Node.CDATA_SECTION_NODE)
    .map((node) => node.textContent ?? "")
    .join("");
  return normaliseItemText(raw);
}

export function normaliseItemText(text: string): string {
  return text
    .split(/\r\n|\r|\n/)
    .map((line) => line.trim())
    .filter((line) => line !== "")
    .join("\n");
}

function activeSetElement(items: Element): Element | undefined {
  const sets = children(items, "ItemSet");
  const requested = id(items, "activeItemSet") ?? 1;
  return sets.find((set) => id(set, "id") === requested) ?? sets[0];
}

function slotsOf(items: Element): Element[] {
  const set = activeSetElement(items);
  return children(set ?? items, "Slot");
}

function socketedItems(root: Element): Set<number> {
  const tree = children(root, "Tree")[0];
  if (tree === undefined) return new Set();
  const specs = children(tree, "Spec");
  const spec = specs[(id(tree, "activeSpec") ?? 1) - 1] ?? specs[0];
  const sockets =
    spec === undefined ? [] : children(spec, "Sockets").flatMap((s) => children(s, "Socket"));
  return new Set(sockets.flatMap((socket) => id(socket, "itemId") ?? []));
}

export function readItems(xml: string): BuildItems {
  const root = parse(xml).documentElement;
  const items = children(root, "Items")[0];
  const socketed = socketedItems(root);
  if (items === undefined) {
    return { items: [], sets: [], activeSet: undefined, equipped: new Map(), socketed };
  }
  const list = children(items, "Item").flatMap((element) => {
    const itemId = id(element, "id");
    return itemId === undefined ? [] : [{ id: itemId, text: itemText(element) }];
  });
  const known = new Set(list.map((item) => item.id));
  const sets = children(items, "ItemSet").flatMap((element) => {
    const setId = id(element, "id");
    const title = element.getAttribute("title")?.trim();
    return setId === undefined ? [] : [{ id: setId, title: title === "" ? undefined : title }];
  });
  const active = activeSetElement(items);
  const equipped = new Map<string, number>();
  for (const slot of slotsOf(items)) {
    const name = slot.getAttribute("name");
    const itemId = id(slot, "itemId");
    if (name !== null && itemId !== undefined && known.has(itemId)) equipped.set(name, itemId);
  }
  return {
    items: list,
    sets,
    activeSet: active === undefined ? undefined : id(active, "id"),
    equipped,
    socketed: new Set([...socketed].filter((itemId) => known.has(itemId))),
  };
}

function itemsElement(doc: XMLDocument): Element {
  const root = doc.documentElement;
  const found = children(root, "Items")[0];
  if (found !== undefined) return found;
  const created = doc.createElement("Items");
  created.setAttribute("activeItemSet", "1");
  root.append(created);
  return created;
}

function ensureActiveSet(doc: XMLDocument, items: Element): Element {
  const found = activeSetElement(items);
  if (found !== undefined) return found;
  const set = doc.createElement("ItemSet");
  set.setAttribute("id", "1");
  set.append(...children(items, "Slot"));
  items.append(set);
  items.setAttribute("activeItemSet", "1");
  return set;
}

function targetSet(doc: XMLDocument, items: Element, setId: number | undefined): Element {
  if (setId === undefined) return ensureActiveSet(doc, items);
  const found = children(items, "ItemSet").find((set) => id(set, "id") === setId);
  if (found === undefined) throw new BuildXmlError(`the build has no item set ${String(setId)}`);
  return found;
}

function setSlot(
  doc: XMLDocument,
  items: Element,
  slot: SlotName,
  itemId: number,
  setId?: number,
): void {
  const set = targetSet(doc, items, setId);
  const found = children(set, "Slot").find((element) => element.getAttribute("name") === slot);
  if (found !== undefined) {
    found.setAttribute("itemId", String(itemId));
    return;
  }
  if (itemId === EMPTY_SLOT) return;
  const created = doc.createElement("Slot");
  created.setAttribute("name", slot);
  created.setAttribute("itemId", String(itemId));
  set.append(created);
}

function addItem(doc: XMLDocument, items: Element, text: string): number {
  const existing = children(items, "Item");
  const next = Math.max(0, ...existing.map((element) => id(element, "id") ?? 0)) + 1;
  const element = doc.createElement("Item");
  element.setAttribute("id", String(next));
  element.textContent = normaliseItemText(text);
  const last = existing.at(-1);
  if (last === undefined) items.prepend(element);
  else last.after(element);
  return next;
}

function hasItem(items: Element, itemId: number): boolean {
  return children(items, "Item").some((element) => id(element, "id") === itemId);
}

export function applyItemEdit(xml: string, edit: ItemEdit): string {
  const doc = parse(xml);
  const items = itemsElement(doc);
  switch (edit.kind) {
    case "add": {
      const itemId = addItem(doc, items, edit.text);
      if (edit.slot !== undefined) setSlot(doc, items, edit.slot, itemId);
      break;
    }
    case "equip":
      if (!hasItem(items, edit.item))
        throw new BuildXmlError(`the build has no item ${String(edit.item)}`);
      setSlot(doc, items, edit.slot, edit.item, edit.set);
      break;
    case "unequip":
      setSlot(doc, items, edit.slot, EMPTY_SLOT, edit.set);
      break;
    case "setActiveSet":
      items.setAttribute("activeItemSet", String(edit.id));
      break;
    default: {
      const unreachable: never = edit;
      throw new Error(`unknown item edit ${JSON.stringify(unreachable)}`);
    }
  }
  return new XMLSerializer().serializeToString(doc);
}
