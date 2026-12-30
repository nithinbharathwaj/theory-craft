import { describe, expect, it } from "vitest";

import { toCalcResult } from "./adapt.ts";
import { statLabel } from "../features/stats/displayStats.ts";
import { type AllocatedNode, type Diagnostic, StatsSchema } from "./contract.ts";
import { type RawDiagnostic, RawCalculationSchema } from "./wasmPayload.ts";

const INVOCATION = "setup.tree|player|-|-|main|1";

describe("toCalcResult", () => {
  it("keeps numbers, booleans and -0, and drops empty tables", () => {
    const result = toCalcResult(
      {
        output: {
          Life: 65,
          ChaosInoculation: false,
          Armour: { $f: "-0" },
          Spirit: { $t: "empty" },
        },
        diagnostics: [],
        skillFlags: [],
        allocatedNodes: [],
      },
      4,
    );

    expect(result).toEqual({
      output: { Life: 65, ChaosInoculation: false, Armour: -0 },
      diagnostics: [],
      skillFlags: [],
      allocatedNodes: [],
      timings: { totalMs: 4 },
    });
    expect(Object.is(result.output.Armour, -0)).toBe(true);
  });

  it.each([
    ["inf", "infinite"],
    ["-inf", "negative infinity"],
    ["nan", "not a number"],
  ] as const)("turns a shown stat of %s into a warning and no value", (marker, label) => {
    const result = toCalcResult(
      {
        output: { Life: { $f: marker }, Mana: 67 },
        diagnostics: [],
        skillFlags: [],
        allocatedNodes: [],
      },
      0,
    );

    expect(result.output).toEqual({ Mana: 67 });
    expect(result.diagnostics).toEqual([
      {
        code: "non-finite-stat",
        severity: "warning",
        message: `Total Life couldn't be calculated (the result was ${label}), so it isn't shown.`,
        source: "Engine",
      },
    ]);
  });

  it("keeps the main skill's flags", () => {
    const result = toCalcResult(
      { output: {}, diagnostics: [], skillFlags: ["attack", "hit", "melee"], allocatedNodes: [] },
      0,
    );

    expect(result.skillFlags).toEqual(["attack", "hit", "melee"]);
  });

  it("keeps the allocated nodes and their weapon sets, a third set included", () => {
    const allocatedNodes: AllocatedNode[] = [
      { node: 2254, weaponSet: 3 },
      { node: 9485, weaponSet: 2 },
      { node: 44871, weaponSet: 1 },
      { node: 54447, weaponSet: null },
    ];
    const result = toCalcResult({ output: {}, diagnostics: [], skillFlags: [], allocatedNodes }, 0);

    expect(result.allocatedNodes).toEqual(allocatedNodes);
  });

  it("names a resistance's missing amount by its resistance", () => {
    const result = toCalcResult(
      {
        output: { MissingFireResist: { $f: "nan" } },
        diagnostics: [],
        skillFlags: [],
        allocatedNodes: [],
      },
      0,
    );

    expect(result.diagnostics.map((d) => d.message)).toEqual([
      "Fire Resistance couldn't be calculated (the result was not a number), so it isn't shown.",
    ]);
  });

  it("drops nested tables, lists and strings without a diagnostic", () => {
    const raw = RawCalculationSchema.parse({
      output: {
        Life: 1,
        OffHand: { $t: "empty" },
        SkillDPS: [{ name: "Spark", dps: 12.5, source: { $fn: "Modules/Calcs.lua:10", key: "k" } }],
        Name: "x",
      },
      diagnostics: [],
      skillFlags: [],
      allocatedNodes: [],
    });

    expect(toCalcResult(raw, 0)).toEqual({
      output: { Life: 1 },
      diagnostics: [],
      skillFlags: [],
      allocatedNodes: [],
      timings: { totalMs: 0 },
    });
  });

  it("reads each hand's accuracy and diagnoses a non-finite one by its row", () => {
    const result = toCalcResult(
      {
        output: { MainHand: { Accuracy: 336 }, OffHand: { Accuracy: { $f: "nan" } } },
        diagnostics: [],
        skillFlags: [],
        allocatedNodes: [],
      },
      0,
    );

    expect(result.output).toEqual({ MainHandAccuracy: 336 });
    expect(result.diagnostics.map((d) => d.message)).toEqual([
      "OH Accuracy couldn't be calculated (the result was not a number), so it isn't shown.",
    ]);
  });

  it.each([
    ["a key outside the output contract", "PhysicalResist"],
    ["a condition input the sidebar does not show", "TriggerTime"],
  ])("drops a non-finite value of %s without a diagnostic", (_, key) => {
    const result = toCalcResult(
      { output: { [key]: { $f: "inf" } }, diagnostics: [], skillFlags: [], allocatedNodes: [] },
      0,
    );

    expect(result).toEqual({
      output: {},
      diagnostics: [],
      skillFlags: [],
      allocatedNodes: [],
      timings: { totalMs: 0 },
    });
  });

  it.each<[string, RawDiagnostic, Diagnostic]>([
    [
      "an unsupported mechanic",
      { kind: "Unsupported", mechanic: "tree.explode", invocation: INVOCATION },
      {
        code: "unsupported-mechanic",
        severity: "warning",
        message: "Passives that make enemies explode aren't calculated yet.",
        mechanic: "tree.explode",
      },
    ],
    [
      "a custom mod line",
      {
        kind: "ModLine",
        origin: { kind: "Custom", block: 0 },
        line: "unknown",
        problem: "NotInSource",
        invocation: INVOCATION,
      },
      {
        code: "unparsed-mod",
        severity: "warning",
        message: "1 custom modifier isn't understood and was ignored: ‘unknown’",
        source: "Config · Custom modifiers",
      },
    ],
    [
      "a tree node's mod line",
      {
        kind: "ModLine",
        origin: { kind: "TreeNode", node: 7 },
        line: "say hi",
        problem: "PartlyParsed",
        invocation: INVOCATION,
      },
      {
        code: "unparsed-mod",
        severity: "warning",
        message: "1 modifier on passive node 7 isn't understood and was ignored: ‘say hi’",
        source: "Tree",
      },
    ],
    [
      "a mod line from an origin this version does not know",
      {
        kind: "ModLine",
        origin: { kind: "Other" },
        line: "x",
        problem: "NotParsed",
        invocation: INVOCATION,
      },
      {
        code: "unparsed-mod",
        severity: "warning",
        message: "1 modifier isn't understood and was ignored: ‘x’",
      },
    ],
    [
      "one pruned node",
      { kind: "PrunedNodes", nodes: [38646], invocation: INVOCATION },
      {
        code: "pruned-nodes",
        severity: "info",
        message: "1 passive node isn't connected to the tree and was left out.",
        source: "Tree",
      },
    ],
    [
      "several pruned nodes",
      { kind: "PrunedNodes", nodes: [4, 2], invocation: INVOCATION },
      {
        code: "pruned-nodes",
        severity: "info",
        message: "2 passive nodes aren't connected to the tree and were left out.",
        source: "Tree",
      },
    ],
    [
      "a failed offence",
      {
        kind: "Failed",
        mechanic: "offence.error",
        message: "no skill level",
        invocation: INVOCATION,
      },
      {
        code: "unsupported-mechanic",
        severity: "error",
        message: "The skill's damage couldn't be calculated, so its offence results are left out.",
      },
    ],
    [
      "a diagnostic this version does not know",
      { kind: "Other", invocation: INVOCATION },
      {
        code: "unsupported-mechanic",
        severity: "warning",
        message: "The engine reported a problem this version of theory-craft can't describe.",
      },
    ],
    [
      "a mechanic this version has no words for",
      { kind: "Unsupported", mechanic: "future.mechanic", invocation: INVOCATION },
      {
        code: "unsupported-mechanic",
        severity: "warning",
        message: "This build uses a mechanic that isn't calculated yet.",
        mechanic: "future.mechanic",
      },
    ],
  ])("maps %s", (_, raw, expected) => {
    expect(
      toCalcResult({ output: {}, diagnostics: [raw], skillFlags: [], allocatedNodes: [] }, 0)
        .diagnostics,
    ).toEqual([expected]);
  });

  it("has a sidebar label for every numeric stat it can warn about", () => {
    const keys = StatsSchema.keyof().options;

    expect(keys.filter((key) => statLabel(key) === undefined)).toEqual([]);
  });
});
