import { describe, expect, it } from "vitest";

import { describeAge } from "./age.ts";

describe("describeAge", () => {
  it.each([
    ["under a minute", 59_999, "just now"],
    ["exactly a minute", 60_000, "1 minute ago"],
    ["minutes", 5 * 60_000 + 1, "5 minutes ago"],
    ["exactly an hour", 3_600_000, "1 hour ago"],
    ["days", 2 * 86_400_000, "2 days ago"],
    ["a clock that went backwards", -5_000, "just now"],
  ])("describes %s", (_, elapsed, expected) => {
    expect(describeAge(1_000_000, 1_000_000 + elapsed)).toBe(expected);
  });
});
