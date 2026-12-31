import type { EngineClient } from "../engine/Engine.ts";
import type {
  CalcResult,
  ClassInfo,
  ConfigSection,
  EngineInfo,
  PlannerImport,
} from "../engine/contract.ts";

export const ENGINE_INFO: EngineInfo = { kind: "wasm", pobCommit: "0ed218c5", treeVersion: "0_5" };
export const CALC_RESULT: CalcResult = {
  output: { Life: 100 },
  diagnostics: [],
  timings: { totalMs: 1 },
};

export const WITCH: ClassInfo = {
  id: 1,
  name: "Witch",
  base: { str: 7, dex: 7, int: 15 },
  startNode: 54447,
  ascendancies: [
    { index: 1, internalId: "Witch1", name: "Infernalist", startNode: 32699, replaces: null },
    { index: 2, internalId: "Witch2", name: "Blood Mage", startNode: 59822, replaces: null },
    { index: 3, internalId: "Witch3", name: "Lich", startNode: 23710, replaces: null },
    { index: 4, internalId: "Witch3b", name: "Abyssal Lich", startNode: 23710, replaces: "Lich" },
  ],
};

export const PLANNER_IMPORT: PlannerImport = {
  name: "Plan",
  class: 1,
  ascendancy: "Witch1",
  file_passives: 2,
  nodes: [32699, 44871, 54447],
  weapon_sets: [{ node_id: 44871, weapon_set: 1 }],
  attribute_overrides: [{ node_id: 56216, attribute: "Dexterity" }],
  variant_overrides: [],
  notes: [{ node_id: 56216, text: "Dexterity" }],
  groups: [
    {
      gems: [
        {
          gem_id: "Metadata/Items/Gems/SkillGemArc",
          variant_id: "Arc",
          skill_id: "ArcPlayer",
          name_spec: "Arc",
          level: 20,
          quality: 0,
        },
      ],
    },
  ],
  warnings: {
    unknown_passives: ["nope"],
    unknown_gems: [],
    ascendancy: null,
    disconnected: [
      { node_id: 56216, name: "Attribute", kind: "attribute", string_id: "intelligence21" },
    ],
    unsupported: [],
    replaced_invalid_utf8: false,
  },
};

const NO_GATES = { gates: [], legacy: false, hideIfInvalid: false } as const;

export const CONFIG_SECTIONS: readonly ConfigSection[] = [
  {
    title: "General",
    column: 1,
    entries: [
      {
        kind: "option",
        var: "resistancePenalty",
        label: "Elemental Resistance penalty:",
        help: null,
        control: {
          kind: "list",
          items: [
            { label: "Act 1 (0%)", value: 0 },
            { label: "Endgame (-60%)", value: -60 },
          ],
        },
        defaultValue: -60,
        defaultPlaceholder: null,
        ...NO_GATES,
      },
      {
        kind: "option",
        var: "usePowerCharges",
        label: "Do you use Power Charges?",
        help: "Power charges grant critical strike chance.",
        control: { kind: "check" },
        defaultValue: false,
        defaultPlaceholder: null,
        ...NO_GATES,
      },
      {
        kind: "option",
        var: "overridePowerCharges",
        label: "# of Power Charges (if not maximum):",
        help: null,
        control: { kind: "count" },
        defaultValue: 0,
        defaultPlaceholder: null,
        ...NO_GATES,
        gates: [{ kind: "Option", names: ["usePowerCharges"] }],
      },
    ],
  },
  {
    title: "Enemy Stats",
    column: 2,
    entries: [
      {
        kind: "option",
        var: "enemyLevel",
        label: "Enemy Level:",
        help: null,
        control: { kind: "count" },
        defaultValue: 0,
        defaultPlaceholder: null,
        ...NO_GATES,
      },
      { kind: "label", text: "Shock:", gates: [{ kind: "Cond", names: ["Shocked"] }] },
      {
        kind: "option",
        var: "conditionEnemyShocked",
        label: "Is the enemy Shocked?",
        help: null,
        control: { kind: "check" },
        defaultValue: false,
        defaultPlaceholder: null,
        ...NO_GATES,
        gates: [{ kind: "EnemyCond", names: ["Shocked"] }],
      },
    ],
  },
];

export function fakeEngine(
  overrides: Partial<
    Pick<
      EngineClient,
      "load" | "classes" | "configOptions" | "calculate" | "explain" | "importPlanner"
    >
  > = {},
): EngineClient {
  return {
    restarts: 0,
    load: () => Promise.resolve(ENGINE_INFO),
    classes: () => Promise.resolve([WITCH]),
    configOptions: () => Promise.resolve(CONFIG_SECTIONS),
    calculate: () => Promise.resolve(CALC_RESULT),
    explain: () => Promise.resolve(null),
    importPlanner: () => Promise.resolve(PLANNER_IMPORT),
    dispose: () => undefined,
    ...overrides,
  };
}
