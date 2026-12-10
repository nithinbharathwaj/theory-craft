import { describe, expect, it } from "vitest";

import { HISTORY_LIMIT, appendHistory } from "./kpiHistory.ts";

describe("appendHistory", () => {
  it("appends each headline value to its own series", () => {
    const history = appendHistory({ Life: [65], Mana: [67] }, { Life: 1187, Mana: 424 });

    expect(history).toEqual({ Life: [65, 1187], Mana: [67, 424] });
  });

  it("keeps only the last twelve values", () => {
    const full = Array.from({ length: HISTORY_LIMIT }, (_, index) => index);

    const history = appendHistory({ Life: full }, { Life: 99 });

    expect(history.Life).toEqual([...full.slice(1), 99]);
  });

  it("skips values that are missing or not finite", () => {
    const history = appendHistory({ Life: [65] }, { Life: Number.NaN, Spirit: 100 });

    expect(history).toEqual({ Life: [65], Spirit: [100] });
  });
});
