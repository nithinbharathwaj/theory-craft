import { expose, wrap } from "comlink";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ENGINE_DATA_FAILED, describeImportFailure } from "../features/import/importErrors.ts";
import type { EngineClient } from "./Engine.ts";
import { EngineError } from "./EngineError.ts";
import { type WorkerHandle, createEngineClient } from "./client.ts";
import { CONFIG_SECTIONS, TREE, WITCH } from "../test/fakeEngine.ts";
import type {
  Breakdown,
  BuildText,
  CalcResult,
  EngineImpl,
  EngineInfo,
  Reply,
  TreeChange,
  TreeEdit,
} from "./contract.ts";

const INFO: EngineInfo = { kind: "wasm", pobCommit: "0ed218c5", treeVersion: "0_5" };
const RESULT: CalcResult = {
  output: { Life: 683, FireResist: -50 },
  diagnostics: [],
  skillFlags: ["attack", "hit"],
  allocatedNodes: [],
  timings: { totalMs: 3 },
};
const BUILD: BuildText = { format: "code", text: "eJw" };
const BREAKDOWN: Breakdown = [
  { term: "Value", kind: "Inc", value: 20, source: "Custom:A", sourceName: null, tags: [] },
];
const TIMEOUT_MS = 1_000;
const LOAD_TIMEOUT_MS = 5_000;

type Calculate = (build: BuildText) => Promise<Reply<CalcResult> | Record<string, unknown>>;
type Load = (attempt: number) => Promise<Reply<EngineInfo> | Record<string, unknown>>;

interface FakeWorker {
  readonly calculate: Calculate;
  loads: number;
  terminated: boolean;
  crash: (cause: unknown) => void;
}

const loadsInfo: Load = () => Promise.resolve({ ok: true, value: INFO });

const RAW_TREE = {
  version: 1,
  nodes: [
    {
      id: 54447,
      x: 0,
      y: 0,
      angle: 0,
      group: 1,
      kind: "classStart",
      name: "WITCH",
      ascendancy: null,
      icon: null,
      nodeOverlay: null,
      activeEffectImage: null,
      unlockConstraint: [],
      classesStart: ["Witch", "Sorceress"],
      variants: [],
      variantRequirement: null,
      stats: [],
    },
  ],
  groups: [],
  edges: [],
};

function harness(
  behaviours: readonly Calculate[],
  loadBehaviours: readonly Load[] = [loadsInfo],
  treeReply: Record<string, unknown> = { ok: true, value: RAW_TREE },
  pathingReply: (call: string) => Record<string, unknown> = () => ({
    ok: true,
    value: { ops: [] },
  }),
) {
  const workers: FakeWorker[] = [];
  const spawn = (): WorkerHandle => {
    const behaviour = behaviours[Math.min(workers.length, behaviours.length - 1)];
    const load = loadBehaviours[Math.min(workers.length, loadBehaviours.length - 1)];
    if (behaviour === undefined || load === undefined) {
      throw new Error("harness needs at least one behaviour");
    }
    const { port1, port2 } = new MessageChannel();
    const listeners: ((cause: unknown) => void)[] = [];
    const worker: FakeWorker = {
      calculate: behaviour,
      loads: 0,
      terminated: false,
      crash: (cause) => {
        listeners.forEach((listener) => {
          listener(cause);
        });
      },
    };
    const impl = {
      load: () => {
        worker.loads += 1;
        return load(worker.loads);
      },
      calculate: (build: BuildText) => worker.calculate(build),
      classes: () => Promise.resolve({ ok: true, value: [WITCH] }),
      tree: () => Promise.resolve(treeReply),
      editTree: (xml: string, edit: TreeEdit) =>
        Promise.resolve(pathingReply(`edit:${xml}:${JSON.stringify(edit)}`)),
      treePath: (xml: string, node: number) =>
        Promise.resolve(pathingReply(`path:${xml}:${String(node)}`)),
      configOptions: () => Promise.resolve({ ok: true, value: CONFIG_SECTIONS }),
      explain: () => Promise.resolve({ ok: true, value: BREAKDOWN }),
      editXml: (xml: string, edits: readonly TreeChange[]) =>
        Promise.resolve(pathingReply(`editXml:${xml}:${JSON.stringify(edits)}`)),
      treeVariant: (xml: string, node: number) =>
        Promise.resolve(pathingReply(`variant:${xml}:${String(node)}`)),
      treeSpec: (xml: string) => Promise.resolve(pathingReply(`spec:${xml}`)),
    };
    expose(impl, port1);
    workers.push(worker);
    return {
      api: wrap<EngineImpl>(port2),
      terminate: () => {
        worker.terminated = true;
        port1.close();
        port2.close();
      },
      onCrash: (listener) => listeners.push(listener),
    };
  };
  return { workers, spawn };
}

function deferred<T>() {
  let settle: (value: T) => void = () => undefined;
  const promise = new Promise<T>((resolve) => {
    settle = resolve;
  });
  return {
    promise,
    resolve: (value: T) => {
      settle(value);
    },
  };
}

const answers = (reply: Reply<CalcResult> | Record<string, unknown>): Calculate => {
  return () => Promise.resolve(reply);
};
const hangs: Calculate = () => new Promise(() => undefined);
const throws: Calculate = () => Promise.reject(new Error("RuntimeError: unreachable"));

async function failure(promise: Promise<unknown>): Promise<EngineError> {
  const err: unknown = await promise.then(
    () => undefined,
    (e: unknown) => e,
  );
  if (!(err instanceof EngineError)) throw new Error("expected an EngineError rejection");
  return err;
}

describe("createEngineClient", () => {
  let client: EngineClient | undefined;

  afterEach(() => {
    client?.dispose();
    vi.useRealTimers();
  });

  it("calculate loads the engine once and returns the parsed result", async () => {
    const { workers, spawn } = harness([answers({ ok: true, value: RESULT })]);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    await expect(client.load()).resolves.toEqual(INFO);
    await expect(client.calculate(BUILD)).resolves.toEqual(RESULT);
    expect(workers.map((w) => w.loads)).toEqual([1]);
  });

  it("classes loads the engine once and returns the parsed class list", async () => {
    const { workers, spawn } = harness([answers({ ok: true, value: RESULT })]);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    await expect(client.classes()).resolves.toEqual([WITCH]);
    expect(workers.map((w) => w.loads)).toEqual([1]);
  });

  it("tree loads the engine once and returns the payload as the renderer's model", async () => {
    const { workers, spawn } = harness([answers({ ok: true, value: RESULT })]);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    await expect(client.tree()).resolves.toEqual(TREE);
    expect(workers.map((w) => w.loads)).toEqual([1]);
  });

  it("tree rejects a payload outside the contract as an invalid response", async () => {
    const reply = { ok: true, value: { ...RAW_TREE, version: 2 } };
    const { spawn } = harness([answers({ ok: true, value: RESULT })], [loadsInfo], reply);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    const err = await failure(client.tree());

    expect(err.failure).toEqual({ source: "worker", kind: "invalid-response" });
  });

  it("editTree and treePath send the XML to the worker and return its parsed answers", async () => {
    const calls: string[] = [];
    const ops = [{ op: "alloc", node_id: 4 }];
    const { spawn } = harness(
      [answers({ ok: true, value: RESULT })],
      [loadsInfo],
      undefined,
      (call) => {
        calls.push(call);
        return { ok: true, value: call.startsWith("edit") ? { ops } : { path: [4] } };
      },
    );
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    await expect(client.editTree("<x/>", { kind: "alloc", node: 4 })).resolves.toEqual({ ops });
    await expect(client.treePath("<x/>", 4)).resolves.toEqual({ path: [4] });
    expect(calls).toEqual(['edit:<x/>:{"kind":"alloc","node":4}', "path:<x/>:4"]);
  });

  it("editXml, treeVariant and treeSpec send the XML to the worker and return its parsed answers", async () => {
    const calls: string[] = [];
    const answer = (call: string): unknown => {
      if (call.startsWith("editXml")) return { xml: "<edited/>" };
      if (call.startsWith("variant")) return { variant: 20051 };
      return { classId: 3, ascendancy: "Duelist1" };
    };
    const { spawn } = harness(
      [answers({ ok: true, value: RESULT })],
      [loadsInfo],
      undefined,
      (call) => {
        calls.push(call);
        return { ok: true, value: answer(call) };
      },
    );
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });
    const edits: readonly TreeChange[] = [
      { kind: "setAscendancy", ascendancy: "Duelist2" },
      { kind: "alloc", node: 4 },
    ];

    await expect(client.editXml("<x/>", edits)).resolves.toEqual({ xml: "<edited/>" });
    await expect(client.treeVariant("<x/>", 635)).resolves.toEqual({ variant: 20051 });
    await expect(client.treeSpec("<x/>")).resolves.toEqual({ classId: 3, ascendancy: "Duelist1" });
    expect(calls).toEqual([
      `editXml:<x/>:${JSON.stringify(edits)}`,
      "variant:<x/>:635",
      "spec:<x/>",
    ]);
  });

  it("editXml rejects an answer without the edited XML as an invalid response", async () => {
    const { spawn } = harness(
      [answers({ ok: true, value: RESULT })],
      [loadsInfo],
      undefined,
      () => ({ ok: true, value: { xml: "" } }),
    );
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    const err = await failure(client.editXml("<x/>", []));

    expect(err.failure).toEqual({ source: "worker", kind: "invalid-response" });
  });

  it("editTree rejects with the typed InvalidOp error and keeps the worker", async () => {
    const error = { source: "build", error: { kind: "InvalidOp", fault: "NoPath" } };
    const { workers, spawn } = harness(
      [answers({ ok: true, value: RESULT })],
      [loadsInfo],
      undefined,
      () => ({ ok: false, error }),
    );
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    const err = await failure(client.editTree("<x/>", { kind: "alloc", node: 4 }));

    expect(err.failure).toEqual(error);
    expect(workers).toHaveLength(1);
  });

  it("configOptions returns the parsed option sections", async () => {
    const { spawn } = harness([answers({ ok: true, value: RESULT })]);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    await expect(client.configOptions()).resolves.toEqual(CONFIG_SECTIONS);
  });

  it("explain returns the parsed breakdown", async () => {
    const { spawn } = harness([answers({ ok: true, value: RESULT })]);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    await expect(client.explain(BUILD, "Life")).resolves.toEqual(BREAKDOWN);
  });

  it("calculate drops output keys outside the contract", async () => {
    const reply = { ok: true, value: { ...RESULT, output: { Life: 683, Unknown: 1 } } };
    const { spawn } = harness([answers(reply)]);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    await expect(client.calculate(BUILD)).resolves.toEqual({ ...RESULT, output: { Life: 683 } });
  });

  it("calculate rejects with the typed build error and keeps the worker", async () => {
    const { workers, spawn } = harness([
      answers({ ok: false, error: { source: "build", error: { kind: "Corrupt" } } }),
    ]);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    const err = await failure(client.calculate(BUILD));

    expect(err.failure).toEqual({ source: "build", error: { kind: "Corrupt" } });
    expect(client.restarts).toBe(0);
    expect(workers).toHaveLength(1);
  });

  it("calculate rejects with the typed calc error for a budget overrun", async () => {
    const error = { kind: "BudgetExceeded", stage: "attributes", counter: "Iterations" };
    const { spawn } = harness([answers({ ok: false, error: { source: "calc", error } })]);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    expect((await failure(client.calculate(BUILD))).failure).toEqual({ source: "calc", error });
  });

  it("load rejects with the typed data error, which reads as the engine-start copy", async () => {
    const error = { kind: "MissingFile", message: "constants file is missing" };
    const { workers, spawn } = harness(
      [answers({ ok: true, value: RESULT })],
      [() => Promise.resolve({ ok: false, error: { source: "data", error } })],
    );
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    const err = await failure(client.load());

    expect(err.failure).toEqual({ source: "data", error });
    expect(describeImportFailure(err.failure, "code", "0_5")).toBe(ENGINE_DATA_FAILED);
    expect(workers).toHaveLength(1);
  });

  it("calculate reports a reply outside the contract as an invalid response", async () => {
    const { spawn } = harness([
      answers({ ok: false, error: { source: "build", error: { kind: "NewVariant" } } }),
    ]);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    const err = await failure(client.calculate(BUILD));

    expect(err.failure).toEqual({ source: "worker", kind: "invalid-response" });
    expect(client.restarts).toBe(0);
  });

  it("an invalid load response is not cached, so the next load asks the worker again", async () => {
    const invalidOnce: Load = (attempt) =>
      Promise.resolve({ ok: true, value: attempt === 1 ? { kind: "native" } : INFO });
    const { workers, spawn } = harness([answers({ ok: true, value: RESULT })], [invalidOnce]);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

    const err = await failure(client.load());

    expect(err.failure).toEqual({ source: "worker", kind: "invalid-response" });
    await expect(client.load()).resolves.toEqual(INFO);
    expect(workers.map((w) => w.loads)).toEqual([2]);
    expect(client.restarts).toBe(0);
  });

  it("dispose rejects a pending call without respawning the worker", async () => {
    const { workers, spawn } = harness([hangs]);
    client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });
    await client.load();

    const pending = failure(client.calculate(BUILD));
    client.dispose();

    expect((await pending).failure).toEqual({ source: "worker", kind: "crashed" });
    expect(client.restarts).toBe(0);
    expect(workers.map((w) => w.terminated)).toEqual([true]);
  });

  describe("when the worker fails", () => {
    beforeEach(() => {
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    });

    it("a call past the timeout rejects, terminates the worker and respawns it", async () => {
      const { workers, spawn } = harness([hangs, answers({ ok: true, value: RESULT })]);
      client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });
      await client.load();

      const pending = failure(client.calculate(BUILD));
      await vi.advanceTimersByTimeAsync(TIMEOUT_MS);
      const err = await pending;

      expect(err.failure).toEqual({ source: "worker", kind: "timeout" });
      expect(client.restarts).toBe(1);
      expect(workers.map((w) => w.terminated)).toEqual([true, false]);
      await expect(client.calculate(BUILD)).resolves.toEqual(RESULT);
      expect(workers.map((w) => w.loads)).toEqual([1, 1]);
    });

    it.each<[string, (worker: FakeWorker | undefined) => Promise<unknown>, string]>([
      ["times out", () => vi.advanceTimersByTimeAsync(LOAD_TIMEOUT_MS), "load-timeout"],
      [
        "crashes",
        (worker) => {
          worker?.crash(new Error("worker script failed"));
          return Promise.resolve();
        },
        "crashed",
      ],
    ])("a load that %s fails and the next calculate loads a new worker", async (_, fail, kind) => {
      const reached = deferred<undefined>();
      const stalls: Load = () => {
        reached.resolve(undefined);
        return new Promise(() => undefined);
      };
      const { workers, spawn } = harness(
        [answers({ ok: true, value: RESULT })],
        [stalls, loadsInfo],
      );
      client = createEngineClient({
        spawn,
        timeoutMs: TIMEOUT_MS,
        loadTimeoutMs: LOAD_TIMEOUT_MS,
      });

      const pending = failure(client.load());
      await reached.promise;
      await fail(workers[0]);

      expect((await pending).failure).toEqual({ source: "worker", kind });
      expect(client.restarts).toBe(1);
      await expect(client.calculate(BUILD)).resolves.toEqual(RESULT);
      expect(workers.map((w) => [w.loads, w.terminated])).toEqual([
        [1, true],
        [1, false],
      ]);
    });

    it("a load slower than the calculation timeout but inside its own timeout succeeds", async () => {
      const reply = deferred<Reply<EngineInfo>>();
      const { workers, spawn } = harness(
        [answers({ ok: true, value: RESULT })],
        [() => reply.promise],
      );
      client = createEngineClient({
        spawn,
        timeoutMs: TIMEOUT_MS,
        loadTimeoutMs: LOAD_TIMEOUT_MS,
      });

      const pending = client.calculate(BUILD);
      await vi.advanceTimersByTimeAsync(LOAD_TIMEOUT_MS - 1);
      reply.resolve({ ok: true, value: INFO });

      await expect(pending).resolves.toEqual(RESULT);
      expect(client.restarts).toBe(0);
      expect(workers.map((w) => w.terminated)).toEqual([false]);
    });

    it("a load past its timeout reports the engine data failure copy", async () => {
      const { spawn } = harness(
        [answers({ ok: true, value: RESULT })],
        [() => new Promise(() => undefined)],
      );
      client = createEngineClient({
        spawn,
        timeoutMs: TIMEOUT_MS,
        loadTimeoutMs: LOAD_TIMEOUT_MS,
      });

      const pending = failure(client.calculate(BUILD));
      await vi.advanceTimersByTimeAsync(LOAD_TIMEOUT_MS);
      const err = await pending;

      expect(err.failure).toEqual({ source: "worker", kind: "load-timeout" });
      expect(describeImportFailure(err.failure, "code", "0_5")).toBe(ENGINE_DATA_FAILED);
    });

    it("a call queued behind one that times out fails as soon as the worker is terminated", async () => {
      const taken = deferred<undefined>();
      let dispatched = 0;
      const stalls: Calculate = () => {
        dispatched += 1;
        taken.resolve(undefined);
        return new Promise(() => undefined);
      };
      const { spawn } = harness([stalls, answers({ ok: true, value: RESULT })]);
      client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });
      await client.load();

      const first = failure(client.calculate(BUILD));
      await taken.promise;
      await vi.advanceTimersByTimeAsync(TIMEOUT_MS / 2);
      let secondSettled = false;
      const second = failure(client.calculate(BUILD)).finally(() => {
        secondSettled = true;
      });
      await vi.advanceTimersByTimeAsync(TIMEOUT_MS / 2);

      expect(secondSettled).toBe(true);
      expect((await first).failure).toEqual({ source: "worker", kind: "timeout" });
      expect((await second).failure).toEqual({ source: "worker", kind: "timeout" });
      expect(dispatched).toBe(1);
      expect(client.restarts).toBe(1);
    });

    it("a queued call's timeout starts when the worker takes it, not while it waits", async () => {
      const taken = [deferred<undefined>(), deferred<undefined>()];
      const replies = [deferred<Reply<CalcResult>>(), deferred<Reply<CalcResult>>()];
      let calls = 0;
      const slow: Calculate = (build) => {
        const call = calls++;
        taken[call]?.resolve(undefined);
        return replies[call]?.promise ?? hangs(build);
      };
      const { spawn } = harness([slow]);
      client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

      const first = client.calculate(BUILD);
      const second = client.calculate(BUILD);
      await taken[0]?.promise;
      await vi.advanceTimersByTimeAsync(TIMEOUT_MS - 1);
      replies[0]?.resolve({ ok: true, value: RESULT });
      await expect(first).resolves.toEqual(RESULT);
      await taken[1]?.promise;
      await vi.advanceTimersByTimeAsync(TIMEOUT_MS - 1);
      replies[1]?.resolve({ ok: true, value: RESULT });

      await expect(second).resolves.toEqual(RESULT);
      expect(client.restarts).toBe(0);
    });

    it("a call one millisecond inside the timeout still succeeds", async () => {
      const reached = deferred<undefined>();
      const answer = deferred<Reply<CalcResult>>();
      const slow: Calculate = () => {
        reached.resolve(undefined);
        return answer.promise;
      };
      const { spawn } = harness([slow]);
      client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });
      await client.load();

      const pending = client.calculate(BUILD);
      await reached.promise;
      await vi.advanceTimersByTimeAsync(TIMEOUT_MS - 1);
      answer.resolve({ ok: true, value: RESULT });

      await expect(pending).resolves.toEqual(RESULT);
      expect(client.restarts).toBe(0);
    });

    it("a panic inside the engine rejects as crashed and the next call uses a new worker", async () => {
      const { workers, spawn } = harness([throws, answers({ ok: true, value: RESULT })]);
      client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });

      const err = await failure(client.calculate(BUILD));

      expect(err.failure).toEqual({ source: "worker", kind: "crashed" });
      expect(client.restarts).toBe(1);
      await expect(client.calculate(BUILD)).resolves.toEqual(RESULT);
      expect(workers).toHaveLength(2);
    });

    it("a worker error event rejects the pending call as crashed and respawns", async () => {
      const { workers, spawn } = harness([hangs, answers({ ok: true, value: RESULT })]);
      client = createEngineClient({ spawn, timeoutMs: TIMEOUT_MS });
      await client.load();

      const pending = failure(client.calculate(BUILD));
      workers[0]?.crash(new Error("worker script failed"));
      const err = await pending;

      expect(err.failure).toEqual({ source: "worker", kind: "crashed" });
      expect(client.restarts).toBe(1);
      await expect(client.calculate(BUILD)).resolves.toEqual(RESULT);
    });
  });
});
