import type { EngineClient } from "../engine/Engine.ts";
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

export function fakeEngine(
  overrides: Partial<Pick<EngineClient, "load" | "classes" | "calculate" | "explain">> = {},
): EngineClient {
  return {
    restarts: 0,
    load: () => Promise.resolve(ENGINE_INFO),
    classes: () => Promise.resolve([WITCH]),
    calculate: () => Promise.resolve(CALC_RESULT),
    explain: () => Promise.resolve(null),
    dispose: () => undefined,
    ...overrides,
  };
}
