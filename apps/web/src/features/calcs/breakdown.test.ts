import { describe, expect, it } from "vitest";

import type { Contribution } from "../../engine/contract.ts";
import { breakdownText, groupCounts, parseSource, toSections } from "./breakdown.ts";

function row(kind: Contribution["kind"], value: number, source: string | null): Contribution {
  return { kind, value, source, tags: [] };
}

const LIFE: readonly Contribution[] = [
  row("Base", 28, "Base"),
  row("Base", 20, "Quest:Act 1: Ogham Manor"),
  row("Inc", 5, "Tree:1234"),
  row("Base", 200, "Item:Ring 1:Ruby Ring"),
  row("Inc", -10, "Custom:A"),
  row("More", 10, "Skill:Vitality"),
  row("More", 5, "Config:Shocked"),
];

describe("toSections", () => {
  it("groups contributions into the fixed section order with their totals", () => {
    const sections = toSections(LIFE);

    expect(sections.map(({ id, title, total }) => [id, title, total])).toEqual([
      ["base", "Base", "+28"],
      ["flat", "Flat", "+220"],
      ["inc", "Increased and reduced", "−5%"],
      ["more", "More and less", "×1.155"],
    ]);
  });

  it("sorts rows by magnitude and scales shares to the largest row", () => {
    const [, flat, inc] = toSections(LIFE);

    expect(flat?.rows.map(({ value, name, kind, share }) => [value, name, kind, share])).toEqual([
      ["+200", "Ring 1:Ruby Ring", "Item", 1],
      ["+20", "Act 1: Ogham Manor", "Quest", 0.1],
    ]);
    expect(inc?.rows.map(({ value }) => value)).toEqual(["−10%", "+5%"]);
  });

  it("writes a less multiplier below one and an override as its value", () => {
    const sections = toSections([row("More", -10, "Tree:1"), row("Override", 0, "Tree:2")]);

    expect(sections.map(({ total, rows }) => [total, rows[0]?.value])).toEqual([
      ["×0.9", "×0.9"],
      ["0", "0"],
    ]);
  });

  it("keeps only the rows of the selected source groups and drops emptied sections", () => {
    const sections = toSections(LIFE, new Set(["items", "skills"]));

    expect(sections.map(({ id, rows }) => [id, rows.map(({ name }) => name)])).toEqual([
      ["flat", ["Ring 1:Ruby Ring"]],
      ["more", ["Vitality"]],
    ]);
  });
});

describe("parseSource", () => {
  it.each([
    ["Tree:1234", { name: "1234", kind: "Tree", group: "tree" }],
    ["Custom:A", { name: "A", kind: "Config", group: "config" }],
    ["Strength", { name: "Strength", kind: "Strength", group: "other" }],
    ["constructor", { name: "constructor", kind: "constructor", group: "other" }],
    [null, { name: "Unknown source", kind: "Other", group: "other" }],
  ])("reads %o as its name, kind and group", (source, parsed) => {
    expect(parseSource(source)).toEqual(parsed);
  });
});

describe("groupCounts", () => {
  it("counts each present source group in chip order", () => {
    expect(groupCounts(LIFE)).toEqual([
      ["tree", 1],
      ["items", 1],
      ["skills", 1],
      ["config", 2],
      ["base", 1],
      ["other", 1],
    ]);
  });
});

describe("breakdownText", () => {
  it("writes the stat, each section total and each row with its source and tags", () => {
    const sections = toSections([
      row("Base", 28, "Base"),
      { kind: "Inc", value: 5, source: "Tree:7", tags: ["Condition"] },
    ]);

    expect(breakdownText("Total Life", "34", sections)).toBe(
      [
        "Total Life: 34",
        "",
        "Base (+28)",
        "  +28\tBase · Base",
        "",
        "Increased and reduced (+5%)",
        "  +5%\t7 · Tree [Condition]",
      ].join("\n"),
    );
  });
});
