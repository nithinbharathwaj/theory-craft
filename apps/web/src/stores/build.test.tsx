import { describe, expect, it } from "vitest";

import type { EngineClient } from "../engine/Engine.ts";
import { EngineError } from "../engine/EngineError.ts";
import type { BuildText, CalcResult, EngineInfo } from "../engine/contract.ts";
import { createBuildStore } from "./build.tsx";

const INFO: EngineInfo = { kind: "mock", pobCommit: "0ed218c5", treeVersion: "0_5" };
const RESULT: CalcResult = { output: { Life: 100 }, diagnostics: [], timings: { totalMs: 1 } };
const BUILD: BuildText = { format: "code", text: "eJw" };
const CORRUPT = new EngineError({ source: "build", error: { kind: "Corrupt" } });

function fakeEngine(
  overrides: Partial<Pick<EngineClient, "load" | "calculate">> = {},
): EngineClient {
  return {
    restarts: 0,
    load: () => Promise.resolve(INFO),
    calculate: () => Promise.resolve(RESULT),
    dispose: () => undefined,
    ...overrides,
  };
}

describe("createBuildStore", () => {
  it("startEngine records the engine info once loaded", async () => {
    const store = createBuildStore({ engine: fakeEngine() });

    await store.getState().startEngine();

    expect(store.getState()).toMatchObject({ engineStatus: "ready", engineInfo: INFO });
  });

  it("startEngine marks the engine unavailable after a typed engine failure", async () => {
    const store = createBuildStore({ engine: fakeEngine({ load: () => Promise.reject(CORRUPT) }) });

    await store.getState().startEngine();

    expect(store.getState().engineStatus).toBe("unavailable");
  });

  it("startEngine rethrows an unexpected error after marking the engine unavailable", async () => {
    const bug = new TypeError("bug");
    const store = createBuildStore({ engine: fakeEngine({ load: () => Promise.reject(bug) }) });

    await expect(store.getState().startEngine()).rejects.toBe(bug);
    expect(store.getState().engineStatus).toBe("unavailable");
  });

  it("importBuild stores the result under a new id", async () => {
    const store = createBuildStore({ engine: fakeEngine(), newId: () => "b1" });

    const build = await store.getState().importBuild(BUILD);

    expect(build).toEqual({ id: "b1", input: BUILD, result: RESULT });
    expect(store.getState()).toMatchObject({ build, engineStatus: "ready" });
  });

  it("importBuild rethrows a failure and keeps the previous build", async () => {
    let calls = 0;
    const engine = fakeEngine({
      calculate: () => (++calls === 1 ? Promise.resolve(RESULT) : Promise.reject(CORRUPT)),
    });
    const store = createBuildStore({ engine, newId: () => `b${String(calls)}` });
    const first = await store.getState().importBuild(BUILD);

    await expect(store.getState().importBuild(BUILD)).rejects.toBe(CORRUPT);
    expect(store.getState()).toMatchObject({ build: first, engineStatus: "ready" });
  });
});
