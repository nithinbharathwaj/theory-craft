import { describe, expect, it } from "vitest";

import { parseHistory, share, trends } from "./history.ts";
import { scoreLine } from "./testScores.ts";

describe("parseHistory", () => {
  it("reads every score.v1 line in order and counts the others", () => {
    const text = [
      scoreLine("a", [["oracle", "L4", 3, 4]]),
      "",
      "not json",
      JSON.stringify({ schema: "score.v2" }),
      scoreLine("b", [["oracle", "L4", 4, 4]]),
    ].join("\n");

    const history = parseHistory(text);

    expect(history.scores.map((score) => score.commit[0])).toEqual(["a", "b"]);
    expect(history.unreadable).toBe(2);
    expect(history.scores[0]?.groups).toEqual([
      { mode: "oracle", level: "L4", records: 8, passingRecords: 7, items: 4, itemsPassing: 3 },
    ]);
  });

  it("rejects a line with a status missing or a production group", () => {
    const line = JSON.parse(scoreLine("a", [["oracle", "L4", 1, 1]])) as {
      groups: { statuses: Record<string, number>; mode: string }[];
    };
    const [group] = line.groups;
    if (group === undefined) throw new Error("no group");
    const missing = Object.fromEntries(
      Object.entries(group.statuses).filter(([status]) => status !== "ERROR"),
    );
    const withoutError = { ...line, groups: [{ ...group, statuses: missing }] };
    const production = { ...line, groups: [{ ...group, mode: "production" }] };

    const history = parseHistory(
      `${JSON.stringify(withoutError)}\n${JSON.stringify(production)}\n`,
    );

    expect(history).toEqual({ scores: [], unreadable: 2 });
  });
});

describe("trends", () => {
  it("gives each mode and level its points, in mode then level order", () => {
    const { scores } = parseHistory(
      [
        scoreLine("a", [["parser", "L4", 1, 2]]),
        scoreLine("b", [
          ["injected", "L3", 0, 1],
          ["oracle", "L4", 2, 2],
          ["parser", "L4", 2, 2],
        ]),
      ].join("\n"),
    );

    const result = trends(scores);

    expect(result.map((trend) => `${trend.mode} ${trend.level}`)).toEqual([
      "oracle L4",
      "parser L4",
      "injected L3",
    ]);
    expect(result[1]?.points.map((point) => [point.commit[0], point.itemsPassing])).toEqual([
      ["a", 1],
      ["b", 2],
    ]);
  });
});

describe("share", () => {
  it("is the part over the whole, and 0 of nothing", () => {
    expect(share(1, 4)).toBe(0.25);
    expect(share(0, 0)).toBe(0);
  });
});
