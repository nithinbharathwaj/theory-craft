/** A group of a test score: mode, level, items passing and items. */
export type TestGroup = readonly [mode: string, level: string, passing: number, items: number];

/**
 * A `score.v1` line of the commit made of `digit` repeated, whose groups have two records per
 * item, one of them passing, plus one passing record per passing item.
 */
export function scoreLine(digit: string, groups: readonly TestGroup[]): string {
  return JSON.stringify({
    schema: "score.v1",
    commit: digit.repeat(40),
    comparator: "0".repeat(64),
    groups: groups.map(([mode, level, passing, items]) => ({
      mode,
      level,
      records: 2 * items,
      statuses: {
        PASS: items + passing,
        FAIL: items - passing,
        MISSING: 0,
        PRESENT: 0,
        SKIP: 0,
        EXCLUDED: 0,
        DIVERGENCE: 0,
        ERROR: 0,
      },
      items,
      items_passing: passing,
    })),
  });
}
