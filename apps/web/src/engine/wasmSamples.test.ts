// @vitest-environment node
import { readFileSync, readdirSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { describeImportFailure } from "../features/import/importErrors.ts";
import { toCalcResult } from "./adapt.ts";
import {
  CalcResultSchema,
  type NumericOutputKey,
  OP_FAULTS,
  TreeOpsSchema,
  TreePathSchema,
  TreeSpecSchema,
  TreeVariantSchema,
  TreeXmlSchema,
} from "./contract.ts";
import { MECHANIC_MESSAGES } from "./mechanics.ts";
import { RawCalculationSchema, RawComparisonSchema, RawEngineErrorSchema } from "./wasmPayload.ts";

const SAMPLES = new URL("../../../../crates/wasm/tests/samples/", import.meta.url);
const ENGINE_SOURCE = new URL("../../../../crates/engine/src/", import.meta.url);
const OPS_SOURCE = new URL("../../../../crates/build/src/ops.rs", import.meta.url);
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

function text(name: string): string {
  return readFileSync(new URL(name, SAMPLES), "utf8");
}

function outsideSpec(xml: string): string {
  return xml
    .replace(/<Spec [^>]*>[\s\S]*?<\/Spec>/, "<Spec/>")
    .replace(/ ascendClassName="[^"]*"/, "");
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
    } else {
      throw new Error(`${name} is neither result-*.json nor error-*.json; classify it`);
    }
  });

  it("diff/result parses, and its deltas name stats of its output", () => {
    const { deltas, ...raw } = RawComparisonSchema.parse(sample("diff/result.json"));
    expect(CalcResultSchema.safeParse(toCalcResult(raw, 1)).success).toBe(true);
    expect(deltas.length).toBeGreaterThan(0);
    expect(deltas.filter(({ stat, compare }) => raw.output[stat] !== compare)).toEqual([]);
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

  it("pathing samples parse as the ops, the path and an InvalidOp with its fault", () => {
    const { ops } = TreeOpsSchema.parse(sample("pathing/ops.json"));
    const { path } = TreePathSchema.parse(sample("pathing/path.json"));
    const refused = RawEngineErrorSchema.parse(sample("pathing/error-invalid-op.json"));

    expect(ops.map((op) => op.node_id)).toEqual(path?.toReversed());
    expect(refused).toEqual({
      source: "build",
      error: { kind: "InvalidOp", fault: "NotAllocated" },
    });
  });

  it("pathing/edit-xml rewrites only the active spec and the ascendancy name of pathing/edit-input", () => {
    const input = text("pathing/edit-input.xml").replace(/\n$/, "");
    const { xml } = TreeXmlSchema.parse(sample("pathing/edit-xml.json"));

    expect(input).toContain('nodes="54447 44871,"');
    expect(input.match(/<Overrides>/g)).toHaveLength(2);
    expect(input.match(/<AttributeOverride /g)).toHaveLength(2);
    expect(outsideSpec(xml)).toBe(outsideSpec(input));
    expect(xml).toContain('ascendClassName="Blood Mage"');
    expect(xml).toContain('ascendancyInternalId="Witch2"');
    expect(xml).toContain('nodes="44871,54447,59822"');
    expect(xml).not.toContain("VariantOverride");
    expect(xml.match(/<AttributeOverride /g)).toHaveLength(1);
  });

  it("pathing/variant and pathing/spec parse as what the engine reads from a build", () => {
    expect(TreeVariantSchema.parse(sample("pathing/variant.json"))).toEqual({ variant: 20051 });
    expect(TreeSpecSchema.parse(sample("pathing/spec.json"))).toEqual({
      classId: 3,
      ascendancy: "Duelist1",
    });
  });

  it("names every OpFault the engine has, and no other", () => {
    const source = readFileSync(OPS_SOURCE, "utf8");
    const body = /pub enum OpFault \{([\s\S]*?)\n\}/.exec(source)?.[1] ?? "";
    const variants = Array.from(body.matchAll(/^\s{4}([A-Z]\w*),$/gm), (m) => m[1]);

    expect(variants).toEqual([...OP_FAULTS]);
  });
});
