import { describe, expect, it } from "vitest";

import type { NodeKind, TreeNode } from "./render/model.ts";
import { createSearchIndex } from "./search.ts";

function node(
  id: number,
  kind: NodeKind,
  name: string,
  stats: readonly string[] = [],
  variantStats: readonly string[] = [],
): TreeNode {
  return {
    id,
    position: { x: id, y: 0 },
    kind,
    hasEffectArt: false,
    group: 1,
    name,
    ascendancy: null,
    art: { icon: null, overlay: null, effect: null },
    unlockConstraint: [],
    classes: [],
    variants: variantStats.map((line, i) => ({ effectId: i + 1, name: null, stats: [line] })),
    variantRequirement: null,
    stats,
  };
}

const search = createSearchIndex([
  node(1, "small", "Life", ["8% increased maximum Life"]),
  node(2, "notable", "Heart of the Warrior", ["+20 to Strength", "5% increased maximum Life"]),
  node(3, "notable", "Lessons in War", [], ["Grants Skill: Tempest of the Snowy Peaks"]),
  node(4, "centreArt", "Ornament", ["Ornament of the group"]),
  node(5, "small", "Mana", ["8% increased maximum Mana"]),
]);

describe("createSearchIndex", () => {
  it.each<[string, string, readonly number[]]>([
    ["a word of a stat line", "life", [1, 2]],
    ["words that all appear, in any order or case", "LIFE Increased", [1, 2]],
    ["words split across the name and a stat line", "warrior strength", [2]],
    ["a variant option's stat line", "tempest", [3]],
    ["a word nothing has", "chaos", []],
    ["only spaces", "   ", []],
  ])("finds %s", (_, query, want) => {
    expect(search(query)).toEqual(want);
  });

  it("never matches group centre art", () => {
    expect(search("ornament")).toEqual([]);
  });
});
