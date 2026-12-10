import { wrap } from "comlink";

import type { WorkerHandle } from "./client.ts";
import type { EngineImpl } from "./contract.ts";

export function spawnBrowserWorker(): WorkerHandle {
  const worker = new Worker(new URL("./worker/engine.worker.ts", import.meta.url), {
    type: "module",
    name: "engine",
  });
  return {
    api: wrap<EngineImpl>(worker),
    terminate: () => {
      worker.terminate();
    },
    onCrash: (listener) => {
      worker.addEventListener("error", listener);
      worker.addEventListener("messageerror", listener);
    },
  };
}
