import type { EngineImpl } from "../contract.ts";
import init, { Engine } from "../wasm/pkg/tc_wasm.js";
import { createWasmEngine } from "../wasm/wasmEngine.ts";

async function fetchBytes(url: URL, cache: RequestCache, signal: AbortSignal): Promise<Uint8Array> {
  const response = await fetch(url, { cache, signal });
  if (!response.ok) throw new Error(`${url.href} answered ${String(response.status)}`);
  return new Uint8Array(await response.arrayBuffer());
}

export function createEngineImpl(): EngineImpl {
  return createWasmEngine({
    dataDir: __ENGINE_DATA_DIR__,
    manifestSha256: __ENGINE_MANIFEST_SHA256__,
    fetchBytes,
    instantiate: async (manifest, files) => {
      await init();
      return Engine.load(manifest, new Map(files));
    },
    now: () => performance.now(),
  });
}
