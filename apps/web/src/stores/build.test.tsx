import { describe, expect, it } from "vitest";

import type { EngineClient } from "../engine/Engine.ts";
import { EngineError } from "../engine/EngineError.ts";
import type {
  Breakdown,
  BuildText,
  CalcResult,
  ClassInfo,
  EngineInfo,
  TreeChange,
} from "../engine/contract.ts";
import { NewCharacterError, newBuildXml } from "../features/new-build/buildXml.ts";
import {
  CALC_RESULT as RESULT,
  ENGINE_INFO as INFO,
  TREE,
  WITCH,
  fakeEngine,
} from "../test/fakeEngine.ts";
import { replaceCharacter } from "../lib/library/characterXml.ts";
import { exportCode } from "../lib/library/exportCode.ts";
import {
  type BuildLibrary,
  type SavedBuild,
  createMemoryLibrary,
} from "../lib/library/savedBuild.ts";
import { BuildNotSavedError, type EngineStatus, createBuildStore } from "./build.tsx";

const BUILD: BuildText = { format: "code", text: "eJw" };
const CORRUPT = new EngineError({ source: "build", error: { kind: "Corrupt" } });
const CRASHED = new EngineError({ source: "worker", kind: "crashed" });

function deferred<T>() {
  let settle: (value: T) => void = () => undefined;
  let fail: (reason: unknown) => void = () => undefined;
  const promise = new Promise<T>((resolve, reject) => {
    settle = resolve;
    fail = reject;
  });
  return { promise, resolve: settle, reject: fail };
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
    const store = createBuildStore({ engine: fakeEngine(), newId: () => "b1", now: () => 42 });

    const build = await store.getState().importBuild(BUILD);

    expect(build).toEqual({
      id: "b1",
      origin: "import",
      input: BUILD,
      result: RESULT,
      createdAt: 42,
    });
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

  it("importBuild after a failed startEngine records the engine info and marks it ready", async () => {
    let loads = 0;
    const engine = fakeEngine({
      load: () => (++loads === 1 ? Promise.reject(CRASHED) : Promise.resolve(INFO)),
    });
    const store = createBuildStore({ engine });
    await store.getState().startEngine();

    await store.getState().importBuild(BUILD);

    expect(store.getState()).toMatchObject({ engineStatus: "ready", engineInfo: INFO });
  });

  it("importBuild while startEngine is loading stays calculating until its result arrives", async () => {
    const load = deferred<EngineInfo>();
    const result = deferred<CalcResult>();
    const calculated: BuildText[] = [];
    const engine = fakeEngine({
      load: () => load.promise,
      calculate: (input) => {
        calculated.push(input);
        return result.promise;
      },
    });
    const store = createBuildStore({ engine, newId: () => "b1" });
    const startup = store.getState().startEngine();
    const imported = store.getState().importBuild(BUILD);

    load.resolve(INFO);
    await startup;
    expect(store.getState()).toMatchObject({ build: undefined, engineStatus: "calculating" });

    result.resolve(RESULT);
    const build = await imported;
    expect(calculated).toEqual([BUILD]);
    expect(build?.id).toBe("b1");
    expect(store.getState()).toMatchObject({ build, engineStatus: "ready", engineInfo: INFO });
  });

  it.each<[string, Partial<Pick<EngineClient, "load" | "calculate">>, EngineStatus]>([
    ["the worker crashes", { calculate: () => Promise.reject(CRASHED) }, "ready"],
    [
      "the worker times out",
      {
        calculate: () => Promise.reject(new EngineError({ source: "worker", kind: "timeout" })),
      },
      "ready",
    ],
    [
      "the worker answers outside the contract",
      {
        calculate: () =>
          Promise.reject(new EngineError({ source: "worker", kind: "invalid-response" })),
      },
      "ready",
    ],
    ["the engine cannot load", { load: () => Promise.reject(CORRUPT) }, "unavailable"],
  ])("importBuild sets the engine status after %s", async (_, overrides, engineStatus) => {
    const store = createBuildStore({ engine: fakeEngine(overrides) });

    await expect(store.getState().importBuild(BUILD)).rejects.toBeInstanceOf(EngineError);
    expect(store.getState().engineStatus).toBe(engineStatus);
  });

  it("importBuild drops a result that arrives after a later import started", async () => {
    const first = deferred<CalcResult>();
    const second = deferred<CalcResult>();
    const replies = [first, second];
    const engine = fakeEngine({ calculate: () => replies.shift()?.promise ?? first.promise });
    let ids = 0;
    const store = createBuildStore({ engine, newId: () => `b${String(++ids)}` });
    const stale = store.getState().importBuild(BUILD);
    const latest = store.getState().importBuild(BUILD);

    first.resolve(RESULT);
    await expect(stale).resolves.toBeUndefined();
    expect(store.getState()).toMatchObject({ build: undefined, engineStatus: "calculating" });

    second.resolve(RESULT);
    const build = await latest;
    expect(build?.id).toBe("b1");
    expect(store.getState()).toMatchObject({ build, engineStatus: "ready" });
  });

  it("importBuild drops a failure that arrives after a later import started", async () => {
    const first = deferred<CalcResult>();
    const replies = [first.promise, Promise.resolve(RESULT)];
    const engine = fakeEngine({ calculate: () => replies.shift() ?? first.promise });
    const store = createBuildStore({ engine, newId: () => "b1" });
    const stale = store.getState().importBuild(BUILD);
    const build = await store.getState().importBuild(BUILD);

    first.reject(CRASHED);

    await expect(stale).resolves.toBeUndefined();
    expect(store.getState()).toMatchObject({ build, engineStatus: "ready" });
  });

  it("createBuild calculates the new-build XML and stores the named character", async () => {
    const calculated: BuildText[] = [];
    const engine = fakeEngine({
      calculate: (input) => {
        calculated.push(input);
        return Promise.resolve(RESULT);
      },
    });
    const store = createBuildStore({ engine, newId: () => "n1", now: () => 42 });
    const character = { classId: 1, ascendancy: "Witch1", level: 50 };

    const build = await store.getState().createBuild({ ...character, name: "Fire witch" });

    const input: BuildText = { format: "xml", text: newBuildXml(character, [WITCH], "0_5") };
    expect(calculated).toEqual([input]);
    expect(build).toEqual({
      id: "n1",
      origin: "new",
      name: "Fire witch",
      input,
      result: RESULT,
      createdAt: 42,
      character: { className: "Witch", ascendancyName: "Infernalist", level: 50 },
    });
    expect(store.getState()).toMatchObject({ build, engineStatus: "ready" });
  });

  it("createBuild with Decide later stores no ascendancy", async () => {
    const store = createBuildStore({ engine: fakeEngine() });

    const build = await store.getState().createBuild({
      classId: 1,
      ascendancy: null,
      level: 1,
      name: "Witch build",
    });

    expect(build?.character).toEqual({ className: "Witch", ascendancyName: null, level: 1 });
  });

  it("createBuild rethrows a class list failure and keeps the engine ready", async () => {
    const store = createBuildStore({
      engine: fakeEngine({ classes: () => Promise.reject(CRASHED) }),
    });

    await expect(
      store.getState().createBuild({ classId: 1, ascendancy: null, level: 1, name: "x" }),
    ).rejects.toBe(CRASHED);
    expect(store.getState()).toMatchObject({ build: undefined, engineStatus: "ready" });
  });

  it.each([
    ["an ascendancy of another class", { classId: 1, ascendancy: "Monk1", level: 1 }],
    ["level 0", { classId: 1, ascendancy: null, level: 0 }],
  ])("createBuild rejects %s and leaves a ready engine ready", async (_, character) => {
    const calculated: BuildText[] = [];
    const engine = fakeEngine({
      calculate: (input) => {
        calculated.push(input);
        return Promise.resolve(RESULT);
      },
    });
    const store = createBuildStore({ engine });
    await store.getState().startEngine();

    await expect(store.getState().createBuild({ ...character, name: "x" })).rejects.toBeInstanceOf(
      NewCharacterError,
    );
    expect(store.getState()).toMatchObject({ build: undefined, engineStatus: "ready" });
    expect(calculated).toEqual([]);
  });

  it("createBuild is dropped when an import starts while it waits for the class list", async () => {
    const classes = deferred<readonly ClassInfo[]>();
    const engine = fakeEngine({ classes: () => classes.promise });
    let ids = 0;
    const store = createBuildStore({ engine, newId: () => `b${String(++ids)}` });
    const created = store
      .getState()
      .createBuild({ classId: 1, ascendancy: null, level: 1, name: "x" });
    const imported = await store.getState().importBuild(BUILD);

    classes.resolve([WITCH]);

    await expect(created).resolves.toBeUndefined();
    expect(store.getState()).toMatchObject({ build: imported, engineStatus: "ready" });
  });

  it("createBuild is dropped when an import starts while it calculates", async () => {
    const xml = deferred<CalcResult>();
    let started: () => void = () => undefined;
    const calculating = new Promise<void>((resolve) => {
      started = resolve;
    });
    const engine = fakeEngine({
      calculate: (input) => {
        if (input.format === "code") return Promise.resolve(RESULT);
        started();
        return xml.promise;
      },
    });
    const store = createBuildStore({ engine, newId: () => "b1" });
    const created = store
      .getState()
      .createBuild({ classId: 1, ascendancy: null, level: 1, name: "x" });
    await calculating;
    const imported = await store.getState().importBuild(BUILD);

    xml.resolve(RESULT);

    await expect(created).resolves.toBeUndefined();
    expect(store.getState()).toMatchObject({ build: imported, engineStatus: "ready" });
  });
});

describe("createBuildStore kpiHistory", () => {
  const result = (life: number): CalcResult => ({ ...RESULT, output: { Life: life } });

  it("appends each committed result to its own build's history", async () => {
    const lives = [65, 1187, 683];
    const ids = ["a", "b", "a"];
    const engine = fakeEngine({ calculate: () => Promise.resolve(result(lives.shift() ?? 0)) });
    const store = createBuildStore({ engine, newId: () => ids.shift() ?? "z" });

    await store.getState().importBuild(BUILD);
    const afterA = store.getState().kpiHistory.get("a");
    await store.getState().importBuild(BUILD);
    expect(store.getState().kpiHistory.get("a")).toBe(afterA);
    await store.getState().importBuild(BUILD);

    expect(store.getState().kpiHistory.get("a")).toEqual({ Life: [65, 683] });
    expect(store.getState().kpiHistory.get("b")).toEqual({ Life: [1187] });
  });

  it("records nothing for a failed or superseded calculation", async () => {
    const stale = deferred<CalcResult>();
    const replies = [() => stale.promise, () => Promise.resolve(result(65))];
    const engine = fakeEngine({
      calculate: () => replies.shift()?.() ?? Promise.reject(CORRUPT),
    });
    const store = createBuildStore({ engine, newId: () => "b1" });

    const superseded = store.getState().importBuild(BUILD);
    await store.getState().importBuild(BUILD);
    stale.resolve(result(999));
    await superseded;
    await expect(store.getState().importBuild(BUILD)).rejects.toBe(CORRUPT);

    expect(store.getState().kpiHistory.get("b1")).toEqual({ Life: [65] });
  });
});

describe("createBuildStore updateBuild", () => {
  const result = (life: number): CalcResult => ({ ...RESULT, output: { Life: life } });
  const WITCH_L1 = { classId: 1, ascendancy: null, level: 1, name: "Witch build" };

  it("recalculates the open new build under its id and creation time", async () => {
    const lives = [65, 683];
    const calculated: BuildText[] = [];
    const engine = fakeEngine({
      calculate: (input) => {
        calculated.push(input);
        return Promise.resolve(result(lives.shift() ?? 0));
      },
    });
    const times = [100, 200];
    const store = createBuildStore({ engine, newId: () => "n1", now: () => times.shift() ?? 0 });
    await store.getState().createBuild(WITCH_L1);

    const updated = await store
      .getState()
      .updateBuild("n1", { ...WITCH_L1, level: 50, name: "Renamed" });

    expect(calculated[1]).toEqual({
      format: "xml",
      text: replaceCharacter(
        newBuildXml({ classId: 1, ascendancy: null, level: 1 }, [WITCH], "0_5"),
        newBuildXml({ classId: 1, ascendancy: null, level: 50 }, [WITCH], "0_5"),
      ),
    });
    expect(calculated[1]?.text).toContain('<Build level="50"');
    expect(updated).toMatchObject({
      id: "n1",
      name: "Renamed",
      createdAt: 100,
      character: { className: "Witch", ascendancyName: null, level: 50 },
    });
    expect(store.getState().build).toBe(updated);
    expect(store.getState().kpiHistory.get("n1")).toEqual({ Life: [65, 683] });
  });

  it("keeps the config and skills of the build it updates, after a queued edit", async () => {
    const calculated: BuildText[] = [];
    const engine = fakeEngine({
      calculate: (input) => {
        calculated.push(input);
        return Promise.resolve(RESULT);
      },
    });
    const store = createBuildStore({ engine, newId: () => "n1" });
    await store.getState().createBuild(WITCH_L1);

    const edited = store
      .getState()
      .editBuild("n1", (xml) =>
        xml.replace(
          '<ConfigSet id="1"/>',
          '<ConfigSet id="1"><Input name="a" number="1"/></ConfigSet>',
        ),
      );
    const updated = store.getState().updateBuild("n1", { ...WITCH_L1, level: 50 });
    await Promise.all([edited, updated]);

    const text = calculated.at(-1)?.text ?? "";
    expect(calculated).toHaveLength(3);
    expect(text).toContain('<Build level="50"');
    expect(text).toContain('<ConfigSet id="1"><Input name="a" number="1"/></ConfigSet>');
    expect(text).toContain('<SkillSet id="1"/>');
  });

  it("rejects an id that is not the open new build", async () => {
    const store = createBuildStore({ engine: fakeEngine(), newId: () => "i1" });
    await store.getState().importBuild(BUILD);

    await expect(store.getState().updateBuild("i1", WITCH_L1)).rejects.toThrow(
      "build i1 is not an open new build",
    );
    await expect(store.getState().updateBuild("missing", WITCH_L1)).rejects.toThrow(
      "build missing is not an open new build",
    );
  });
});

describe("createBuildStore library", () => {
  const WITCH_L1 = { classId: 1, ascendancy: null, level: 1, name: "Witch build" };
  const SAVED_NEW: SavedBuild = {
    id: "n9",
    origin: "new",
    name: "Saved witch",
    character: { className: "Witch", ascendancyName: "Lich", level: 70 },
    input: { format: "xml", text: "<PathOfBuilding2/>" },
    createdAt: 5,
    updatedAt: 6,
  };

  function clock(...times: number[]): () => number {
    return () => times.shift() ?? -1;
  }

  it("importBuild saves the imported input with its creation and edit times", async () => {
    const library = createMemoryLibrary();
    const store = createBuildStore({
      engine: fakeEngine(),
      library,
      newId: () => "b1",
      now: clock(42, 43),
    });

    await store.getState().importBuild(BUILD);

    expect(await library.get("b1")).toEqual({
      id: "b1",
      origin: "import",
      input: BUILD,
      createdAt: 42,
      updatedAt: 43,
    });
  });

  it("createBuild and updateBuild save the new build under one id with a fresh edit time", async () => {
    const library = createMemoryLibrary();
    const store = createBuildStore({
      engine: fakeEngine(),
      library,
      newId: () => "n1",
      now: clock(100, 101, 200),
    });
    await store.getState().createBuild(WITCH_L1);

    await store.getState().updateBuild("n1", { ...WITCH_L1, level: 50, name: "Renamed" });

    expect(await library.get("n1")).toEqual({
      id: "n1",
      origin: "new",
      name: "Renamed",
      character: { className: "Witch", ascendancyName: null, level: 50 },
      input: {
        format: "xml",
        text: replaceCharacter(
          newBuildXml({ classId: 1, ascendancy: null, level: 1 }, [WITCH], "0_5"),
          newBuildXml({ classId: 1, ascendancy: null, level: 50 }, [WITCH], "0_5"),
        ),
      },
      createdAt: 100,
      updatedAt: 200,
    });
  });

  it("does not save a failed import", async () => {
    const library = createMemoryLibrary();
    const engine = fakeEngine({ calculate: () => Promise.reject(CORRUPT) });
    const store = createBuildStore({ engine, library, newId: () => "b1" });

    await expect(store.getState().importBuild(BUILD)).rejects.toBe(CORRUPT);
    expect(await library.get("b1")).toBeUndefined();
  });

  it("keeps the calculated build and reports the error when saving fails", async () => {
    const full = new DOMException("quota", "QuotaExceededError");
    const library: BuildLibrary = { ...createMemoryLibrary(), put: () => Promise.reject(full) };
    const reported: unknown[] = [];
    const store = createBuildStore({
      engine: fakeEngine(),
      library,
      reportError: (error) => reported.push(error),
      newId: () => "b1",
    });

    const build = await store.getState().importBuild(BUILD);

    expect(build?.id).toBe("b1");
    expect(store.getState().build).toBe(build);
    expect(reported).toEqual([full]);
  });

  it("openBuild calculates a saved build's input and opens it without touching its record", async () => {
    const library = createMemoryLibrary();
    await library.put(SAVED_NEW);
    const calculated: BuildText[] = [];
    const engine = fakeEngine({
      calculate: (input) => {
        calculated.push(input);
        return Promise.resolve(RESULT);
      },
    });
    const store = createBuildStore({ engine, library, now: clock(999) });

    const build = await store.getState().openBuild("n9");

    expect(calculated).toEqual([SAVED_NEW.input]);
    expect(build).toEqual({
      id: "n9",
      origin: "new",
      name: "Saved witch",
      character: SAVED_NEW.character,
      input: SAVED_NEW.input,
      result: RESULT,
      createdAt: 5,
    });
    expect(store.getState()).toMatchObject({ build, engineStatus: "ready" });
    expect(await library.get("n9")).toEqual(SAVED_NEW);
  });

  it("openBuild opens a saved import as an imported build", async () => {
    const library = createMemoryLibrary();
    await library.put({ id: "i9", origin: "import", input: BUILD, createdAt: 1, updatedAt: 2 });
    const store = createBuildStore({ engine: fakeEngine(), library });

    const build = await store.getState().openBuild("i9");

    expect(build).toEqual({
      id: "i9",
      origin: "import",
      input: BUILD,
      result: RESULT,
      createdAt: 1,
    });
  });

  it("openBuild returns the open build without recalculating it", async () => {
    let calls = 0;
    const engine = fakeEngine({
      calculate: () => {
        calls++;
        return Promise.resolve(RESULT);
      },
    });
    const store = createBuildStore({ engine, newId: () => "b1" });
    const imported = await store.getState().importBuild(BUILD);

    await expect(store.getState().openBuild("b1")).resolves.toBe(imported);
    expect(calls).toBe(1);
  });

  it("openBuild rejects an id the library does not have and keeps the open build", async () => {
    const store = createBuildStore({ engine: fakeEngine(), newId: () => "b1" });
    const imported = await store.getState().importBuild(BUILD);

    const opening = store.getState().openBuild("gone");

    await expect(opening).rejects.toBeInstanceOf(BuildNotSavedError);
    await expect(opening).rejects.toMatchObject({ buildId: "gone" });
    expect(store.getState().build).toBe(imported);
  });
});

describe("createBuildStore editBuild", () => {
  const XML = "<PathOfBuilding2><Build/></PathOfBuilding2>";

  function recording(
    reply: (input: BuildText) => Promise<CalcResult> = () => Promise.resolve(RESULT),
  ) {
    const calculated: BuildText[] = [];
    const engine = fakeEngine({
      calculate: (input) => {
        calculated.push(input);
        return reply(input);
      },
    });
    return { calculated, engine };
  }

  it("edits the XML of an imported code, recalculates and saves it as XML", async () => {
    const { calculated, engine } = recording();
    const library = createMemoryLibrary();
    const store = createBuildStore({ engine, library, newId: () => "b1", now: () => 7 });
    await store
      .getState()
      .importBuild({ format: "code", text: await exportCode({ format: "xml", text: XML }) });

    const edited = await store.getState().editBuild("b1", (xml) => `${xml}<!--edited-->`);

    const input = { format: "xml", text: `${XML}<!--edited-->` };
    expect(calculated.at(-1)).toEqual(input);
    expect(edited).toMatchObject({ id: "b1", origin: "import", input, createdAt: 7 });
    expect(store.getState().build).toBe(edited);
    expect(await library.get("b1")).toMatchObject({ input, updatedAt: 7 });
  });

  it("applies overlapping edits in order, each to the result of the one before", async () => {
    const first = deferred<CalcResult>();
    const replies = [
      () => Promise.resolve(RESULT),
      () => first.promise,
      () => Promise.resolve(RESULT),
    ];
    const { calculated, engine } = recording(() => replies.shift()?.() ?? Promise.reject(CORRUPT));
    const store = createBuildStore({ engine, newId: () => "b1" });
    await store.getState().importBuild({ format: "xml", text: XML });

    const a = store.getState().editBuild("b1", (xml) => `${xml}a`);
    const b = store.getState().editBuild("b1", (xml) => `${xml}b`);
    await Promise.resolve();
    first.resolve(RESULT);
    await Promise.all([a, b]);

    expect(calculated.map((input) => input.text)).toEqual([XML, `${XML}a`, `${XML}ab`]);
    expect(store.getState().build?.input.text).toBe(`${XML}ab`);
  });

  it("keeps the build when an edit fails, and runs the next edit", async () => {
    const replies = [
      () => Promise.resolve(RESULT),
      () => Promise.reject(CORRUPT),
      () => Promise.resolve(RESULT),
    ];
    const { engine } = recording(() => replies.shift()?.() ?? Promise.reject(CORRUPT));
    const store = createBuildStore({ engine, newId: () => "b1" });
    const imported = await store.getState().importBuild({ format: "xml", text: XML });

    await expect(store.getState().editBuild("b1", (xml) => `${xml}a`)).rejects.toBe(CORRUPT);
    expect(store.getState().build).toBe(imported);
    await store.getState().editBuild("b1", (xml) => `${xml}b`);

    expect(store.getState().build?.input.text).toBe(`${XML}b`);
  });

  it("rejects an edit of a build that is not open", async () => {
    const store = createBuildStore({ engine: fakeEngine() });

    await expect(store.getState().editBuild("b1", (xml) => xml)).rejects.toThrow(
      "build b1 is not open",
    );
  });
});

describe("createBuildStore tree", () => {
  it("tree loads the model once and answers every later call from the cache", async () => {
    let calls = 0;
    const engine = fakeEngine({
      tree: () => {
        calls += 1;
        return Promise.resolve(TREE);
      },
    });
    const store = createBuildStore({ engine });

    const first = await store.getState().tree();
    const second = await store.getState().tree();

    expect(first).toBe(TREE);
    expect(second).toBe(TREE);
    expect(calls).toBe(1);
  });

  it("tree asks the engine again after a failed load", async () => {
    let calls = 0;
    const engine = fakeEngine({
      tree: () => (++calls === 1 ? Promise.reject(CRASHED) : Promise.resolve(TREE)),
    });
    const store = createBuildStore({ engine });

    await expect(store.getState().tree()).rejects.toBe(CRASHED);
    await expect(store.getState().tree()).resolves.toBe(TREE);
    expect(calls).toBe(2);
  });
});

describe("createBuildStore tree edits", () => {
  const XML =
    '<PathOfBuilding2><Tree activeSpec="1"><Spec nodes="54447"/></Tree></PathOfBuilding2>';
  const INVALID_OP = new EngineError({
    source: "build",
    error: { kind: "InvalidOp", fault: "NoPath" },
  });

  function editing(answer: (xml: string, edits: readonly TreeChange[]) => string) {
    const asked: [string, readonly TreeChange[]][] = [];
    const calculated: BuildText[] = [];
    const engine = fakeEngine({
      editXml: (xml, edits) => {
        asked.push([xml, edits]);
        return Promise.resolve({ xml: answer(xml, edits) });
      },
      calculate: (input) => {
        calculated.push(input);
        return Promise.resolve(RESULT);
      },
    });
    return { asked, calculated, engine };
  }

  it("editTree sends the XML decoded from the code and every edit to the engine, then recalculates and saves its XML", async () => {
    const { asked, calculated, engine } = editing(() => "<edited/>");
    const library = createMemoryLibrary();
    const store = createBuildStore({ engine, library, newId: () => "i1", now: () => 3 });
    await store
      .getState()
      .importBuild({ format: "code", text: await exportCode({ format: "xml", text: XML }) });
    const edits: readonly TreeChange[] = [
      { kind: "alloc", node: 2 },
      { kind: "dealloc", node: 2 },
    ];

    const edited = await store.getState().editTree("i1", ...edits);

    expect(asked).toEqual([[XML, edits]]);
    expect(calculated[1]).toEqual({ format: "xml", text: "<edited/>" });
    expect(edited).toMatchObject({ id: "i1", origin: "import", input: calculated[1] });
    expect(store.getState().build).toBe(edited);
    expect(await library.get("i1")).toMatchObject({ input: calculated[1] });
  });

  it("editTree rejects a refused edit and keeps the build without recalculating", async () => {
    let calculations = 0;
    const engine = fakeEngine({
      editXml: () => Promise.reject(INVALID_OP),
      calculate: () => {
        calculations += 1;
        return Promise.resolve(RESULT);
      },
    });
    const store = createBuildStore({ engine, newId: () => "i1" });
    const imported = await store.getState().importBuild({ format: "xml", text: XML });

    await expect(store.getState().editTree("i1", { kind: "alloc", node: 2 })).rejects.toBe(
      INVALID_OP,
    );
    expect(store.getState()).toMatchObject({ build: imported, engineStatus: "ready" });
    expect(calculations).toBe(1);
  });

  it("overlapping tree edits run in order, each on the XML the one before left", async () => {
    const { asked, engine } = editing((xml, edits) => `${xml}+${JSON.stringify(edits)}`);
    const store = createBuildStore({ engine, newId: () => "i1" });
    await store.getState().importBuild({ format: "xml", text: XML });

    const first = store.getState().editTree("i1", { kind: "alloc", node: 2 });
    const second = store.getState().editTree("i1", { kind: "dealloc", node: 2 });
    await Promise.all([first, second]);

    const afterFirst = `${XML}+${JSON.stringify([{ kind: "alloc", node: 2 }])}`;
    expect(asked.map(([xml]) => xml)).toEqual([XML, afterFirst]);
    expect(store.getState().build?.input.text).toBe(
      `${afterFirst}+${JSON.stringify([{ kind: "dealloc", node: 2 }])}`,
    );
  });

  it("previewTreeEdit, treePath, treeSpec and variantOf answer for the open build's XML and change nothing", async () => {
    const asked: string[] = [];
    const engine = fakeEngine({
      editTree: (xml) => {
        asked.push(xml);
        return Promise.resolve({ ops: [{ op: "dealloc", node_id: 2 }] });
      },
      treePath: (xml, node) => {
        asked.push(xml);
        return Promise.resolve({ path: [node] });
      },
      treeSpec: (xml) => {
        asked.push(xml);
        return Promise.resolve({ classId: 3, ascendancy: "Duelist1" });
      },
      treeVariant: (xml, node) => {
        asked.push(xml);
        return Promise.resolve({ variant: node === 635 ? 20051 : null });
      },
    });
    const store = createBuildStore({ engine, newId: () => "i1" });
    const imported = await store.getState().importBuild({ format: "xml", text: XML });

    const removal = await store.getState().previewTreeEdit("i1", { kind: "dealloc", node: 2 });
    const path = await store.getState().treePath("i1", 2);
    const spec = await store.getState().treeSpec("i1");
    const chosen = await store.getState().variantOf("i1", 635);
    const unchosen = await store.getState().variantOf("i1", 7);

    expect(removal).toEqual({ ops: [{ op: "dealloc", node_id: 2 }] });
    expect(path).toEqual({ path: [2] });
    expect(spec).toEqual({ classId: 3, ascendancy: "Duelist1" });
    expect([chosen, unchosen]).toEqual([20051, null]);
    expect(asked).toEqual([XML, XML, XML, XML, XML]);
    expect(store.getState().build).toBe(imported);
  });

  it("rejects a tree edit or read of a build that is not open", async () => {
    const store = createBuildStore({ engine: fakeEngine() });

    await expect(store.getState().treePath("gone", 2)).rejects.toThrow("build gone is not open");
    await expect(store.getState().treeSpec("gone")).rejects.toThrow("build gone is not open");
    await expect(store.getState().editTree("gone", { kind: "alloc", node: 2 })).rejects.toThrow(
      "build gone is not open",
    );
  });
});

describe("createBuildStore ascendancy", () => {
  const WITCH_L1 = { classId: 1, ascendancy: "Witch1", level: 1, name: "Fire witch" };

  async function openWitch(editXml: EngineClient["editXml"]) {
    const calculated: string[] = [];
    const engine = fakeEngine({
      editXml,
      calculate: (input) => {
        calculated.push(input.text);
        return Promise.resolve(RESULT);
      },
    });
    const store = createBuildStore({ engine, newId: () => "n1" });
    await store.getState().createBuild(WITCH_L1);
    return { store, calculated };
  }

  it("setAscendancy has the engine change the ascendancy, recalculates and renames the character", async () => {
    const asked: (readonly TreeChange[])[] = [];
    const { store, calculated } = await openWitch((_, edits) => {
      asked.push(edits);
      return Promise.resolve({ xml: "<blood-mage/>" });
    });

    const changed = await store.getState().setAscendancy("n1", "Witch2");

    expect(asked).toEqual([[{ kind: "setAscendancy", ascendancy: "Witch2" }]]);
    expect(calculated[1]).toBe("<blood-mage/>");
    expect(changed).toMatchObject({ character: { ascendancyName: "Blood Mage" } });
  });

  it("setAscendancy to none clears the character's ascendancy", async () => {
    const { store } = await openWitch((xml) => Promise.resolve({ xml }));

    const changed = await store.getState().setAscendancy("n1", null);

    expect(changed).toMatchObject({ character: { ascendancyName: null } });
  });

  it("setAscendancy rejects what the engine refuses without recalculating", async () => {
    const refused = new EngineError({
      source: "build",
      error: { kind: "InvalidOp", fault: "UnknownAscendancy" },
    });
    const { store, calculated } = await openWitch(() => Promise.reject(refused));

    await expect(store.getState().setAscendancy("n1", "Ranger1")).rejects.toBe(refused);
    expect(calculated).toHaveLength(1);
    expect(store.getState().build).toMatchObject({ character: { ascendancyName: "Infernalist" } });
  });
});

describe("createBuildStore explain", () => {
  const BREAKDOWN: Breakdown = [
    { term: "Value", kind: "Base", value: 12, source: "Base", sourceName: null, tags: [] },
  ];

  async function imported(engine: EngineClient) {
    const store = createBuildStore({ engine, newId: () => "b1" });
    const build = await store.getState().importBuild(BUILD);
    if (build === undefined) throw new Error("import dropped");
    return { store, build };
  }

  it("asks the engine once per build and stat and returns the cached breakdown", async () => {
    const calls: string[] = [];
    const { store, build } = await imported(
      fakeEngine({
        explain: (input, stat) => {
          calls.push(`${input.text}:${stat}`);
          return Promise.resolve(BREAKDOWN);
        },
      }),
    );

    await expect(store.getState().explain(build, "Life")).resolves.toBe(BREAKDOWN);
    await store.getState().explain(build, "Life");
    await store.getState().explain(build, "Mana");

    expect(calls).toEqual(["eJw:Life", "eJw:Mana"]);
  });

  it("asks again for a recalculated build", async () => {
    let calls = 0;
    const { store, build } = await imported(
      fakeEngine({
        explain: () => {
          calls += 1;
          return Promise.resolve(BREAKDOWN);
        },
      }),
    );
    const next = await store.getState().importBuild(BUILD);
    if (next === undefined) throw new Error("import dropped");

    await store.getState().explain(build, "Life");
    await store.getState().explain(next, "Life");

    expect(calls).toBe(2);
  });

  it("forgets a failed breakdown so the next call retries", async () => {
    let calls = 0;
    const { store, build } = await imported(
      fakeEngine({
        explain: () => {
          calls += 1;
          return calls === 1 ? Promise.reject(CRASHED) : Promise.resolve(BREAKDOWN);
        },
      }),
    );

    await expect(store.getState().explain(build, "Life")).rejects.toBe(CRASHED);
    await expect(store.getState().explain(build, "Life")).resolves.toBe(BREAKDOWN);
  });
});
