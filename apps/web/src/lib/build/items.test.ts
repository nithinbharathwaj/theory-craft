import { describe, expect, it } from "vitest";

import { BuildXmlError } from "../library/characterXml.ts";
import { applyItemEdit, readItems } from "./items.ts";

const BUILD = `<PathOfBuilding2>
  <Tree activeSpec="2">
    <Spec><Sockets><Socket nodeId="1" itemId="1"/></Sockets></Spec>
    <Spec><Sockets><Socket nodeId="2" itemId="3"/><Socket nodeId="3" itemId="0"/></Sockets></Spec>
  </Tree>
  <Items activeItemSet="2">
    <Item id="1">
      Rarity: RARE
      Doom Spiral
      Ruby Ring
      <ModRange id="1" range="0.5"/>
    </Item>
    <Item id="3">Rarity: MAGIC
Cobalt Jewel</Item>
    <ItemSet id="1" title="Leveling"><Slot name="Ring 1" itemId="1"/></ItemSet>
    <ItemSet id="2" title="Endgame">
      <Slot name="Ring 2" itemId="1"/>
      <Slot name="Helmet" itemId="0"/>
      <Slot name="Boots" itemId="9"/>
    </ItemSet>
  </Items>
</PathOfBuilding2>`;

const RING = "Rarity: RARE\nDoom Spiral\nRuby Ring";

describe("readItems", () => {
  it("reads the items, the sets and what the active set equips", () => {
    expect(readItems(BUILD)).toEqual({
      items: [
        { id: 1, text: RING },
        { id: 3, text: "Rarity: MAGIC\nCobalt Jewel" },
      ],
      sets: [
        { id: 1, title: "Leveling" },
        { id: 2, title: "Endgame" },
      ],
      activeSet: 2,
      equipped: new Map([["Ring 2", 1]]),
      socketed: new Set([3]),
    });
  });

  it("falls back to the first set when the active one is missing", () => {
    const items = readItems(BUILD.replace('activeItemSet="2"', 'activeItemSet="7"'));

    expect(items.activeSet).toBe(1);
    expect(items.equipped).toEqual(new Map([["Ring 1", 1]]));
  });

  it("reads slots written straight under Items by older builds", () => {
    const xml =
      '<PathOfBuilding2><Items><Item id="2">x</Item><Slot name="Belt" itemId="2"/></Items></PathOfBuilding2>';

    expect(readItems(xml)).toMatchObject({
      activeSet: undefined,
      equipped: new Map([["Belt", 2]]),
    });
  });

  it("reads a build without an Items section as having no items", () => {
    expect(readItems("<PathOfBuilding2/>")).toEqual({
      items: [],
      sets: [],
      activeSet: undefined,
      equipped: new Map(),
      socketed: new Set(),
    });
  });

  it("rejects text that is not XML", () => {
    expect(() => readItems("<PathOfBuilding2>")).toThrow(BuildXmlError);
  });
});

describe("applyItemEdit", () => {
  it("adds an item after the last one with the next id and equips it in the active set", () => {
    const xml = applyItemEdit(BUILD, {
      kind: "add",
      text: "  Rarity: NORMAL\r\n\r\nIron Ring ",
      slot: "Ring 1",
    });
    const items = readItems(xml);

    expect(items.items.map((item) => item.id)).toEqual([1, 3, 4]);
    expect(items.items[2]?.text).toBe("Rarity: NORMAL\nIron Ring");
    expect(items.equipped).toEqual(
      new Map([
        ["Ring 2", 1],
        ["Ring 1", 4],
      ]),
    );
    expect(readItems(applyItemEdit(xml, { kind: "setActiveSet", id: 1 })).equipped).toEqual(
      new Map([["Ring 1", 1]]),
    );
  });

  it("adds an item without a slot to the list only", () => {
    const items = readItems(applyItemEdit(BUILD, { kind: "add", text: RING, slot: undefined }));

    expect(items.items).toHaveLength(3);
    expect(items.equipped).toEqual(new Map([["Ring 2", 1]]));
  });

  it("creates the Items section and a first set in a build that has none", () => {
    const xml = applyItemEdit("<PathOfBuilding2><Build/></PathOfBuilding2>", {
      kind: "add",
      text: RING,
      slot: "Amulet",
    });

    expect(readItems(xml)).toMatchObject({
      items: [{ id: 1, text: RING }],
      sets: [{ id: 1, title: undefined }],
      activeSet: 1,
      equipped: new Map([["Amulet", 1]]),
    });
  });

  it("keeps characters that XML escapes in the item text", () => {
    const text = "Rarity: UNIQUE\nA <Strange> & Odd Ring\nRuby Ring";
    const xml = applyItemEdit("<PathOfBuilding2/>", { kind: "add", text, slot: undefined });

    expect(readItems(xml).items[0]?.text).toBe(text);
  });

  it("equips an existing item over the one in the slot", () => {
    const items = readItems(
      applyItemEdit(BUILD, { kind: "equip", item: 3, slot: "Ring 2", set: undefined }),
    );

    expect(items.equipped).toEqual(new Map([["Ring 2", 3]]));
  });

  it("refuses to equip an item the build does not have", () => {
    expect(() =>
      applyItemEdit(BUILD, { kind: "equip", item: 9, slot: "Helmet", set: undefined }),
    ).toThrow(BuildXmlError);
  });

  it("unequips a slot and leaves an empty slot alone", () => {
    const xml = applyItemEdit(BUILD, { kind: "unequip", slot: "Ring 2", set: undefined });

    expect(readItems(xml).equipped).toEqual(new Map());
    expect(applyItemEdit(xml, { kind: "unequip", slot: "Belt", set: undefined })).toBe(xml);
  });

  it("equips and unequips in the item set it names, active or not", () => {
    const xml = applyItemEdit(BUILD, { kind: "unequip", slot: "Ring 1", set: 1 });
    const back = applyItemEdit(xml, { kind: "equip", item: 3, slot: "Belt", set: 1 });

    expect(readItems(back).equipped).toEqual(new Map([["Ring 2", 1]]));
    expect(readItems(applyItemEdit(back, { kind: "setActiveSet", id: 1 })).equipped).toEqual(
      new Map([["Belt", 3]]),
    );
    expect(() => applyItemEdit(BUILD, { kind: "unequip", slot: "Belt", set: 9 })).toThrow(
      BuildXmlError,
    );
  });

  it("moves the slots of an older build into a first set when it equips", () => {
    const legacy =
      '<PathOfBuilding2><Items><Item id="2">x</Item><Item id="5">y</Item><Slot name="Belt" itemId="2"/></Items></PathOfBuilding2>';
    const items = readItems(
      applyItemEdit(legacy, { kind: "equip", item: 5, slot: "Boots", set: undefined }),
    );

    expect(items).toMatchObject({
      activeSet: 1,
      equipped: new Map([
        ["Belt", 2],
        ["Boots", 5],
      ]),
    });
  });
});
