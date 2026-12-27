// @vitest-environment node
import { readFileSync, readdirSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { describeImportFailure } from "../features/import/importErrors.ts";
import { toCalcResult } from "./adapt.ts";
import { CalcResultSchema, ConfigStateSchema, type NumericOutputKey } from "./contract.ts";
import { MECHANIC_MESSAGES } from "./mechanics.ts";
import { RawCalculationSchema, RawEngineErrorSchema } from "./wasmPayload.ts";

const SAMPLES = new URL("../../../../crates/wasm/tests/samples/", import.meta.url);
const ENGINE_SOURCE = new URL("../../../../crates/engine/src/", import.meta.url);
const BARE_MECHANICS = ["items", "skills", "party"];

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
    } else if (name.startsWith("config-state-")) {
      expect(ConfigStateSchema.safeParse(sample(name)).success).toBe(true);
    } else {
      throw new Error(`${name} is not result-*, error-* or config-state-*.json; classify it`);
    }
  });

  it("result-clean has every stat the sidebar shows for an empty build", () => {
    const raw = RawCalculationSchema.parse(sample("result-clean.json"));
    expect(IN_EVERY_BUILD.filter((key) => typeof raw.output[key] !== "number")).toEqual([]);
  });

  it("config-state-new has the default boss preset's placeholders and coverage", () => {
    const state = ConfigStateSchema.parse(sample("config-state-new.json"));
    expect(state.placeholders.enemyFireResist).toBe(50);
    expect(state.inputs.enemyIsBoss).toBe("Pinnacle");
    expect(state.modelled.presetBossSkills).toEqual({ status: "partial", values: ["None"] });
    expect(state.unknownPlaceholders).toEqual([]);
  });

  it("config-state-uber-fireball has unknown placeholders and skill types", () => {
    const state = ConfigStateSchema.parse(sample("config-state-uber-fireball.json"));
    expect(state.unknownPlaceholders).toEqual(["enemyArmour", "enemyEvasion"]);
    expect(state.placeholders).not.toHaveProperty("enemyArmour");
    expect(state.used.skillTypes.length).toBeGreaterThan(0);
  });

  it("config-state-boss-skill leaves the boss skill's damage type unknown", () => {
    const state = ConfigStateSchema.parse(sample("config-state-boss-skill.json"));
    expect(state.unknownInputs).toEqual(["enemyDamageType"]);
    expect(state.inputs).not.toHaveProperty("enemyDamageType");
    expect(state.unknownPlaceholders).toContain("enemyFireDamage");
  });

  it.each<[string, readonly (string | number)[]]>([
    ["the state", []],
    ["a coverage", ["modelled", "conditionMoving"]],
    ["the used sets", ["used"]],
  ])("rejects a field the config state contract does not name on %s", (_, path) => {
    const state = sample("config-state-new.json");
    expect(ConfigStateSchema.safeParse(state).success).toBe(true);
    expect(ConfigStateSchema.safeParse(withField(state, path)).success).toBe(false);
  });

  it.each<[string, string, readonly (string | number)[]]>([
    ["a calculation", "result-clean.json", []],
    ["a diagnostic", "result-mod-line.json", ["diagnostics", 0]],
    ["a line origin", "result-mod-line.json", ["diagnostics", 0, "origin"]],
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
