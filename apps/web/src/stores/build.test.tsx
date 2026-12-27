import { describe, expect, it } from "vitest";

import type { EngineClient } from "../engine/Engine.ts";
import { EngineError } from "../engine/EngineError.ts";
import type {
  Breakdown,
  BuildText,
  CalcResult,
  ClassInfo,
  EngineInfo,
} from "../engine/contract.ts";
import { NewCharacterError, newBuildXml } from "../features/new-build/buildXml.ts";
import { buildTreeModel } from "../features/tree/render/model.ts";
import { exportCode } from "../lib/library/exportCode.ts";
import {
  CALC_RESULT as RESULT,
  ENGINE_INFO as INFO,
  TREE,
  WITCH,
  fakeEngine,
} from "../test/fakeEngine.ts";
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
      allocated: new Set([WITCH.startNode, 32699]),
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
    expect(build?.allocated).toEqual(new Set([WITCH.startNode]));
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
      text: newBuildXml({ classId: 1, ascendancy: null, level: 50 }, [WITCH], "0_5"),
    });
    expect(updated).toMatchObject({
      id: "n1",
      name: "Renamed",
      createdAt: 100,
      character: { className: "Witch", ascendancyName: null, level: 50 },
    });
    expect(store.getState().build).toBe(updated);
    expect(store.getState().kpiHistory.get("n1")).toEqual({ Life: [65, 683] });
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
  const XML = [
    "<PathOfBuilding2>",
    '<Tree activeSpec="1"><Spec nodes="54447"><Overrides/></Spec></Tree>',
    "</PathOfBuilding2>",
  ].join("");
  const MODEL = buildTreeModel(
    [
      ...TREE.nodes,
      {
        id: 2,
        position: { x: 10, y: 0 },
        kind: "small",
        hasEffectArt: false,
        group: 1,
        name: "Life",
        ascendancy: null,
        art: { icon: null, overlay: null, effect: null },
        unlockConstraint: [],
        classes: [],
        variants: [],
        variantRequirement: null,
        stats: [],
      },
    ],
    [],
  );
  const INVALID_OP = new EngineError({
    source: "build",
    error: { kind: "InvalidOp", fault: "NoPath" },
  });

  function nodesOf(xml: string): string | null {
    return (
      new DOMParser()
        .parseFromString(xml, "application/xml")
        .getElementsByTagName("Spec")
        .item(0)
        ?.getAttribute("nodes") ?? null
    );
  }

  it("editTree applies the engine's ops to the build XML decoded from its code and recalculates", async () => {
    const asked: string[] = [];
    const calculated: BuildText[] = [];
    const engine = fakeEngine({
      tree: () => Promise.resolve(MODEL),
      editTree: (xml, edit) => {
        asked.push(xml);
        expect(edit).toEqual({ kind: "alloc", node: 2 });
        return Promise.resolve({ ops: [{ op: "alloc", node_id: 2 }] });
      },
      calculate: (input) => {
        calculated.push(input);
        return Promise.resolve(RESULT);
      },
    });
    const store = createBuildStore({ engine, newId: () => "i1" });
    await store
      .getState()
      .importBuild({ format: "code", text: await exportCode({ format: "xml", text: XML }) });

    const edited = await store.getState().editTree("i1", { kind: "alloc", node: 2 });

    expect(asked).toEqual([XML]);
    expect(calculated[1]?.format).toBe("xml");
    expect(nodesOf(calculated[1]?.text ?? "")).toBe("54447,2");
    expect(edited).toMatchObject({ id: "i1", origin: "import", input: calculated[1] });
    expect(store.getState().build).toBe(edited);
  });

  it("editTree asks for each edit on the XML the previous one left, in one recalculation", async () => {
    const asked: string[] = [];
    const calculated: string[] = [];
    const engine = fakeEngine({
      tree: () => Promise.resolve(MODEL),
      editTree: (xml, edit) => {
        asked.push(nodesOf(xml) ?? "");
        return Promise.resolve({
          ops: [{ op: edit.kind === "dealloc" ? "dealloc" : "alloc", node_id: edit.node }],
        });
      },
      calculate: (input) => {
        calculated.push(input.text);
        return Promise.resolve(RESULT);
      },
    });
    const store = createBuildStore({ engine, newId: () => "i1" });
    await store.getState().importBuild({ format: "xml", text: XML });

    await store.getState().editTree("i1", { kind: "alloc", node: 2 }, { kind: "dealloc", node: 2 });

    expect(asked).toEqual(["54447", "54447,2"]);
    expect(calculated.map(nodesOf)).toEqual(["54447", "54447"]);
  });

  it.each([
    ['<VariantOverride effectId="19993" nodeId="7"/>', 19993],
    ['<VariantOverride effectId="19993" nodeId="8"/>', null],
  ])("variantOf reads the override %s of node 7", async (override, want) => {
    const store = createBuildStore({ engine: fakeEngine(), newId: () => "i1" });
    const xml = `<PathOfBuilding2><Tree><Spec nodes="54447"><Overrides>${override}</Overrides></Spec></Tree></PathOfBuilding2>`;
    await store.getState().importBuild({ format: "xml", text: xml });

    await expect(store.getState().variantOf("i1", 7)).resolves.toBe(want);
  });

  it("editTree saves the edited build with a fresh edit time", async () => {
    const library = createMemoryLibrary();
    const times = [10, 11, 20];
    const engine = fakeEngine({
      tree: () => Promise.resolve(MODEL),
      editTree: () => Promise.resolve({ ops: [{ op: "alloc", node_id: 2 }] }),
    });
    const store = createBuildStore({
      engine,
      library,
      newId: () => "i1",
      now: () => times.shift() ?? -1,
    });
    await store.getState().importBuild({ format: "xml", text: XML });

    const edited = await store.getState().editTree("i1", { kind: "alloc", node: 2 });

    expect(await library.get("i1")).toEqual({
      id: "i1",
      origin: "import",
      input: edited?.input,
      createdAt: 10,
      updatedAt: 20,
    });
    expect(nodesOf(edited?.input.text ?? "")).toBe("54447,2");
  });

  it("editTree rejects a refused edit and keeps the build without recalculating", async () => {
    let calculations = 0;
    const engine = fakeEngine({
      editTree: () => Promise.reject(INVALID_OP),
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
    const asked: (string | null)[] = [];
    const engine = fakeEngine({
      tree: () => Promise.resolve(MODEL),
      editTree: (xml, edit) => {
        asked.push(nodesOf(xml));
        const op = edit.kind === "alloc" ? "alloc" : "dealloc";
        return Promise.resolve({ ops: [{ op, node_id: edit.node }] });
      },
    });
    const store = createBuildStore({ engine, newId: () => "i1" });
    await store.getState().importBuild({ format: "xml", text: XML });

    const first = store.getState().editTree("i1", { kind: "alloc", node: 2 });
    const second = store.getState().editTree("i1", { kind: "dealloc", node: 2 });
    await Promise.all([first, second]);

    expect(asked).toEqual(["54447", "54447,2"]);
    expect(nodesOf(store.getState().build?.input.text ?? "")).toBe("54447");
  });

  it("previewTreeEdit and treePath answer for the open build's XML and change nothing", async () => {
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
    });
    const store = createBuildStore({ engine, newId: () => "i1" });
    const imported = await store.getState().importBuild({ format: "xml", text: XML });

    const removal = await store.getState().previewTreeEdit("i1", { kind: "dealloc", node: 2 });
    const path = await store.getState().treePath("i1", 2);

    expect(removal).toEqual({ ops: [{ op: "dealloc", node_id: 2 }] });
    expect(path).toEqual({ path: [2] });
    expect(asked).toEqual([XML, XML]);
    expect(store.getState().build).toBe(imported);
  });

  it("rejects a tree edit or path of a build that is not open", async () => {
    const store = createBuildStore({ engine: fakeEngine() });

    await expect(store.getState().treePath("gone", 2)).rejects.toThrow("build gone is not open");
    await expect(store.getState().editTree("gone", { kind: "alloc", node: 2 })).rejects.toThrow(
      "build gone is not open",
    );
  });
});

describe("createBuildStore ascendancy", () => {
  const WITCH_L1 = { classId: 1, ascendancy: "Witch1", level: 1, name: "Fire witch" };

  async function openWitch() {
    const calculated: string[] = [];
    const engine = fakeEngine({
      calculate: (input) => {
        calculated.push(input.text);
        return Promise.resolve(RESULT);
      },
    });
    const store = createBuildStore({ engine, newId: () => "n1" });
    await store.getState().createBuild(WITCH_L1);
    return { store, calculated };
  }

  it("specClass reads the open build's class and ascendancy", async () => {
    const { store } = await openWitch();

    await expect(store.getState().specClass("n1")).resolves.toEqual({
      classId: 1,
      ascendancy: "Witch1",
    });
  });

  it("setAscendancy swaps the ascendancy start, recalculates and renames the character", async () => {
    const { store, calculated } = await openWitch();

    const changed = await store.getState().setAscendancy("n1", "Witch2");

    expect(calculated[1]).toContain('ascendancyInternalId="Witch2"');
    expect(calculated[1]).toContain(`nodes="${String(WITCH.startNode)},59822"`);
    expect(changed).toMatchObject({ character: { ascendancyName: "Blood Mage" } });
    await expect(store.getState().specClass("n1")).resolves.toEqual({
      classId: 1,
      ascendancy: "Witch2",
    });
  });

  it("setAscendancy rejects an ascendancy of another class without recalculating", async () => {
    const { store, calculated } = await openWitch();

    await expect(store.getState().setAscendancy("n1", "Ranger1")).rejects.toThrow(
      "Ranger1 is not one of the Witch's",
    );
    expect(calculated).toHaveLength(1);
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
        text: newBuildXml({ classId: 1, ascendancy: null, level: 50 }, [WITCH], "0_5"),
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
      allocated: new Set([54447, 23710]),
    });
    expect(store.getState()).toMatchObject({ build, engineStatus: "ready" });
    expect(await library.get("n9")).toEqual(SAVED_NEW);
  });

  it("openBuild opens a saved new build of a class the engine lacks with no allocated nodes", async () => {
    const library = createMemoryLibrary();
    await library.put({ ...SAVED_NEW, character: { ...SAVED_NEW.character, className: "Gone" } });
    const store = createBuildStore({ engine: fakeEngine(), library });

    const build = await store.getState().openBuild("n9");

    expect(build).toMatchObject({ origin: "new", allocated: new Set() });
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
