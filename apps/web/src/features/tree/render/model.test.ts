import { describe, expect, it } from "vitest";

import {
  CLOSE_ARC_STEP_RADIANS,
  buildTreeModel,
  edgePoints,
  nodeBox,
  tessellateArc,
  type TreeNode,
} from "./model.ts";

const node = (id: number, x: number, y: number, kind: TreeNode["kind"] = "small"): TreeNode => ({
  id,
  position: { x, y },
  kind,
  hasEffectArt: false,
  group: 1,
  name: "Node",
  ascendancy: null,
  art: { icon: null, overlay: null, effect: null },
  unlockConstraint: [],
  classes: [],
});

describe("tessellateArc", () => {
  it("splits a quarter arc into 8 degree steps, clockwise from up", () => {
    const points = tessellateArc({
      centre: { x: 0, y: 0 },
      radius: 100,
      start: 0,
      sweep: Math.PI / 2,
    });

    expect(points).toHaveLength(13);
    expect(points[0]?.x).toBeCloseTo(0);
    expect(points[0]?.y).toBeCloseTo(-100);
    expect(points.at(-1)?.x).toBeCloseTo(100);
    expect(points.at(-1)?.y).toBeCloseTo(0);
  });

  it("keeps one segment for a sweep below one step", () => {
    const points = tessellateArc({ centre: { x: 10, y: 20 }, radius: 5, start: 0, sweep: 0.01 });

    expect(points).toHaveLength(2);
  });
});

describe("nodeBox", () => {
  it("spans the kind's drawn extent", () => {
    expect(nodeBox(node(1, 100, 200, "keystone"))).toEqual({
      minX: 45,
      minY: 145,
      maxX: 155,
      maxY: 255,
    });
  });

  it("spans a quest reward's frame, which PoB draws wider than its icon", () => {
    expect(nodeBox(node(1, 0, 0, "questReward"))).toEqual({
      minX: -40,
      minY: -40,
      maxX: 40,
      maxY: 40,
    });
  });

  it("grows to the effect art when the node carries it", () => {
    const box = nodeBox({ ...node(1, 0, 0, "notable"), hasEffectArt: true });

    expect(box).toEqual({ minX: -190, minY: -190, maxX: 190, maxY: 190 });
  });
});

describe("edgePoints", () => {
  const positions = new Map([
    [1, { x: 0, y: 0 }],
    [2, { x: 30, y: 40 }],
  ]);

  it("joins the two ends of a line", () => {
    expect(edgePoints({ shape: "line", from: 1, to: 2 }, positions)).toEqual([
      { x: 0, y: 0 },
      { x: 30, y: 40 },
    ]);
  });

  it("tessellates an arc at the step asked for", () => {
    const arc = { centre: { x: 0, y: 0 }, radius: 10, start: 0, sweep: Math.PI / 2 };

    expect(
      edgePoints({ shape: "arc", from: 1, to: 2, arc }, positions, CLOSE_ARC_STEP_RADIANS),
    ).toHaveLength(46);
  });

  it("rejects a line to a node the tree lacks", () => {
    expect(() => edgePoints({ shape: "line", from: 1, to: 3 }, positions)).toThrow(
      "edge 1-3 names a node the tree lacks",
    );
  });
});

describe("buildTreeModel", () => {
  it("bounds every node's box", () => {
    const model = buildTreeModel([node(1, 0, 0), node(2, 1000, -500, "classStart")], []);

    expect(model.bounds).toEqual({ minX: -18.5, minY: -634, maxX: 1134, maxY: 18.5 });
  });

  it("rejects a tree without nodes", () => {
    expect(() => buildTreeModel([], [])).toThrow("a tree model needs at least one node");
  });
});
