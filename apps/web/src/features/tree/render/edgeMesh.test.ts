import { describe, expect, it } from "vitest";

import { buildEdgeBuffers, mergeRanges, writeEdgeStates, type EdgeState } from "./edgeMesh.ts";
import { ARC_STEP_RADIANS, type TreeEdge } from "./model.ts";

const positions = new Map([
  [1, { x: 0, y: 0 }],
  [2, { x: 10, y: 0 }],
  [3, { x: 10, y: 0 }],
]);

const line: TreeEdge = { shape: "line", from: 1, to: 2 };
const arc: TreeEdge = {
  shape: "arc",
  from: 2,
  to: 1,
  arc: { centre: { x: 0, y: 0 }, radius: 10, start: 0, sweep: Math.PI / 2 },
};

describe("buildEdgeBuffers", () => {
  it("makes one quad per segment, offset along the normal on both sides", () => {
    const buffers = buildEdgeBuffers([line], positions, ARC_STEP_RADIANS);

    expect([...buffers.positions]).toEqual([0, 0, 0, 0, 10, 0, 10, 0]);
    expect([...buffers.normals]).toEqual([-0, 1, 0, -1, -0, 1, 0, -1]);
    expect([...buffers.indices]).toEqual([0, 1, 2, 1, 3, 2]);
    expect([...buffers.states]).toEqual([0, 0, 0, 0]);
    expect(buffers.ranges).toEqual([{ first: 0, count: 4 }]);
  });

  it("gives each edge its own vertex range, arcs one quad per step", () => {
    const buffers = buildEdgeBuffers([line, arc], positions, ARC_STEP_RADIANS);

    expect(buffers.ranges).toEqual([
      { first: 0, count: 4 },
      { first: 4, count: 48 },
    ]);
    expect(buffers.indices.at(-1)).toBe(50);
  });

  it("drops a segment of zero length", () => {
    const buffers = buildEdgeBuffers([{ shape: "line", from: 2, to: 3 }], positions, 1);

    expect(buffers.ranges).toEqual([{ first: 0, count: 0 }]);
    expect(buffers.positions).toHaveLength(0);
  });
});

describe("writeEdgeStates", () => {
  const edges = [line, line, line];

  it("writes only the edges whose state changed and returns their span", () => {
    const buffers = buildEdgeBuffers(edges, positions, ARC_STEP_RADIANS);
    const before: EdgeState[] = ["unallocated", "unallocated", "unallocated"];

    const span = writeEdgeStates(buffers.states, buffers.ranges, before, [
      "allocated",
      "unallocated",
      "dimmed",
    ]);

    expect(span).toEqual({ first: 0, count: 12 });
    expect([...buffers.states]).toEqual([1, 1, 1, 1, 0, 0, 0, 0, 4, 4, 4, 4]);
  });

  it("returns no span when nothing changed", () => {
    const buffers = buildEdgeBuffers(edges, positions, ARC_STEP_RADIANS);
    const same: EdgeState[] = ["preview", "removal", "unallocated"];

    expect(writeEdgeStates(buffers.states, buffers.ranges, same, same)).toBeUndefined();
  });

  it("spans a single changed edge exactly", () => {
    const buffers = buildEdgeBuffers(edges, positions, ARC_STEP_RADIANS);

    const span = writeEdgeStates(
      buffers.states,
      buffers.ranges,
      ["unallocated", "unallocated", "unallocated"],
      ["unallocated", "removal", "unallocated"],
    );

    expect(span).toEqual({ first: 4, count: 4 });
    expect([...buffers.states]).toEqual([0, 0, 0, 0, 3, 3, 3, 3, 0, 0, 0, 0]);
  });
});

describe("mergeRanges", () => {
  it.each([
    ["nothing pending", undefined, { first: 4, count: 4 }, { first: 4, count: 4 }],
    ["no new span", { first: 4, count: 4 }, undefined, { first: 4, count: 4 }],
    ["neither", undefined, undefined, undefined],
    ["disjoint spans", { first: 20, count: 4 }, { first: 0, count: 8 }, { first: 0, count: 24 }],
    [
      "a span inside the pending one",
      { first: 0, count: 40 },
      { first: 8, count: 4 },
      { first: 0, count: 40 },
    ],
  ])("covers both with %s", (_, pending, span, expected) => {
    expect(mergeRanges(pending, span)).toEqual(expected);
  });

  it("keeps the first of two writes when both are flushed together", () => {
    const buffers = buildEdgeBuffers([line, line, line], positions, ARC_STEP_RADIANS);
    const none: EdgeState[] = ["unallocated", "unallocated", "unallocated"];
    const first: EdgeState[] = ["allocated", "unallocated", "unallocated"];
    const second: EdgeState[] = ["allocated", "unallocated", "allocated"];

    const pending = mergeRanges(
      writeEdgeStates(buffers.states, buffers.ranges, none, first),
      writeEdgeStates(buffers.states, buffers.ranges, first, second),
    );

    expect(pending).toEqual({ first: 0, count: 12 });
  });
});
