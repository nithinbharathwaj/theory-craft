import type { Remote } from "comlink";
import type { z } from "zod";

import type { TreeModel } from "../features/tree/render/model.ts";

import type { EngineClient } from "./Engine.ts";
import { EngineError } from "./EngineError.ts";
import {
  type Breakdown,
  BreakdownSchema,
  type BuildText,
  type CalcResult,
  CalcResultSchema,
  type ClassInfo,
  ClassListSchema,
  type ConfigSection,
  ConfigSectionListSchema,
  type EngineImpl,
  type EngineInfo,
  EngineInfoSchema,
  ErrorPayloadSchema,
  type ItemRead,
  ItemReadListSchema,
  type NumericOutputKey,
} from "./contract.ts";
import { TreeSchema } from "./tree.ts";

export const DEFAULT_TIMEOUT_MS = 10_000;
export const DEFAULT_LOAD_TIMEOUT_MS = 60_000;

export interface WorkerHandle {
  readonly api: Remote<EngineImpl>;
  terminate(): void;
  onCrash(listener: (cause: unknown) => void): void;
}

export interface EngineClientOptions {
  readonly spawn: () => WorkerHandle;
  readonly timeoutMs?: number;
  readonly loadTimeoutMs?: number;
}

interface Generation {
  readonly handle: WorkerHandle;
  readonly lost: Promise<never>;
  readonly lose: (reason: EngineError) => void;
  idle: Promise<void>;
  info: Promise<EngineInfo> | undefined;
}

function spawnGeneration(spawn: () => WorkerHandle): Generation {
  const handle = spawn();
  let lose: (reason: EngineError) => void = () => undefined;
  const lost = new Promise<never>((_, reject) => {
    lose = reject;
  });
  void lost.catch(() => undefined);
  handle.onCrash((cause) => {
    lose(new EngineError({ source: "worker", kind: "crashed" }, { cause }));
  });
  return { handle, lost, lose, idle: Promise.resolve(), info: undefined };
}

function unwrap<T>(reply: unknown, schema: z.ZodType<T>): T {
  if (typeof reply === "object" && reply !== null && "ok" in reply) {
    if (reply.ok === true && "value" in reply) {
      const value = schema.safeParse(reply.value);
      if (value.success) return value.data;
    } else if (reply.ok === false && "error" in reply) {
      const error = ErrorPayloadSchema.safeParse(reply.error);
      if (error.success) throw new EngineError(error.data);
    }
  }
  throw new EngineError({ source: "worker", kind: "invalid-response" });
}

export function createEngineClient({
  spawn,
  timeoutMs = DEFAULT_TIMEOUT_MS,
  loadTimeoutMs = DEFAULT_LOAD_TIMEOUT_MS,
}: EngineClientOptions): EngineClient {
  let current: Generation | undefined;
  let restarts = 0;

  const generation = (): Generation => (current ??= spawnGeneration(spawn));

  const restart = (failed: Generation, reason: EngineError): void => {
    if (current !== failed) return;
    failed.lose(reason);
    failed.handle.terminate();
    restarts += 1;
    current = spawnGeneration(spawn);
  };

  async function call<T>(
    gen: Generation,
    invoke: (api: Remote<EngineImpl>) => Promise<unknown>,
    schema: z.ZodType<T>,
    timeout: { readonly ms: number; readonly kind: "timeout" | "load-timeout" } = {
      ms: timeoutMs,
      kind: "timeout",
    },
  ): Promise<T> {
    const previous = gen.idle;
    let release: () => void = () => undefined;
    gen.idle = new Promise((resolve) => {
      release = resolve;
    });
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      await Promise.race([gen.lost, previous]);
      const timedOut = new Promise<never>((_, reject) => {
        timer = setTimeout(() => {
          reject(new EngineError({ source: "worker", kind: timeout.kind }));
        }, timeout.ms);
      });
      return unwrap(await Promise.race([invoke(gen.handle.api), timedOut, gen.lost]), schema);
    } catch (err: unknown) {
      const error =
        err instanceof EngineError
          ? err
          : new EngineError({ source: "worker", kind: "crashed" }, { cause: err });
      if (error.failure.source === "worker" && error.failure.kind !== "invalid-response") {
        restart(gen, error);
      }
      throw error;
    } finally {
      clearTimeout(timer);
      release();
    }
  }

  const loaded = (gen: Generation): Promise<EngineInfo> => {
    gen.info ??= call(gen, (api) => api.load(), EngineInfoSchema, {
      ms: loadTimeoutMs,
      kind: "load-timeout",
    }).catch((err: unknown) => {
      gen.info = undefined;
      throw err;
    });
    return gen.info;
  };

  return {
    get restarts() {
      return restarts;
    },
    load: () => loaded(generation()),
    async classes(): Promise<readonly ClassInfo[]> {
      const gen = generation();
      await loaded(gen);
      return call(gen, (api) => api.classes(), ClassListSchema);
    },
    async configOptions(): Promise<readonly ConfigSection[]> {
      const gen = generation();
      await loaded(gen);
      return call(gen, (api) => api.configOptions(), ConfigSectionListSchema);
    },
    async calculate(build: BuildText): Promise<CalcResult> {
      const gen = generation();
      await loaded(gen);
      return call(gen, (api) => api.calculate(build), CalcResultSchema);
    },
    async tree(): Promise<TreeModel> {
      const gen = generation();
      await loaded(gen);
      return call(gen, (api) => api.tree(), TreeSchema);
    },
    async explain(build: BuildText, stat: NumericOutputKey): Promise<Breakdown> {
      const gen = generation();
      await loaded(gen);
      return call(gen, (api) => api.explain(build, stat), BreakdownSchema);
    },
    async readItems(texts: readonly string[]): Promise<readonly ItemRead[]> {
      const gen = generation();
      await loaded(gen);
      return call(gen, (api) => api.readItems(texts), ItemReadListSchema);
    },
    dispose() {
      if (current === undefined) return;
      const cause = new Error("engine client disposed");
      current.lose(new EngineError({ source: "worker", kind: "crashed" }, { cause }));
      current.handle.terminate();
      current = undefined;
    },
  };
}
