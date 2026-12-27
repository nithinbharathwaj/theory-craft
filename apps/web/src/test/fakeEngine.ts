import type { EngineClient } from "../engine/Engine.ts";
import { buildTreeModel } from "../features/tree/render/model.ts";
import type { CalcResult, ClassInfo, EngineInfo } from "../engine/contract.ts";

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

export function fakeEngine(
  overrides: Partial<
    Pick<
      EngineClient,
      | "load"
      | "classes"
      | "calculate"
      | "explain"
      | "tree"
      | "editTree"
      | "treePath"
      | "editXml"
      | "treeVariant"
      | "treeSpec"
    >
  > = {},
): EngineClient {
  return {
    restarts: 0,
    load: () => Promise.resolve(ENGINE_INFO),
    classes: () => Promise.resolve([WITCH]),
    calculate: () => Promise.resolve(CALC_RESULT),
    tree: () => Promise.resolve(TREE),
    editTree: () => Promise.resolve({ ops: [] }),
    treePath: () => Promise.resolve({ path: null }),
    editXml: (xml) => Promise.resolve({ xml }),
    treeVariant: () => Promise.resolve({ variant: null }),
    treeSpec: () => Promise.resolve({ classId: 1, ascendancy: null }),
    explain: () => Promise.resolve(null),
    dispose: () => undefined,
    ...overrides,
  };
}
