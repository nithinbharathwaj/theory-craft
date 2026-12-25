import { describe, expect, it } from "vitest";

import type { Contribution } from "../../engine/contract.ts";
import { breakdownText, formula, groupCounts, parseSource, toSections } from "./breakdown.ts";

function row(
  kind: Contribution["kind"],
  value: number,
  source: string | null,
  term: Contribution["term"] = "Value",
): Contribution {
  return { term, kind, value, source, sourceName: null, tags: [] };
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

function text(tokens: ReturnType<typeof formula>): string {
  return tokens.map((token) => token.text).join(" ");
}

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

  it("puts a pool's and a resistance's other terms in their own sections, not in Flat", () => {
    const sections = toSections([
      row("Base", 50, "Custom:A", "Extra"),
      row("Base", 30, "Custom:A", "Total"),
      row("Base", 20, "Custom:A", "Conversion"),
      row("Base", 75, "Base", "Maximum"),
      row("Base", 5, "Custom:A", "Maximum"),
    ]);

    expect(sections.map(({ id, title, total }) => [id, title, total])).toEqual([
      ["conversion", "Converted", "+20%"],
      ["extra", "Extra", "+50"],
      ["total", "Added after scaling", "+30"],
      ["max", "Maximum", "80"],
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

describe("formula", () => {
  it("writes the scaled sum and its equality when the terms reproduce the value", () => {
    expect(text(formula(LIFE, 272))).toBe("( 28 + 220 ) × 1 − 5% × 1.155 = 272");
  });

  it("adds a pool's conversion, extra and added-after-scaling terms", () => {
    const pool = [
      row("Base", 100, "Base"),
      row("Base", 20, "Custom:A", "Conversion"),
      row("Base", 50, "Custom:A", "Extra"),
      row("Base", 30, "Custom:A", "Total"),
    ];

    expect(text(formula(pool, 160))).toBe("( 100 × 1 − 20% + 50 ) + 30 = 160");
  });

  it("shows the maximum that caps a resistance instead of a false equality", () => {
    const resist = [
      row("Base", -60, "Base"),
      row("Base", 150, "Custom:A"),
      row("Base", 75, "Base", "Maximum"),
    ];

    expect(text(formula(resist, 75))).toBe("( −60 + 150 ) capped at 75 = 75");
  });

  it("caps a resistance at the maximum the engine used, not the listed sum", () => {
    const resist = [
      row("Base", 150, "Custom:A"),
      row("Base", 75, "Base", "Maximum"),
      row("Base", 20, "Custom:A", "Maximum"),
      row("Base", 3, "Item:Shield", "Maximum"),
    ];

    expect(text(formula(resist, 90, 90))).toBe("150 capped at 90 = 90");
    expect(toSections(resist, new Set(), 90).find(({ id }) => id === "max")?.total).toBe("90");
    expect(toSections(resist, new Set(["items"]), 90)[0]).toMatchObject({ id: "max", total: "3" });
  });

  it("marks terms it does not show when nothing reproduces the value", () => {
    expect(text(formula([row("Base", 100, "Base")], 1))).toBe("100 + other terms = 1");
  });

  it("writes an override as the whole equation", () => {
    expect(text(formula([row("Base", 100, "Base"), row("Override", 1, "Tree:9")], 1))).toBe(
      "1 = 1",
    );
  });
});

describe("parseSource", () => {
  it.each([
    [
      { source: "Tree:1234", sourceName: "Heart of the Warrior" },
      { name: "Heart of the Warrior", kind: "Tree", group: "tree" },
    ],
    [
      { source: "Custom:A", sourceName: null },
      { name: "A", kind: "Config", group: "config" },
    ],
    [
      { source: "Strength", sourceName: null },
      { name: "Strength", kind: "Strength", group: "other" },
    ],
    [
      { source: "constructor", sourceName: null },
      { name: "constructor", kind: "constructor", group: "other" },
    ],
    [
      { source: null, sourceName: null },
      { name: "Unknown source", kind: "Other", group: "other" },
    ],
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
      { ...row("Inc", 5, "Tree:7"), sourceName: "Constitution", tags: ["Condition"] },
    ]);

    expect(breakdownText("Total Life", "34", sections)).toBe(
      [
        "Total Life: 34",
        "",
        "Base (+28)",
        "  +28\tBase · Base",
        "",
        "Increased and reduced (+5%)",
        "  +5%\tConstitution · Tree [Condition]",
      ].join("\n"),
    );
  });
});
