import { describe, expect, it } from "vitest";

import { buildCullGrid } from "./cullGrid.ts";
import { hitNode } from "./hit.ts";
import { type NodeKind, type TreeNode, nodeBox } from "./model.ts";

function node(id: number, kind: NodeKind, x: number): TreeNode {
  return {
    id,
    position: { x, y: 0 },
    kind,
    hasEffectArt: false,
    group: 1,
    name: `Node ${String(id)}`,
    ascendancy: null,
    art: { icon: null, overlay: null, effect: null },
    unlockConstraint: [],
    classes: [],
    variants: [],
    variantRequirement: null,
    stats: [],
  };
}

const NODES = [node(1, "small", 0), node(2, "notable", 60), node(3, "classStart", 400)];
const GRID = buildCullGrid(NODES.map(nodeBox));

function hit(x: number, scale = 1, lod: 0 | 1 = 1): number | undefined {
  return hitNode(NODES, GRID, { x, y: 0 }, scale, lod)?.id;
}

describe("hitNode", () => {
  it.each([
    ["on a node's centre", 0, 1],
    ["at the edge of a small node", 18.5, 1],
    ["just outside a small node and inside no other", 19, undefined],
    ["inside a notable's radius", 30, 2],
    ["on a class start, which is never picked", 400, undefined],
  ])("%s picks %s", (_, x, want) => {
    expect(hit(x)).toBe(want);
  });

  it("picks the nearer node when two radii overlap", () => {
    expect(hit(27)).toBe(2);
    expect(hit(10)).toBe(1);
  });

  it("widens the reach to a minimum on-screen radius when zoomed out", () => {
    expect(hit(24, 0.25)).toBe(1);
  });

  it("skips a node its level of detail hides", () => {
    expect(hit(0, 1, 0)).toBeUndefined();
    expect(hit(60, 1, 0)).toBe(2);
  });
});
