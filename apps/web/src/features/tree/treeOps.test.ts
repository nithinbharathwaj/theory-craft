import { describe, expect, it } from "vitest";

import type { TreeOp } from "../../engine/contract.ts";
import { type NodeKind, type TreeNode, buildTreeModel } from "./render/model.ts";
import { WITCH } from "../../test/fakeEngine.ts";
import { TreeXmlError, applyTreeOps, readSpecClass, setAscendancy } from "./treeOps.ts";

function node(id: number, kind: NodeKind, variants: readonly number[] = []): TreeNode {
  return {
    id,
    position: { x: id, y: 0 },
    kind,
    hasEffectArt: false,
    group: 1,
    name: `Node ${String(id)}`,
    ascendancy: null,
    art: { icon: null, overlay: null, effect: null },
    unlockConstraint: [],
    classes: [],
    variants: variants.map((effectId) => ({ effectId, name: null, stats: [] })),
    variantRequirement: null,
    stats: [],
  };
}

const MODEL = buildTreeModel(
  [
    node(1, "classStart"),
    node(2, "small"),
    node(3, "small"),
    node(4, "attribute"),
    node(5, "notable", [50, 51]),
  ],
  [],
);

function build(spec: string, extra = ""): string {
  return [
    '<?xml version="1.0" encoding="UTF-8"?>',
    "<PathOfBuilding2>",
    `<Tree activeSpec="1">${spec}${extra}</Tree>`,
    "</PathOfBuilding2>",
  ].join("\n");
}

function specOf(xml: string, index = 0): Element {
  const spec = new DOMParser()
    .parseFromString(xml, "application/xml")
    .getElementsByTagName("Spec")
    .item(index);
  if (spec === null) throw new Error("no spec");
  return spec;
}

function overrides(xml: string): string[] {
  return Array.from(specOf(xml).getElementsByTagName("VariantOverride"), (o) =>
    [o.getAttribute("nodeId"), o.getAttribute("effectId")].join(":"),
  );
}

function attributeList(xml: string, list: string): string | null {
  return specOf(xml).getElementsByTagName("AttributeOverride").item(0)?.getAttribute(list) ?? null;
}

const alloc = (id: number): TreeOp => ({ op: "alloc", node_id: id });
const dealloc = (id: number): TreeOp => ({ op: "dealloc", node_id: id });

describe("applyTreeOps", () => {
  it("appends allocated nodes to the node list in op order and keeps the XML declaration", () => {
    const xml = build('<Spec nodes="1"><Overrides/></Spec>');

    const out = applyTreeOps(xml, [alloc(3), alloc(2)], MODEL);

    expect(specOf(out).getAttribute("nodes")).toBe("1,3,2");
    expect(out.startsWith('<?xml version="1.0" encoding="UTF-8"?>')).toBe(true);
  });

  it("edits only the active spec, clamping the requested index to the last spec", () => {
    const xml = build('<Spec nodes="1"/><Spec nodes="1"/>').replace(
      'activeSpec="1"',
      'activeSpec="7"',
    );

    const out = applyTreeOps(xml, [alloc(2)], MODEL);

    expect(specOf(out, 0).getAttribute("nodes")).toBe("1");
    expect(specOf(out, 1).getAttribute("nodes")).toBe("1,2");
  });

  it("takes an allocated node out of its weapon set", () => {
    const xml = build('<Spec nodes="1"><WeaponSet1 nodes="2,3"/></Spec>');

    const out = applyTreeOps(xml, [alloc(2)], MODEL);

    expect(specOf(out).getElementsByTagName("WeaponSet1").item(0)?.getAttribute("nodes")).toBe("3");
  });

  it("gives an allocated attribute node Strength, creating the overrides it needs", () => {
    const xml = build('<Spec nodes="1"/>');

    const out = applyTreeOps(xml, [alloc(4)], MODEL);

    expect(attributeList(out, "strNodes")).toBe("4");
  });

  it("moves a stale attribute choice of an allocated attribute node to Strength", () => {
    const xml = build(
      '<Spec nodes="1"><Overrides><AttributeOverride dexNodes="4" intNodes="" strNodes="9"/></Overrides></Spec>',
    );

    const out = applyTreeOps(xml, [alloc(4)], MODEL);

    expect([attributeList(out, "strNodes"), attributeList(out, "dexNodes")]).toEqual(["9,4", ""]);
  });

  it.each([
    ["no choice", "", ["5:50"]],
    [
      "a choice of an effect it lacks",
      '<VariantOverride effectId="99" nodeId="5"/>',
      ["5:99", "5:50"],
    ],
    ["a valid choice", '<VariantOverride effectId="51" nodeId="5"/>', ["5:51"]],
  ])(
    "an allocated variant node with %s gets the first variant only when it lacks a valid one",
    (_, existing, want) => {
      const xml = build(`<Spec nodes="1"><Overrides>${existing}</Overrides></Spec>`);

      expect(overrides(applyTreeOps(xml, [alloc(5)], MODEL))).toEqual(want);
    },
  );

  it("deallocation removes the node, its weapon set, variant choices and attribute choice", () => {
    const xml = build(
      [
        '<Spec nodes="1,4,5,2">',
        '<WeaponSet2 nodes="2"/>',
        "<Overrides>",
        '<VariantOverride effectId="51" nodeId="5"/>',
        '<AttributeOverride dexNodes="" intNodes="4" strNodes=""/>',
        "</Overrides>",
        "</Spec>",
      ].join(""),
    );

    const out = applyTreeOps(xml, [dealloc(2), dealloc(5), dealloc(4)], MODEL);

    expect(specOf(out).getAttribute("nodes")).toBe("1");
    expect(specOf(out).getElementsByTagName("WeaponSet2").item(0)?.getAttribute("nodes")).toBe("");
    expect(overrides(out)).toEqual([]);
    expect(attributeList(out, "intNodes")).toBe("");
  });

  it("set_variant replaces every choice of the node with the new one", () => {
    const xml = build(
      '<Spec nodes="1,5"><Overrides><VariantOverride effectId="50" nodeId="5"/><VariantOverride effectId="99" nodeId="5"/></Overrides></Spec>',
    );

    const out = applyTreeOps(xml, [{ op: "set_variant", node_id: 5, effect_id: 51 }], MODEL);

    expect(overrides(out)).toEqual(["5:51"]);
  });

  it.each([
    ["XML that does not parse", "<PathOfBuilding2>", [alloc(2)]],
    ["a build without a spec", build(""), [alloc(2)]],
    ["a node the tree lacks", build('<Spec nodes="1"/>'), [alloc(77)]],
    ["an allocated node allocated again", build('<Spec nodes="1,2"/>'), [alloc(2)]],
    ["an unallocated node deallocated", build('<Spec nodes="1"/>'), [dealloc(2)]],
    [
      "a variant the node lacks",
      build('<Spec nodes="1,5"/>'),
      [{ op: "set_variant", node_id: 5, effect_id: 7 } as const],
    ],
  ])("rejects %s with TreeXmlError", (_, xml, ops) => {
    expect(() => applyTreeOps(xml, ops, MODEL)).toThrow(TreeXmlError);
  });
});

describe("readSpecClass", () => {
  it.each([
    ['classInternalId="1" ascendancyInternalId="Witch2"', { classId: 1, ascendancy: "Witch2" }],
    ['classInternalId="1" ascendancyInternalId=""', { classId: 1, ascendancy: null }],
  ])("reads the active spec's %s", (attributes, want) => {
    expect(readSpecClass(build(`<Spec ${attributes} nodes=""/>`))).toEqual(want);
  });

  it("rejects a spec without a class with TreeXmlError", () => {
    expect(() => readSpecClass(build('<Spec nodes=""/>'))).toThrow(TreeXmlError);
  });
});

describe("setAscendancy", () => {
  const ascendancyNode = (id: number, kind: NodeKind, ascendancy: string): TreeNode => ({
    ...node(id, kind),
    ascendancy,
  });
  const model = buildTreeModel(
    [
      node(54447, "classStart"),
      node(2, "small"),
      ascendancyNode(32699, "ascendancyStart", "Infernalist"),
      ascendancyNode(11, "ascendancyNotable", "Infernalist"),
      ascendancyNode(59822, "ascendancyStart", "Blood Mage"),
    ],
    [],
  );
  const infernalist = [
    '<Build ascendClassName="Infernalist"/>',
    '<Tree activeSpec="1"><Spec classInternalId="1" ascendClassId="1" ascendancyInternalId="Witch1" nodes="54447,2,32699,11">',
    '<WeaponSet1 nodes="11"/><Overrides><VariantOverride effectId="5" nodeId="11"/></Overrides>',
    "</Spec></Tree>",
  ].join("");
  const xml = `<PathOfBuilding2>${infernalist}</PathOfBuilding2>`;

  function read(out: string) {
    const doc = new DOMParser().parseFromString(out, "application/xml");
    const spec = doc.getElementsByTagName("Spec").item(0);
    return {
      name: doc.getElementsByTagName("Build").item(0)?.getAttribute("ascendClassName"),
      id: spec?.getAttribute("ascendClassId"),
      internalId: spec?.getAttribute("ascendancyInternalId"),
      nodes: spec?.getAttribute("nodes"),
      weaponSet: spec?.getElementsByTagName("WeaponSet1").item(0)?.getAttribute("nodes"),
      overrides: spec?.getElementsByTagName("VariantOverride").length,
    };
  }

  it("swaps the old ascendancy's nodes for the new one's start and names it", () => {
    const bloodMage = WITCH.ascendancies[1] ?? null;

    expect(read(setAscendancy(xml, model, WITCH, bloodMage))).toEqual({
      name: "Blood Mage",
      id: "2",
      internalId: "Witch2",
      nodes: "54447,2,59822",
      weaponSet: "",
      overrides: 0,
    });
  });

  it("clears the ascendancy and its nodes for no ascendancy", () => {
    expect(read(setAscendancy(xml, model, WITCH, null))).toMatchObject({
      name: "None",
      id: "0",
      internalId: "",
      nodes: "54447,2",
    });
  });
});
