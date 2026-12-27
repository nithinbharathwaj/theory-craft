import { describe, expect, it } from "vitest";

import type { Lod } from "./lod.ts";
import type { TreeNode } from "./model.ts";
import {
  edgeStates,
  effectArtAlpha,
  isEdgeAllocated,
  isEffectArtShownAt,
  isNodeShownAt,
  nodeAlpha,
} from "./sceneState.ts";

const allocated = new Set([1, 2]);

describe("isEdgeAllocated", () => {
  it.each([
    ["both ends allocated", 1, 2, true],
    ["one end allocated", 2, 3, false],
    ["neither end allocated", 3, 4, false],
  ])("is %s", (_, from, to, expected) => {
    expect(isEdgeAllocated({ shape: "line", from, to }, allocated)).toBe(expected);
  });
});

describe("isNodeShownAt", () => {
  it.each([
    ["small", 0, false],
    ["attribute", 0, false],
    ["ascendancySmall", 0, false],
    ["centreArt", 0, false],
    ["notable", 0, true],
    ["keystone", 0, true],
    ["small", 1, true],
    ["centreArt", 1, true],
  ] as const)("shows %s at LOD %i: %s", (kind, lod, expected) => {
    expect(isNodeShownAt(kind, lod)).toBe(expected);
  });
});

describe("isEffectArtShownAt", () => {
  it("hides effect art at the atlas level only", () => {
    const lods: readonly Lod[] = [0, 1, 2, 3];

    expect(lods.map((lod) => isEffectArtShownAt(lod))).toEqual([false, true, true, true]);
  });
});

describe("effectArtAlpha", () => {
  const notable = (id: number): TreeNode => ({
    id,
    position: { x: 0, y: 0 },
    kind: "notable",
    hasEffectArt: true,
    group: 1,
    name: "Node",
    ascendancy: null,
    art: { icon: null, overlay: null, effect: null },
    unlockConstraint: [],
    classes: [],
    variants: [],
    variantRequirement: null,
    stats: [],
  });

  it("is full for an allocated node and faint otherwise", () => {
    expect(effectArtAlpha(notable(1), allocated)).toBe(1);
    expect(effectArtAlpha(notable(9), allocated)).toBe(0.15);
  });

  it("is full for a node on the path preview and faint for one being removed", () => {
    expect(effectArtAlpha(notable(9), allocated, { kind: "path", nodes: new Set([9]) })).toBe(1);
    expect(effectArtAlpha(notable(9), allocated, { kind: "removal", nodes: new Set([9]) })).toBe(
      0.15,
    );
  });
});

describe("edgeStates", () => {
  it("marks the edges with both ends allocated, in edge order", () => {
    const edges = [
      { shape: "line", from: 2, to: 3 },
      { shape: "line", from: 1, to: 2 },
    ] as const;

    expect(edgeStates(edges, allocated)).toEqual(["unallocated", "allocated"]);
  });
});

describe("edgeStates with a preview", () => {
  const edges = [
    { shape: "line", from: 1, to: 2 },
    { shape: "line", from: 2, to: 3 },
    { shape: "line", from: 3, to: 4 },
    { shape: "line", from: 4, to: 5 },
  ] as const;

  it("marks the path edges that join the path to itself or to the allocation", () => {
    const preview = { kind: "path", nodes: new Set([3, 4]) } as const;

    expect(edgeStates(edges, allocated, preview)).toEqual([
      "allocated",
      "preview",
      "preview",
      "unallocated",
    ]);
  });

  it("marks the allocated edges that touch a node being removed", () => {
    const withThree = new Set([1, 2, 3]);
    const preview = { kind: "removal", nodes: new Set([3]) } as const;

    expect(edgeStates(edges, withThree, preview)).toEqual([
      "allocated",
      "removal",
      "unallocated",
      "unallocated",
    ]);
  });
});

describe("nodeAlpha", () => {
  it("halves a node being removed and leaves every other node opaque", () => {
    const removal = { kind: "removal", nodes: new Set([3]) } as const;

    expect([nodeAlpha(3, removal), nodeAlpha(4, removal)]).toEqual([0.5, 1]);
    expect(nodeAlpha(3, { kind: "path", nodes: new Set([3]) })).toBe(1);
  });
});

describe("search dimming", () => {
  const matches = new Set([2, 3]);
  const edges = [
    { shape: "line", from: 1, to: 2 },
    { shape: "line", from: 2, to: 3 },
  ] as const;

  it("dims the edges that leave the matches and keeps the rest in their state", () => {
    expect(edgeStates(edges, allocated, { kind: "none" }, matches)).toEqual([
      "dimmed",
      "unallocated",
    ]);
  });

  it("dims a node that does not match unless a preview shows it", () => {
    const none = { kind: "none" } as const;

    expect([nodeAlpha(2, none, matches), nodeAlpha(1, none, matches)]).toEqual([1, 0.35]);
    expect(nodeAlpha(1, { kind: "path", nodes: new Set([1]) }, matches)).toBe(1);
    expect(nodeAlpha(1, none, null)).toBe(1);
  });

  it("lets a path preview win over search dimming on its edges", () => {
    const preview = { kind: "path", nodes: new Set([3]) } as const;

    expect(edgeStates(edges, allocated, preview, new Set([9]))).toEqual(["dimmed", "preview"]);
  });
});
