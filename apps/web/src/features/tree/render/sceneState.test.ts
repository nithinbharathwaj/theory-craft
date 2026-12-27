import { describe, expect, it } from "vitest";

import type { Lod } from "./lod.ts";
import type { TreeNode } from "./model.ts";
import {
  edgeWidth,
  effectArtAlpha,
  isEdgeAllocated,
  isEffectArtShownAt,
  isNodeShownAt,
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
  });

  it("is full for an allocated node and faint otherwise", () => {
    expect(effectArtAlpha(notable(1), allocated)).toBe(1);
    expect(effectArtAlpha(notable(9), allocated)).toBe(0.15);
  });
});

describe("edgeWidth", () => {
  it.each([
    ["inside the clamp", 1.5, 0.5, 3],
    ["below the clamp", 0.5, 1, 1],
    ["above the clamp", 5, 2, 1.5],
  ])("keeps the screen width %s", (_, px, scale, expected) => {
    expect(edgeWidth(px, scale)).toBe(expected);
  });
});
