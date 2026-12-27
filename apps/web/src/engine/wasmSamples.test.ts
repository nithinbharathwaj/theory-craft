// @vitest-environment node
import { readFileSync, readdirSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { describeImportFailure } from "../features/import/importErrors.ts";
import { toCalcResult } from "./adapt.ts";
import {
  CalcResultSchema,
  GemListSchema,
  type NumericOutputKey,
  SupportListSchema,
} from "./contract.ts";
import { MECHANIC_MESSAGES } from "./mechanics.ts";
import { RawCalculationSchema, RawEngineErrorSchema } from "./wasmPayload.ts";

const SAMPLES = new URL("../../../../crates/wasm/tests/samples/", import.meta.url);
const ENGINE_SOURCE = new URL("../../../../crates/engine/src/", import.meta.url);
const BARE_MECHANICS = ["skills", "party"];

const IN_EVERY_BUILD: readonly NumericOutputKey[] = [
  "Str",
  "Dex",
  "Int",
  "Life",
  "LifeUnreserved",
  "LifeUnreservedPercent",
  "Mana",
  "ManaUnreserved",
  "ManaUnreservedPercent",
  "Spirit",
  "SpiritUnreserved",
  "SpiritUnreservedPercent",
  "EnergyShield",
  "Evasion",
  "Armour",
  ...(["Fire", "Cold", "Lightning", "Chaos"] as const).flatMap((element) => [
    `${element}Resist` as const,
    `${element}ResistOverCap` as const,
    `Missing${element}Resist` as const,
  ]),
];

const files = readdirSync(SAMPLES)
  .filter((name) => name.endsWith(".json"))
  .toSorted();

function sample(name: string): unknown {
  return JSON.parse(readFileSync(new URL(name, SAMPLES), "utf8"));
}

function withField(value: unknown, path: readonly (string | number)[]): unknown {
  const copy: unknown = structuredClone(value);
  let target: unknown = copy;
  for (const step of path) {
    if (typeof target !== "object" || target === null) throw new Error("path leaves the sample");
    target = Object.entries(target).find(([key]) => key === String(step))?.[1];
  }
  if (typeof target !== "object" || target === null) throw new Error("path ends at a leaf");
  Object.assign(target, { added: 1 });
  return copy;
}

// No sample has per-hand tables or SkillDPS until skills are calculated (M2); adapt.test.ts
// covers those output shapes until a result sample carries them.
describe("engine contract samples", () => {
  it("finds the samples", () => {
    expect(files).toContain("result-clean.json");
  });

  it.each(files)("%s parses and maps to what the UI shows", (name) => {
    if (name.startsWith("result-")) {
      const raw = RawCalculationSchema.parse(sample(name));
      expect(CalcResultSchema.safeParse(toCalcResult(raw, 1)).success).toBe(true);
    } else if (name.startsWith("error-")) {
      const failure = RawEngineErrorSchema.parse(sample(name));
      expect(describeImportFailure(failure, "xml", "0_5")).not.toBe("");
    } else if (name.startsWith("gems")) {
      expect(GemListSchema.parse(sample(name)).gems).not.toEqual([]);
    } else if (name.startsWith("supports-")) {
      expect(SupportListSchema.safeParse(sample(name)).success).toBe(true);
    } else {
      throw new Error(`${name} is not a result, error, gems or supports sample; classify it`);
    }
  });

  it("result-clean has every stat the sidebar shows for an empty build", () => {
    const raw = RawCalculationSchema.parse(sample("result-clean.json"));
    expect(IN_EVERY_BUILD.filter((key) => typeof raw.output[key] !== "number")).toEqual([]);
  });

  it("result-clean maps the default attack's main-hand accuracy and no off-hand row", () => {
    const raw = RawCalculationSchema.parse(sample("result-clean.json"));
    expect(raw.output.OffHand).toEqual({ $t: "empty" });
    const result = toCalcResult(raw, 1);
    expect(typeof result.output.MainHandAccuracy).toBe("number");
    expect(result.output.OffHandAccuracy).toBeUndefined();
  });

  it("result-unsupported keeps each mechanic id and the main skill's flags", () => {
    const result = toCalcResult(RawCalculationSchema.parse(sample("result-unsupported.json")), 1);

    expect(result.diagnostics.map((d) => [d.code, d.mechanic])).toEqual([
      ["unsupported-mechanic", "skills.instance_stats"],
      ["unsupported-mechanic", "defence.skill_reservation"],
    ]);
    expect(result.skillFlags).toEqual([
      "buffs",
      "chaining",
      "combat",
      "effective",
      "hit",
      "notAverage",
      "projectile",
      "selfCast",
      "spell",
    ]);
  });

  it("result-pruned-nodes allocates the start and its neighbour, not the pruned node", () => {
    const raw = RawCalculationSchema.parse(sample("result-pruned-nodes.json"));
    const pruned = raw.diagnostics.flatMap((d) => (d.kind === "PrunedNodes" ? d.nodes : []));
    const result = toCalcResult(raw, 1);

    expect(pruned).not.toEqual([]);
    expect(result.allocatedNodes).toEqual([
      { node: 44871, weaponSet: null },
      { node: 54447, weaponSet: null },
    ]);
    expect(result.allocatedNodes.filter(({ node }) => pruned.includes(node))).toEqual([]);
  });

  it("gems lists every gem once, ascending, a support exactly when its gem type is Support", () => {
    const { gems } = GemListSchema.parse(sample("gems.json"));
    const ids = gems.map((gem) => gem.id);

    expect(ids).toEqual(ids.toSorted());
    expect(new Set(ids).size).toBe(ids.length);
    expect(gems.filter((gem) => gem.support !== (gem.gemType === "Support"))).toEqual([]);
  });

  it("supports-linked offers support gems of the gem list, ascending", () => {
    const offered = SupportListSchema.parse(sample("supports-linked.json"));
    const supports = new Set(
      GemListSchema.parse(sample("gems.json"))
        .gems.filter((gem) => gem.support)
        .map((gem) => gem.id),
    );

    expect(offered).not.toBeNull();
    expect(offered).toEqual(offered?.toSorted());
    expect(offered?.filter((id) => !supports.has(id))).toEqual([]);
    expect(offered).toContain("Metadata/Items/Gems/SkillGemProlongedDurationSupport");
  });

  it("supports-unknown-skill is null", () => {
    expect(SupportListSchema.parse(sample("supports-unknown-skill.json"))).toBeNull();
  });

  it.each<[string, readonly (string | number)[]]>([
    ["the gem list", []],
    ["a gem", ["gems", 0]],
    ["a granted skill", ["gems", 0, "skills", 0]],
  ])("rejects a field the contract does not name on %s", (_, path) => {
    expect(GemListSchema.safeParse(sample("gems.json")).success).toBe(true);
    expect(GemListSchema.safeParse(withField(sample("gems.json"), path)).success).toBe(false);
  });

  it("rejects a gem list of another version", () => {
    const list = GemListSchema.parse(sample("gems.json"));
    expect(GemListSchema.safeParse({ ...list, version: 2 }).success).toBe(false);
  });

  it.each<[string, string, readonly (string | number)[]]>([
    ["a calculation", "result-clean.json", []],
    ["a diagnostic", "result-mod-line.json", ["diagnostics", 0]],
    ["a line origin", "result-mod-line.json", ["diagnostics", 0, "origin"]],
    ["an allocated node", "result-clean.json", ["allocatedNodes", 0]],
    ["an error", "error-build.json", ["error"]],
    ["a nested build error", "error-invalid-build.json", ["error", "build"]],
    ["a data error", "error-data.json", ["error"]],
  ])("rejects a field the contract does not name on %s", (_, name, path) => {
    const schema = name.startsWith("result-") ? RawCalculationSchema : RawEngineErrorSchema;
    expect(schema.safeParse(sample(name)).success).toBe(true);
    expect(schema.safeParse(withField(sample(name), path)).success).toBe(false);
  });

  it("has words for every Unsupported mechanic the engine reports", () => {
    const source = readdirSync(ENGINE_SOURCE, { recursive: true, encoding: "utf8" })
      .filter((path) => path.endsWith(".rs"))
      .map((path) => readFileSync(new URL(path, ENGINE_SOURCE), "utf8"))
      .join("\n");
    const stages = new Set(Array.from(source.matchAll(/StageId::new\("([^"]+)"\)/g), (m) => m[1]));
    const dotted = Array.from(source.matchAll(/"([a-z]+\.[a-z_]+)"/g), (m) => m[1]).filter(
      (id) => id !== undefined && !stages.has(id) && !id.endsWith(".json"),
    );
    const mechanics = new Set([...BARE_MECHANICS, ...dotted]);

    expect([...mechanics].filter((id) => id !== undefined && !MECHANIC_MESSAGES.has(id))).toEqual(
      [],
    );
    expect([...MECHANIC_MESSAGES.keys()].filter((id) => !mechanics.has(id))).toEqual([]);
  });
});
