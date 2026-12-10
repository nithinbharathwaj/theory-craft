import type { Remote } from "comlink";
import type { z } from "zod";

import type { EngineClient } from "./Engine.ts";
import { EngineError } from "./EngineError.ts";
import {
  type BuildText,
  type CalcResult,
  CalcResultSchema,
  type EngineImpl,
  type EngineInfo,
  EngineInfoSchema,
  ErrorPayloadSchema,
} from "./contract.ts";

export const DEFAULT_TIMEOUT_MS = 10_000;

export interface WorkerHandle {
  readonly api: Remote<EngineImpl>;
  terminate(): void;
  onCrash(listener: (cause: unknown) => void): void;
}

export interface EngineClientOptions {
  readonly spawn: () => WorkerHandle;
  readonly timeoutMs?: number;
}

interface Generation {
  readonly handle: WorkerHandle;
  readonly crashed: Promise<never>;
  info: Promise<EngineInfo> | undefined;
}

function spawnGeneration(spawn: () => WorkerHandle): Generation {
  const handle = spawn();
  const crashed = new Promise<never>((_, reject) => {
    handle.onCrash((cause) => {
      reject(new EngineError({ source: "worker", kind: "crashed" }, { cause }));
    });
  });
  void crashed.catch(() => undefined);
  return { handle, crashed, info: undefined };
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
}: EngineClientOptions): EngineClient {
  let current: Generation | undefined;
  let restarts = 0;

  const generation = (): Generation => (current ??= spawnGeneration(spawn));

  const restart = (failed: Generation): void => {
    if (current !== failed) return;
    failed.handle.terminate();
    restarts += 1;
    current = spawnGeneration(spawn);
  };

  async function call<T>(
    gen: Generation,
    invoke: (api: Remote<EngineImpl>) => Promise<unknown>,
    schema: z.ZodType<T>,
  ): Promise<T> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const timedOut = new Promise<never>((_, reject) => {
      timer = setTimeout(() => {
        reject(new EngineError({ source: "worker", kind: "timeout" }));
      }, timeoutMs);
    });
    try {
      return unwrap(await Promise.race([invoke(gen.handle.api), timedOut, gen.crashed]), schema);
    } catch (err: unknown) {
      if (err instanceof EngineError) {
        if (err.failure.source === "worker" && err.failure.kind !== "invalid-response") {
          restart(gen);
        }
        throw err;
      }
      restart(gen);
      throw new EngineError({ source: "worker", kind: "crashed" }, { cause: err });
    } finally {
      clearTimeout(timer);
    }
  }

  const loaded = (gen: Generation): Promise<EngineInfo> => {
    gen.info ??= call(gen, (api) => api.load(), EngineInfoSchema).catch((err: unknown) => {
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
    async calculate(build: BuildText): Promise<CalcResult> {
      const gen = generation();
      await loaded(gen);
      return call(gen, (api) => api.calculate(build), CalcResultSchema);
    },
    dispose() {
      current?.handle.terminate();
      current = undefined;
    },
  };
}
