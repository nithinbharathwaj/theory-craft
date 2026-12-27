import { describe, expect, it } from "vitest";

import { TreeSchema } from "./tree.ts";

const rawNode = (id: number, fields: Record<string, unknown> = {}) => ({
  id,
  x: 0,
  y: 0,
  angle: 0,
  group: 1,
  kind: "normal",
  name: "Life",
  ascendancy: null,
  icon: "Art/life.png",
  nodeOverlay: null,
  activeEffectImage: null,
  unlockConstraint: [],
  classesStart: [],
  variants: [],
  variantRequirement: null,
  stats: [],
  ...fields,
});

const raw = (fields: Record<string, unknown> = {}) => ({
  version: 1,
  nodes: [rawNode(1)],
  groups: [],
  edges: [],
  ...fields,
});

describe("TreeSchema", () => {
  it("turns the engine payload into the renderer's tree model", () => {
    const overlay = { alloc: "A", path: "P", unalloc: "U" };
    const model = TreeSchema.parse(
      raw({
        nodes: [
          rawNode(1, {
            x: -10,
            y: 20,
            angle: 1.5,
            group: 7,
            unlockConstraint: [2],
            stats: ["+10 to maximum Life"],
          }),
          rawNode(2, { x: 30, kind: "classStart", name: "SIX", classesStart: ["Shadow", "Monk"] }),
          rawNode(3, {
            ascendancy: "Lich",
            nodeOverlay: overlay,
            variants: [
              { effectId: 9, name: "Brawn", stats: ["+5 to Strength"] },
              { effectId: 4, name: null, stats: [] },
            ],
            variantRequirement: { node: 1, effect: null },
          }),
        ],
        groups: [{ id: 7, x: -10, y: 0 }],
        edges: [
          { from: 1, to: 2, shape: "line" },
          {
            from: 1,
            to: 3,
            shape: "arc",
            orbit: 2,
            centre: [-10, 0],
            radius: 20,
            start: 0,
            sweep: 1.5,
          },
        ],
      }),
    );

    expect(model.nodes[0]).toEqual({
      id: 1,
      position: { x: -10, y: 20 },
      kind: "small",
      hasEffectArt: false,
      group: 7,
      name: "Life",
      ascendancy: null,
      art: { icon: "Art/life.png", overlay: null, effect: null },
      unlockConstraint: [2],
      classes: [],
      variants: [],
      variantRequirement: null,
      stats: ["+10 to maximum Life"],
    });
    expect(model.nodes[1]?.classes).toEqual(["Shadow", "Monk"]);
    expect(model.nodes[2]).toMatchObject({
      art: { overlay },
      variants: [
        { effectId: 9, name: "Brawn", stats: ["+5 to Strength"] },
        { effectId: 4, name: null, stats: [] },
      ],
      variantRequirement: { node: 1, effect: null },
    });
    expect(model.groups).toEqual([{ id: 7, centre: { x: -10, y: 0 } }]);
    expect(model.edges).toEqual([
      { shape: "line", from: 1, to: 2 },
      {
        shape: "arc",
        from: 1,
        to: 3,
        arc: { centre: { x: -10, y: 0 }, radius: 20, start: 0, sweep: 1.5 },
      },
    ]);
    expect(model.bounds).toEqual({ minX: -104, minY: -134, maxX: 164, maxY: 134 });
  });

  it.each([
    ["a small passive", { kind: "normal" }, "small", false],
    [
      "an ascendancy small passive",
      { kind: "normal", ascendancy: "Lich" },
      "ascendancySmall",
      false,
    ],
    ["an attribute passive", { kind: "attribute" }, "attribute", false],
    ["a notable", { kind: "notable" }, "notable", false],
    ["an ascendancy notable", { kind: "notable", ascendancy: "Lich" }, "ascendancyNotable", false],
    ["a keystone", { kind: "keystone" }, "keystone", false],
    ["a jewel socket", { kind: "jewelSocket" }, "jewelSocket", false],
    [
      "an ascendancy start",
      { kind: "ascendancyStart", ascendancy: "Lich" },
      "ascendancyStart",
      false,
    ],
    ["a class start", { kind: "classStart" }, "classStart", false],
    [
      "group centre art",
      { kind: "onlyImage", activeEffectImage: "Art/fx.png" },
      "centreArt",
      false,
    ],
    [
      "a notable with effect art",
      { kind: "notable", activeEffectImage: "Art/fx.png" },
      "notable",
      true,
    ],
  ])(
    "draws %s as its kind, with effect art only off the group centre",
    (_, fields, kind, effect) => {
      const model = TreeSchema.parse(raw({ nodes: [rawNode(1, fields)] }));

      expect(model.nodes[0]).toMatchObject({ kind, hasEffectArt: effect });
    },
  );

  it("keeps an unknown field the engine adds later out of the model", () => {
    const model = TreeSchema.parse(raw({ nodes: [rawNode(1, { added: true })], added: [] }));

    expect(model.nodes[0]).not.toHaveProperty("added");
    expect(model).not.toHaveProperty("added");
  });

  it.each([
    ["another payload version", raw({ version: 2 })],
    ["no nodes", raw({ nodes: [] })],
    ["a kind outside the contract", raw({ nodes: [rawNode(1, { kind: "mastery" })] })],
    ["a coordinate that is not finite", raw({ nodes: [rawNode(1, { x: null })] })],
    ["an empty icon, which the engine writes as null", raw({ nodes: [rawNode(1, { icon: "" })] })],
    ["a variant without an effect id", raw({ nodes: [rawNode(1, { variants: [{ stats: [] }] })] })],
    [
      "an arc without a centre",
      raw({ edges: [{ from: 1, to: 1, shape: "arc", radius: 1, start: 0, sweep: 1 }] }),
    ],
  ])("rejects %s", (_, payload) => {
    expect(TreeSchema.safeParse(payload).success).toBe(false);
  });
});
