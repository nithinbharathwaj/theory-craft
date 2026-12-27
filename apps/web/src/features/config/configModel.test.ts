import { describe, expect, it } from "vitest";

import type { ConfigOption, ConfigSection, ConfigValue } from "../../engine/contract.ts";
import { CONFIG_SECTIONS } from "../../test/fakeEngine.ts";
import {
  type ConfigFilters,
  MAYBE_NOT_RELEVANT,
  NOT_RELEVANT,
  changedInputs,
  configDefaults,
  describeValue,
  inputToSave,
  optionState,
  parseNumberEntry,
  sentenceCase,
  viewSections,
} from "./configModel.ts";
import type { SavedConfig } from "./configXml.ts";

const DEFAULTS = configDefaults(CONFIG_SECTIONS);
const ALL: ConfigFilters = { query: "", changedOnly: false, showAll: false };

function saved(
  inputs: Readonly<Record<string, ConfigValue>> = {},
  placeholders: Readonly<Record<string, number>> = {},
): SavedConfig {
  return {
    inputs: new Map(Object.entries(inputs)),
    placeholders: new Map(Object.entries(placeholders)),
  };
}

function option(name: string): ConfigOption {
  const found = CONFIG_SECTIONS.flatMap((s) => s.entries).find(
    (e): e is ConfigOption => e.kind === "option" && e.var === name,
  );
  if (found === undefined) throw new Error(`no option ${name}`);
  return found;
}

function rows(config: SavedConfig, filters: ConfigFilters = ALL) {
  return viewSections(CONFIG_SECTIONS, config, DEFAULTS, filters).flatMap((section) =>
    section.groups.flatMap((group) =>
      group.rows.map((row) => [section.title, group.label, row.option.var, row.dimmed, row.note]),
    ),
  );
}

describe("optionState", () => {
  it("counts a saved input that differs from the default as changed", () => {
    expect(
      optionState(option("resistancePenalty"), saved({ resistancePenalty: 0 }), DEFAULTS),
    ).toEqual({
      saved: 0,
      defaultValue: -60,
      changed: true,
      relevance: "relevant",
    });
  });

  it("does not count a saved input equal to the default as changed", () => {
    const state = optionState(
      option("usePowerCharges"),
      saved({ usePowerCharges: false }),
      DEFAULTS,
    );

    expect(state.changed).toBe(false);
  });

  it("takes a saved placeholder as the default, as PoB does", () => {
    const state = optionState(
      option("enemyLevel"),
      saved({ enemyLevel: 83 }, { enemyLevel: 83 }),
      DEFAULTS,
    );

    expect(state).toMatchObject({ defaultValue: 83, changed: false });
  });

  it.each<[string, string, Readonly<Record<string, ConfigValue>>, string]>([
    ["an ungated option", "resistancePenalty", {}, "relevant"],
    [
      "an option whose parent is set",
      "overridePowerCharges",
      { usePowerCharges: true },
      "relevant",
    ],
    ["an option whose parent is unset", "overridePowerCharges", {}, "irrelevant"],
    [
      "an option whose parent is false",
      "overridePowerCharges",
      { usePowerCharges: false },
      "irrelevant",
    ],
  ])("rates %s", (_, name, inputs, relevance) => {
    expect(optionState(option(name), saved(inputs), DEFAULTS).relevance).toBe(relevance);
  });

  it("rates an option gated on the build as unknown", () => {
    expect(optionState(option("conditionEnemyShocked"), saved(), DEFAULTS).relevance).toBe(
      "unknown",
    );
  });
});

describe("configDefaults", () => {
  it("lets the last option that sets an input give its default", () => {
    const sections: readonly ConfigSection[] = [
      {
        title: "General",
        column: 1,
        entries: [
          option("enemyLevel"),
          { ...option("enemyLevel"), defaultValue: 5, defaultPlaceholder: 70 },
        ],
      },
    ];

    expect(configDefaults(sections).get("enemyLevel")).toEqual({ value: 5, placeholder: 70 });
  });
});

describe("viewSections", () => {
  it("shows relevant options and hides build-gated and unmet parent-gated ones", () => {
    expect(rows(saved())).toEqual([
      ["General", undefined, "resistancePenalty", false, undefined],
      ["General", undefined, "usePowerCharges", false, undefined],
      ["Enemy stats", undefined, "enemyLevel", false, undefined],
    ]);
  });

  it("shows build-gated options dimmed under show all, but never parent-gated ones", () => {
    expect(rows(saved(), { ...ALL, showAll: true })).toContainEqual([
      "Enemy stats",
      "Shock:",
      "conditionEnemyShocked",
      true,
      MAYBE_NOT_RELEVANT,
    ]);
    expect(rows(saved(), { ...ALL, showAll: true }).map((row) => row[2])).not.toContain(
      "overridePowerCharges",
    );
  });

  it("keeps a changed option visible when its parent is unset, marked as not affecting the build", () => {
    expect(rows(saved({ overridePowerCharges: 2 }))).toContainEqual([
      "General",
      undefined,
      "overridePowerCharges",
      false,
      NOT_RELEVANT,
    ]);
  });

  it("filters by label, case-insensitively, and by changed only", () => {
    expect(rows(saved(), { ...ALL, query: "  POWER " }).map((row) => row[2])).toEqual([
      "usePowerCharges",
    ]);
    expect(
      rows(saved({ enemyLevel: 80 }), { ...ALL, changedOnly: true }).map((row) => row[2]),
    ).toEqual(["enemyLevel"]);
  });

  it("drops sections left empty", () => {
    expect(viewSections(CONFIG_SECTIONS, saved(), DEFAULTS, { ...ALL, query: "nothing" })).toEqual(
      [],
    );
  });
});

describe("changedInputs", () => {
  it("names each changed input once", () => {
    const config = saved({ enemyLevel: 80, usePowerCharges: false, resistancePenalty: 0 });

    expect([...changedInputs(CONFIG_SECTIONS, config, DEFAULTS)]).toEqual([
      "resistancePenalty",
      "enemyLevel",
    ]);
  });
});

describe("parseNumberEntry", () => {
  it.each([
    ["count", "", { ok: true, value: undefined }],
    ["count", " 12 ", { ok: true, value: 12 }],
    ["count", "9999999", { ok: true, value: 9999999 }],
    ["count", "10000000", { ok: false, message: "Enter a whole number from 0 to 9999999." }],
    ["count", "-1", { ok: false, message: "Enter a whole number from 0 to 9999999." }],
    ["integer", "-999999", { ok: true, value: -999999 }],
    [
      "countAllowZero",
      "-1000000",
      { ok: false, message: "Enter a whole number from -999999 to 9999999." },
    ],
    ["float", "2.5", { ok: true, value: 2.5 }],
    ["float", "1.2.3", { ok: false, message: "Enter a number from 0 to 9999999." }],
  ] as const)("reads %s %j", (kind, text, expected) => {
    expect(parseNumberEntry(kind, text)).toEqual(expected);
  });
});

describe("inputToSave", () => {
  it("saves nothing for the default and the value otherwise", () => {
    const state = optionState(option("resistancePenalty"), saved(), DEFAULTS);

    expect(inputToSave(-60, state)).toBeUndefined();
    expect(inputToSave(0, state)).toBe(0);
  });
});

describe("describeValue", () => {
  it("names list items by label and check boxes as on or off", () => {
    expect(describeValue(option("resistancePenalty").control, -60)).toBe("Endgame (-60%)");
    expect(describeValue(option("usePowerCharges").control, false)).toBe("off");
    expect(describeValue(option("enemyLevel").control, 83)).toBe("83");
  });
});

describe("sentenceCase", () => {
  it("lowers capitalised words after the first and keeps acronyms", () => {
    expect(sentenceCase("For Effective DPS")).toBe("For effective DPS");
    expect(sentenceCase("When In Combat")).toBe("When in combat");
  });
});
