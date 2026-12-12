import { z } from "zod";

import { toCalcResult } from "../adapt.ts";
import { parseClasses } from "../classes.ts";
import type {
  BuildText,
  CalcResult,
  ClassInfo,
  EngineImpl,
  EngineInfo,
  Reply,
} from "../contract.ts";
import { dataUrl } from "../dataUrl.ts";
import { RawCalculationSchema, RawEngineErrorSchema } from "../wasmPayload.ts";

export interface WasmCalculator {
  readonly pobCommit: string;
  readonly treeVersion: string;
  calculateXml(xml: string): unknown;
  calculateCode(code: string): unknown;
}

export type DataFiles = ReadonlyMap<string, Uint8Array>;

export interface WasmEngineDeps {
  readonly dataDir: string;
  readonly fetchBytes: (url: URL, cache: RequestCache) => Promise<Uint8Array>;
  readonly instantiate: (manifest: Uint8Array, files: DataFiles) => Promise<WasmCalculator>;
  readonly now: () => number;
}

interface Loaded {
  readonly engine: WasmCalculator;
  readonly files: DataFiles;
  readonly manifest: Manifest | undefined;
}

const ManifestSchema = z.object({
  files: z.array(
    z.object({
      name: z.string(),
      path: z.string().regex(/^(?!.*\.\.)[\w][\w./-]*$/),
    }),
  ),
});

type Manifest = z.infer<typeof ManifestSchema>;

type Failure = Exclude<Reply<never>, { ok: true }>;

function violation(what: string, cause: unknown): Failure {
  const detail = cause instanceof Error ? cause.message : String(cause);
  return { ok: false, violation: `${what}: ${detail}` };
}

function fetchFailed(path: string): Failure {
  return { ok: false, error: { source: "data", error: { kind: "Fetch", path } } };
}

function fromThrown(thrown: unknown, what: string): Failure {
  if (thrown instanceof Error) throw thrown;
  const payload = RawEngineErrorSchema.safeParse(thrown);
  return payload.success ? { ok: false, error: payload.data } : violation(what, payload.error);
}

function readManifest(bytes: Uint8Array): Manifest | undefined {
  try {
    const parsed = ManifestSchema.safeParse(JSON.parse(new TextDecoder().decode(bytes)));
    return parsed.success ? parsed.data : undefined;
  } catch (err: unknown) {
    if (err instanceof SyntaxError) return undefined;
    throw err;
  }
}

export function createWasmEngine(deps: WasmEngineDeps): EngineImpl {
  let loading: Promise<Reply<Loaded>> | undefined;
  let classes: readonly ClassInfo[] | undefined;

  const url = (path: string) => dataUrl(`data/${deps.dataDir}/${path}`);

  const fetchFile = async (path: string, cache: RequestCache): Promise<Uint8Array | undefined> => {
    try {
      return await deps.fetchBytes(url(path), cache);
    } catch {
      return undefined;
    }
  };

  const load = async (): Promise<Reply<Loaded>> => {
    const manifestBytes = await fetchFile("manifest.json", "no-cache");
    if (manifestBytes === undefined) return fetchFailed("manifest.json");
    const manifest = readManifest(manifestBytes);
    const paths = manifest?.files.map((file) => file.path) ?? [];
    const fetched = await Promise.all(
      paths.map(async (path) => [path, await fetchFile(path, "force-cache")] as const),
    );
    const files = new Map<string, Uint8Array>();
    for (const [path, bytes] of fetched) {
      if (bytes === undefined) return fetchFailed(path);
      files.set(path, bytes);
    }
    try {
      const engine = await deps.instantiate(manifestBytes, files);
      return { ok: true, value: { engine, files, manifest } };
    } catch (thrown: unknown) {
      return fromThrown(thrown, "data load error");
    }
  };

  const loaded = async (): Promise<Reply<Loaded>> => {
    const current = (loading ??= load());
    let ok = false;
    try {
      const reply = await current;
      ok = reply.ok;
      return reply;
    } finally {
      if (!ok && loading === current) loading = undefined;
    }
  };

  const readClasses = ({ files, manifest }: Loaded): Reply<readonly ClassInfo[]> => {
    const path = manifest?.files.find((file) => file.name === "classes")?.path;
    const bytes = path === undefined ? undefined : files.get(path);
    if (bytes === undefined) return violation("classes", "the manifest lists no classes file");
    try {
      return { ok: true, value: parseClasses(JSON.parse(new TextDecoder().decode(bytes))) };
    } catch (err: unknown) {
      if (err instanceof SyntaxError || err instanceof z.ZodError) return violation("classes", err);
      throw err;
    }
  };

  const run = (engine: WasmCalculator, build: BuildText): Reply<unknown> => {
    const text = build.text.trim();
    try {
      const raw = build.format === "code" ? engine.calculateCode(text) : engine.calculateXml(text);
      return { ok: true, value: raw };
    } catch (thrown: unknown) {
      return fromThrown(thrown, "calculation error");
    }
  };

  return {
    async load(): Promise<Reply<EngineInfo>> {
      const reply = await loaded();
      if (!reply.ok) return reply;
      const { engine } = reply.value;
      return {
        ok: true,
        value: { kind: "wasm", pobCommit: engine.pobCommit, treeVersion: engine.treeVersion },
      };
    },
    async classes(): Promise<Reply<readonly ClassInfo[]>> {
      if (classes !== undefined) return { ok: true, value: classes };
      const reply = await loaded();
      if (!reply.ok) return reply;
      const read = readClasses(reply.value);
      if (read.ok) classes = read.value;
      return read;
    },
    async calculate(build: BuildText): Promise<Reply<CalcResult>> {
      const reply = await loaded();
      if (!reply.ok) return reply;
      const started = deps.now();
      const ran = run(reply.value.engine, build);
      if (!ran.ok) return ran;
      const raw = RawCalculationSchema.safeParse(ran.value);
      if (!raw.success) return violation("calculation", raw.error);
      try {
        return { ok: true, value: toCalcResult(raw.data, Math.max(0, deps.now() - started)) };
      } catch (err: unknown) {
        if (err instanceof z.ZodError) return violation("calculation output", err);
        throw err;
      }
    },
  };
}
