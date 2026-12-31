// @vitest-environment node
import { readFileSync, writeFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { type ClassInfo, type PlannerImport, PlannerImportSchema } from "../../engine/contract.ts";
import type { DocumentCharacter } from "../build/buildDocument.ts";
import { plannerBuildXml } from "./plannerXml.ts";

const SAMPLES = new URL("../../../../../crates/wasm/tests/samples/", import.meta.url);

const DUELIST: ClassInfo = {
  id: 3,
  name: "Duelist",
  base: { str: 11, dex: 11, int: 7 },
  startNode: 50986,
  ascendancies: [
    { index: 1, internalId: "Duelist1", name: "Master at Arms", startNode: 62386, replaces: null },
  ],
};

const MASTER_AT_ARMS: DocumentCharacter = {
  class: DUELIST,
  ascendancy: DUELIST.ascendancies[0] ?? null,
  level: 1,
};

const EMPTY: PlannerImport = {
  name: null,
  class: 3,
  ascendancy: null,
  file_passives: 0,
  nodes: [50986],
  weapon_sets: [],
  attribute_overrides: [],
  variant_overrides: [],
  notes: [],
  groups: [],
  warnings: {
    unknown_passives: [],
    unknown_gems: [],
    ascendancy: { kind: "missing" },
    disconnected: [],
    unsupported: [],
    replaced_invalid_utf8: false,
  },
};

const NO_ASCENDANCY: DocumentCharacter = { class: DUELIST, ascendancy: null, level: 7 };

function spec(xml: string): string {
  const match = /<Spec [^>]*>\n([\s\S]*?)\n {4}<\/Spec>/.exec(xml);
  if (match?.[1] === undefined) throw new Error("no Spec element");
  return match[1];
}

describe("plannerBuildXml", () => {
  it("writes the Duelist sample import as the committed build XML", () => {
    const sample: unknown = JSON.parse(
      readFileSync(new URL("planner-import-duelist.json", SAMPLES), "utf8"),
    );
    const xml = plannerBuildXml(PlannerImportSchema.parse(sample), MASTER_AT_ARMS, "1_0");
    const committed = new URL("planner-duelist.xml", SAMPLES);
    if (process.env.TC_BLESS_SAMPLES === "1") writeFileSync(committed, xml);
    expect(xml).toBe(readFileSync(committed, "utf8"));
  });

  it("writes an empty import with only the sockets and an empty attribute override", () => {
    const xml = plannerBuildXml(EMPTY, NO_ASCENDANCY, "1_0");
    expect(spec(xml)).toBe(
      [
        "      <Sockets/>",
        "      <Overrides>",
        '        <AttributeOverride strNodes="" dexNodes="" intNodes=""/>',
        "      </Overrides>",
      ].join("\n"),
    );
    expect(xml).toContain('<Build level="7" className="Duelist" ascendClassName="None"');
    expect(xml).toContain('    <SkillSet id="1"/>\n');
  });

  it("groups weapon sets by set and leaves out empty notes", () => {
    const planner: PlannerImport = {
      ...EMPTY,
      weapon_sets: [
        { node_id: 4, weapon_set: 3 },
        { node_id: 5, weapon_set: 1 },
        { node_id: 6, weapon_set: 3 },
      ],
      notes: [
        { node_id: 4, text: "" },
        { node_id: 5, text: "a\nb" },
      ],
    };
    const lines = spec(plannerBuildXml(planner, NO_ASCENDANCY, "1_0")).split("\n");
    expect(lines.slice(0, 2)).toEqual([
      '      <WeaponSet1 nodes="5"/>',
      '      <WeaponSet3 nodes="4,6"/>',
    ]);
    expect(lines.slice(-4)).toEqual([
      "      <Notes>",
      '        <Note nodeId="5">a',
      "b</Note>",
      "      </Notes>",
    ]);
  });

  it("refuses a character of another class or ascendancy", () => {
    expect(() => plannerBuildXml(EMPTY, MASTER_AT_ARMS, "1_0")).toThrow(
      "the character is not the imported class and ascendancy",
    );
    expect(() => plannerBuildXml({ ...EMPTY, class: 1 }, NO_ASCENDANCY, "1_0")).toThrow(
      "the character is not the imported class and ascendancy",
    );
  });
});
