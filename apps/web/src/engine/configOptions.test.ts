import { describe, expect, it } from "vitest";
import { z } from "zod";

import { parseConfigOptions, stripEscapes } from "./configOptions.ts";

const COMMITTED: Readonly<Record<string, string>> = import.meta.glob(
  "../../../../data/*/config_options.*.jsonl",
  { query: "?raw", import: "default", eager: true },
);

function committedOptions(): string {
  const found = Object.entries(COMMITTED).find(([path]) =>
    path.includes(`/data/${__ENGINE_DATA_DIR__}/`),
  );
  if (found === undefined) throw new Error(`no config_options file in ${__ENGINE_DATA_DIR__}`);
  return found[1];
}

const SECTION = '{"col":1,"section":"General"}';

describe("parseConfigOptions", () => {
  it("reads the committed options into PoB's sections, in order", () => {
    const sections = parseConfigOptions(committedOptions());

    expect(sections.map((section) => [section.title, section.column])).toEqual([
      ["General", 1],
      ["Skill Options", 2],
      ["When In Combat", 1],
      ["For Effective DPS", 1],
      ["Enemy Stats", 2],
      ["Custom Modifiers", 1],
      ["Quest Rewards", 3],
    ]);
    const options = sections.flatMap((s) => s.entries).filter((e) => e.kind === "option");
    expect(options).toHaveLength(576);
    expect(options[0]).toEqual({
      kind: "option",
      var: "resistancePenalty",
      label: "Elemental Resistance penalty:",
      help: null,
      control: {
        kind: "list",
        items: [
          { label: "Act 1 (0%)", value: 0 },
          { label: "Act 2 (-10%)", value: -10 },
          { label: "Act 3 (-20%)", value: -20 },
          { label: "Act 4 (-30%)", value: -30 },
          { label: "Act 5 (-40%)", value: -40 },
          { label: "Act 6 (-50%)", value: -50 },
          { label: "Endgame (-60%)", value: -60 },
        ],
      },
      defaultValue: -60,
      defaultPlaceholder: null,
      gates: [],
      legacy: false,
      hideIfInvalid: false,
    });
  });

  it("reads gates, labels, defaults and help text, dropping colour escapes", () => {
    const text = [
      SECTION,
      '{"ifSkill":"Arc","label":"^7Arc:"}',
      '{"ifOption":"usePowerCharges","ifCond":["A","B"],"ifSkillType":7,"label":"Power ^x7070FFCharges","tooltip":"Line ^1one\\nLine two","type":"count","var":"overridePowerCharges","defaultPlaceholderState":3,"legacy":true,"hideIfInvalid":true}',
      '{"label":"Dynamic","tooltip":{"$fn":"Modules/ConfigOptions.lua:33","key":"k"},"type":"check","var":"conditionFullLife","defaultState":true}',
    ].join("\n");

    const [section] = parseConfigOptions(text);

    expect(section?.entries).toEqual([
      { kind: "label", text: "Arc:", gates: [{ kind: "Skill", names: ["Arc"] }] },
      {
        kind: "option",
        var: "overridePowerCharges",
        label: "Power Charges",
        help: "Line one\nLine two",
        control: { kind: "count" },
        defaultValue: 0,
        defaultPlaceholder: 3,
        gates: [
          { kind: "Option", names: ["usePowerCharges"] },
          { kind: "Cond", names: ["A", "B"] },
          { kind: "SkillType", names: ["7"] },
        ],
        legacy: true,
        hideIfInvalid: true,
      },
      expect.objectContaining({ var: "conditionFullLife", help: null, defaultValue: true }),
    ]);
  });

  it("takes a list's first item as its default when it names no index", () => {
    const text = `${SECTION}\n{"label":"Mode","list":[{"label":"A","val":"a"},{"label":"B","val":"b"}],"type":"list","var":"mode"}`;

    expect(parseConfigOptions(text)[0]?.entries[0]).toMatchObject({ defaultValue: "a" });
  });

  it.each([
    ["a list option without items", `${SECTION}\n{"label":"L","list":[],"type":"list","var":"v"}`],
    ["an option of an unknown control", `${SECTION}\n{"label":"L","type":"slider","var":"v"}`],
    ["an option before the first section", '{"label":"L","type":"check","var":"v"}'],
  ])("rejects %s", (_, text) => {
    expect(() => parseConfigOptions(text)).toThrow(z.ZodError);
  });
});

describe("stripEscapes", () => {
  it("removes numbered and hex colour escapes and keeps other carets", () => {
    expect(stripEscapes("^1Red ^xE05030life^7 2^3")).toBe("Red life 2");
    expect(stripEscapes("x^y")).toBe("x^y");
  });
});
