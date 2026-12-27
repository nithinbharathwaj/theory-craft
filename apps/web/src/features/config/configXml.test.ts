import { describe, expect, it } from "vitest";

import type { ConfigValue } from "../../engine/contract.ts";
import { ConfigXmlError, readConfig, writeConfigInputs } from "./configXml.ts";

const EXPORTS: Readonly<Record<string, string>> = import.meta.glob(
  "../../../../../tests/crosscheck/golden/L4/custom-defences-monk-l50/build.xml",
  { query: "?raw", import: "default", eager: true },
);

function build(config: string): string {
  return `<?xml version="1.0" encoding="UTF-8"?>\n<PathOfBuilding2><Build level="1"/>${config}</PathOfBuilding2>`;
}

const TWO_SETS = build(
  '<Config activeConfigSet="2">' +
    '<ConfigSet id="1"><Input name="enemyLevel" number="70"/></ConfigSet>' +
    '<ConfigSet id="2">' +
    '<Input name="enemyLevel" number="83"/>' +
    '<Input name="enemyIsBoss" string="Pinnacle"/>' +
    '<Input name="usePowerCharges" boolean="true"/>' +
    '<Input name="conditionMoving" boolean="false"/>' +
    '<Input name="cleared" number="5"/><Input name="cleared" number="nil"/>' +
    '<Placeholder name="enemyArmour" number="1200"/>' +
    '<Placeholder name="presetBossSkills" string="None"/>' +
    "</ConfigSet></Config>",
);

describe("readConfig", () => {
  it("reads the inputs and placeholders of the active config set", () => {
    const { inputs, placeholders } = readConfig(TWO_SETS);

    expect([...inputs]).toEqual([
      ["enemyLevel", 83],
      ["enemyIsBoss", "Pinnacle"],
      ["usePowerCharges", true],
      ["conditionMoving", false],
      ["presetBossSkills", "None"],
    ]);
    expect([...placeholders]).toEqual([["enemyArmour", 1200]]);
  });

  it("falls back to the first set when the active id names none", () => {
    const xml = TWO_SETS.replace('activeConfigSet="2"', 'activeConfigSet="9"');

    expect([...readConfig(xml).inputs]).toEqual([["enemyLevel", 70]]);
  });

  it("reads a build without a config as having no inputs", () => {
    const { inputs, placeholders } = readConfig(build(""));

    expect(inputs.size + placeholders.size).toBe(0);
  });

  it("throws ConfigXmlError for XML that does not parse", () => {
    expect(() => readConfig("<PathOfBuilding2><Config>")).toThrow(ConfigXmlError);
  });
});

describe("writeConfigInputs", () => {
  it("replaces, adds and removes inputs of the active set only", () => {
    const xml = writeConfigInputs(
      TWO_SETS,
      new Map<string, ConfigValue | undefined>([
        ["enemyLevel", 90],
        ["usePowerCharges", undefined],
        ["resistancePenalty", -30],
        ["enemyIsBoss", "None"],
        ["conditionMoving", true],
      ]),
    );

    expect([...readConfig(xml).inputs]).toEqual([
      ["presetBossSkills", "None"],
      ["enemyLevel", 90],
      ["resistancePenalty", -30],
      ["enemyIsBoss", "None"],
      ["conditionMoving", true],
    ]);
    expect(readConfig(xml.replace('activeConfigSet="2"', 'activeConfigSet="1"')).inputs).toEqual(
      new Map([["enemyLevel", 70]]),
    );
    expect(xml).toContain('<Input name="resistancePenalty" number="-30"/>');
  });

  it("creates the config and its set when the build has none", () => {
    const xml = writeConfigInputs(build(""), new Map([["usePowerCharges", true]]));

    expect(xml).toContain(
      '<Config activeConfigSet="1"><ConfigSet id="1"><Input name="usePowerCharges" boolean="true"/></ConfigSet></Config>',
    );
  });

  it("escapes text values", () => {
    const xml = writeConfigInputs(build(""), new Map([["note", 'a "b" <c> & d']]));

    expect(readConfig(xml).inputs.get("note")).toBe('a "b" <c> & d');
  });
});

describe("writeConfigInputs on a Path of Building export", () => {
  const exported = Object.values(EXPORTS)[0] ?? "";
  const withSecondSet = exported.replace(
    "</Config>",
    '<ConfigSet id="2" title="Bossing"><Input name="enemyIsBoss" string="Uber"/></ConfigSet></Config>',
  );

  function parts(xml: string) {
    const doc = new DOMParser().parseFromString(xml, "application/xml");
    const serialize = (element: Element) => new XMLSerializer().serializeToString(element);
    const config = doc.getElementsByTagName("Config")[0];
    return {
      outside: Array.from(doc.documentElement.children)
        .filter((element) => element !== config)
        .map(serialize),
      placeholders: Array.from(doc.getElementsByTagName("Placeholder")).map(serialize),
      blocks: Array.from(doc.getElementsByTagName("CustomModifierBlock")).map(serialize),
      sets: Array.from(doc.getElementsByTagName("ConfigSet")).length,
      secondSet: serialize(doc.getElementsByTagName("ConfigSet")[1] ?? doc.documentElement),
    };
  }

  it("keeps the placeholders, custom modifier blocks, other sets and the rest of the build", () => {
    expect(exported).toContain("<CustomModifierBlock");

    const xml = writeConfigInputs(withSecondSet, new Map([["enemyFireResist", 0]]));

    const before = parts(withSecondSet);
    const after = parts(xml);
    expect(after.outside).toEqual(before.outside);
    expect(after.placeholders).toEqual(before.placeholders);
    expect(after.placeholders.length).toBeGreaterThan(10);
    expect(after.blocks).toEqual(before.blocks);
    expect(after.sets).toBe(2);
    expect(after.secondSet).toBe(before.secondSet);
    expect(readConfig(xml).inputs.get("enemyFireResist")).toBe(0);
    expect(readConfig(xml).inputs.get("customMods")).toBe(
      readConfig(withSecondSet).inputs.get("customMods"),
    );
  });
});
