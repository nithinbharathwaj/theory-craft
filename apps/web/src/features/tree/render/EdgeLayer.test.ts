import { Buffer } from "pixi.js";
import { describe, expect, it, vi } from "vitest";

import { EdgeLayer } from "./EdgeLayer.ts";
import { buildEdgeBuffers } from "./edgeMesh.ts";
import { ARC_STEP_RADIANS, type TreeEdge } from "./model.ts";

const positions = new Map([
  [1, { x: 0, y: 0 }],
  [2, { x: 10, y: 0 }],
]);
const line: TreeEdge = { shape: "line", from: 1, to: 2 };

describe("EdgeLayer", () => {
  it("uploads the span of every write since the last flush in one update", () => {
    const update = vi.spyOn(Buffer.prototype, "update");
    const layer = new EdgeLayer(buildEdgeBuffers([line, line, line], positions, ARC_STEP_RADIANS));
    update.mockClear();

    layer.setStates(["allocated", "unallocated", "unallocated"]);
    layer.setStates(["allocated", "unallocated", "allocated"]);
    layer.flush();
    layer.flush();

    expect(update.mock.calls).toEqual([[12 * 4, 0]]);
  });
});
