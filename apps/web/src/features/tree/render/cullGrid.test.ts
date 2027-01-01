import { describe, expect, it } from "vitest";

import { buildCullGrid, queryBox } from "./cullGrid.ts";

describe("buildCullGrid", () => {
  it("puts a box in every cell it overlaps, negative cells included", () => {
    const grid = buildCullGrid([{ minX: -10, minY: 500, maxX: 10, maxY: 520 }], 512);

    expect([...grid.cells.keys()].sort()).toEqual(["-1,0", "-1,1", "0,0", "0,1"]);
  });
});

describe("queryBox", () => {
  const grid = buildCullGrid(
    [
      { minX: 0, minY: 0, maxX: 10, maxY: 10 },
      { minX: -3000, minY: 0, maxX: 3000, maxY: 4 },
      { minX: 5000, minY: 5000, maxX: 5010, maxY: 5010 },
      { minX: 511, minY: 0, maxX: 513, maxY: 2 },
    ],
    512,
  );

  it("finds each box in the view's cells once, in ascending order", () => {
    expect(queryBox(grid, { minX: 100, minY: 0, maxX: 700, maxY: 100 })).toEqual([0, 1, 3]);
  });

  it("returns ids in ascending order whatever cell holds them", () => {
    const shuffled = buildCullGrid(
      [
        { minX: 600, minY: 0, maxX: 610, maxY: 10 },
        { minX: 10, minY: 0, maxX: 20, maxY: 10 },
      ],
      512,
    );

    expect(queryBox(shuffled, { minX: 0, minY: 0, maxX: 700, maxY: 100 })).toEqual([0, 1]);
  });

  it("finds a long box whose middle is outside the view", () => {
    expect(queryBox(grid, { minX: 2900, minY: -10, maxX: 2950, maxY: 10 })).toEqual([1]);
  });

  it("finds nothing in empty cells", () => {
    expect(queryBox(grid, { minX: 0, minY: 2000, maxX: 100, maxY: 2100 })).toEqual([]);
  });
});
