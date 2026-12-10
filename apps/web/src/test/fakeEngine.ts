import type { EngineClient } from "../engine/Engine.ts";
import type { CalcResult, EngineInfo } from "../engine/contract.ts";

export const ENGINE_INFO: EngineInfo = { kind: "mock", pobCommit: "0ed218c5", treeVersion: "0_5" };
export const CALC_RESULT: CalcResult = {
  output: { Life: 100 },
  diagnostics: [],
  timings: { totalMs: 1 },
};

export function fakeEngine(
  overrides: Partial<Pick<EngineClient, "load" | "calculate">> = {},
): EngineClient {
  return {
    restarts: 0,
    load: () => Promise.resolve(ENGINE_INFO),
    calculate: () => Promise.resolve(CALC_RESULT),
    dispose: () => undefined,
    ...overrides,
  };
}
