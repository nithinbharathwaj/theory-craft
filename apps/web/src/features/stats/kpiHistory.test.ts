import { describe, expect, it } from "vitest";

import {
  BUILD_HISTORY_LIMIT,
  HISTORY_LIMIT,
  type KpiHistory,
  appendHistory,
  recordHistory,
} from "./kpiHistory.ts";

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

describe("recordHistory", () => {
  const ids = (histories: ReadonlyMap<string, KpiHistory>) => [...histories.keys()];

  it("keeps the twenty most recently recorded builds", () => {
    let histories: ReadonlyMap<string, KpiHistory> = new Map();
    for (let id = 0; id < BUILD_HISTORY_LIMIT; id++) {
      histories = recordHistory(histories, `b${String(id)}`, { Life: id });
    }

    histories = recordHistory(histories, "b0", { Life: 99 });
    histories = recordHistory(histories, "new", { Life: 1 });

    expect(histories.size).toBe(BUILD_HISTORY_LIMIT);
    expect(histories.has("b1")).toBe(false);
    expect(histories.get("b0")).toEqual({ Life: [0, 99] });
    expect(ids(histories).slice(-2)).toEqual(["b0", "new"]);
  });
});
