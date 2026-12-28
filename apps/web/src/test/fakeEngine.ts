import type { EngineClient } from "../engine/Engine.ts";
import { buildTreeModel } from "../features/tree/render/model.ts";
import type { CalcResult, ClassInfo, ConfigSection, EngineInfo } from "../engine/contract.ts";

export const ENGINE_INFO: EngineInfo = { kind: "wasm", pobCommit: "0ed218c5", treeVersion: "0_5" };
export const CALC_RESULT: CalcResult = {
  output: { Life: 100 },
  diagnostics: [],
  skillFlags: [],
  allocatedNodes: [],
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

export const TREE = buildTreeModel(
  [
    {
      id: 54447,
      position: { x: 0, y: 0 },
      kind: "classStart",
      hasEffectArt: false,
      group: 1,
      name: "WITCH",
      ascendancy: null,
      art: { icon: null, overlay: null, effect: null },
      unlockConstraint: [],
      classes: ["Witch", "Sorceress"],
      variants: [],
      variantRequirement: null,
      stats: [],
    },
  ],
  [],
);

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
      | "load"
      | "classes"
      | "configOptions"
      | "calculate"
      | "explain"
      | "tree"
      | "editTree"
      | "treePath"
      | "editXml"
      | "treeVariant"
      | "treeSpec"
      | "diff"
    >
  > = {},
): EngineClient {
  return {
    restarts: 0,
    load: () => Promise.resolve(ENGINE_INFO),
    classes: () => Promise.resolve([WITCH]),
    configOptions: () => Promise.resolve(CONFIG_SECTIONS),
    calculate: () => Promise.resolve(CALC_RESULT),
    tree: () => Promise.resolve(TREE),
    editTree: () => Promise.resolve({ ops: [] }),
    treePath: () => Promise.resolve({ path: null }),
    editXml: (xml) => Promise.resolve({ xml }),
    treeVariant: () => Promise.resolve({ variant: null }),
    treeSpec: () => Promise.resolve({ classId: 1, ascendancy: null }),
    diff: () => Promise.resolve({ deltas: [], result: CALC_RESULT }),
    explain: () => Promise.resolve(null),
    dispose: () => undefined,
    ...overrides,
  };
}
