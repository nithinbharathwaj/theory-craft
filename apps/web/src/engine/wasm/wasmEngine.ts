import { z } from "zod";

import { toCalcResult } from "../adapt.ts";
import { parseClasses } from "../classes.ts";
import { parseConfigOptions } from "../configOptions.ts";
import {
  type Breakdown,
  BreakdownSchema,
  type BuildText,
  type CalcResult,
  type Comparison,
  type EngineImpl,
  type EngineInfo,
  type NumericOutputKey,
  type Reply,
  type TreeEdit,
  type TreeOps,
  type TreePath,
  type TreeSpec,
  type TreeVariant,
  type TreeXml,
  TreeOpsSchema,
  TreePathSchema,
  TreeSpecSchema,
  TreeVariantSchema,
  TreeXmlSchema,
} from "../contract.ts";
import { DEFAULT_LOAD_TIMEOUT_MS } from "../client.ts";
import { dataUrl } from "../dataUrl.ts";
import {
  type RawCalculation,
  RawCalculationSchema,
  RawComparisonSchema,
  RawEngineErrorSchema,
} from "../wasmPayload.ts";

/** Half the client's load timeout; the other half is kept for compiling and instantiating the module. */
export const LOAD_FETCH_BUDGET_MS = DEFAULT_LOAD_TIMEOUT_MS / 2;

export interface WasmCalculator {
  readonly pobCommit: string;
  readonly treeVersion: string;
  calculateXml(xml: string): unknown;
  calculateCode(code: string): unknown;
  tree(): unknown;
  allocPath(xml: string, node: number): unknown;
  deallocPath(xml: string, node: number): unknown;
  setVariant(xml: string, node: number, effect: number): unknown;
  path(xml: string, node: number): unknown;
  editXml(xml: string, edits: unknown[]): unknown;
  variant(xml: string, node: number): unknown;
  spec(xml: string): unknown;
  explainXml(xml: string, stat: string): unknown;
  explainCode(code: string, stat: string): unknown;
  diffXml(base: string, candidate: string): unknown;
}

export type DataFiles = ReadonlyMap<string, Uint8Array>;

export interface WasmEngineDeps {
  /** The `pob-<sha8>` directory under `data/` to load. */
  readonly dataDir: string;
  /** The hex SHA-256 of the manifest.json this build of the app was built against. */
  readonly manifestSha256: string;
  /**
   * Fetch `url`, rejecting on a non-OK answer. `cache` is the HTTP cache mode: `no-cache`
   * revalidates manifest.json, the one data file whose content can change under its name;
   * `force-cache` reads the content-hashed files from the cache; `reload` bypasses the cache
   * after a cached read failed or did not match its hash. `signal` aborts when the load's shared
   * download budget (`LOAD_FETCH_BUDGET_MS`) runs out.
   */
  readonly fetchBytes: (url: URL, cache: RequestCache, signal: AbortSignal) => Promise<Uint8Array>;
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

const STALE_MANIFEST: Failure = {
  ok: false,
  error: {
    source: "data",
    error: { kind: "Digest", message: "manifest.json does not match this version of the app" },
  },
};

function isDigestError(reply: Reply<unknown>): boolean {
  return (
    !reply.ok &&
    "error" in reply &&
    reply.error.source === "data" &&
    reply.error.error.kind === "Digest"
  );
}

// Insecure contexts (plain http off localhost) have no `crypto.subtle`; there the manifest is
// trusted through `no-cache` revalidation plus the engine's per-file digests.
function subtleCrypto(): SubtleCrypto | undefined {
  const subtle: SubtleCrypto | undefined = globalThis.crypto.subtle;
  return subtle;
}

async function sha256Hex(subtle: SubtleCrypto, bytes: Uint8Array<ArrayBuffer>): Promise<string> {
  const digest = await subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

function downloadDeadline(): { readonly signal: AbortSignal; readonly clear: () => void } {
  const controller = new AbortController();
  const timer = setTimeout(() => {
    controller.abort(new DOMException("the data download budget is spent", "TimeoutError"));
  }, LOAD_FETCH_BUDGET_MS);
  return {
    signal: controller.signal,
    clear: () => {
      clearTimeout(timer);
    },
  };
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

  const url = (path: string) => dataUrl(`data/${deps.dataDir}/${path}`);

  const fetchFile = async (
    path: string,
    cache: RequestCache,
    signal: AbortSignal,
  ): Promise<Uint8Array | undefined> => {
    if (signal.aborted) return undefined;
    try {
      return await deps.fetchBytes(url(path), cache, signal);
    } catch {
      return cache === "force-cache" ? fetchFile(path, "reload", signal) : undefined;
    }
  };

  const fetchManifest = async (signal: AbortSignal): Promise<Reply<Uint8Array>> => {
    const subtle = subtleCrypto();
    for (const cache of ["no-cache", "reload"] as const) {
      const bytes = await fetchFile("manifest.json", cache, signal);
      if (bytes === undefined) return fetchFailed("manifest.json");
      if (
        subtle === undefined ||
        (await sha256Hex(subtle, new Uint8Array(bytes))) === deps.manifestSha256
      ) {
        return { ok: true, value: bytes };
      }
    }
    return STALE_MANIFEST;
  };

  const fetchAll = async (
    paths: readonly string[],
    cache: RequestCache,
    signal: AbortSignal,
  ): Promise<Reply<DataFiles>> => {
    const fetched = await Promise.all(
      paths.map(async (path) => [path, await fetchFile(path, cache, signal)] as const),
    );
    const files = new Map<string, Uint8Array>();
    for (const [path, bytes] of fetched) {
      if (bytes === undefined) return fetchFailed(path);
      files.set(path, bytes);
    }
    return { ok: true, value: files };
  };

  const instantiate = async (
    manifest: Uint8Array,
    files: DataFiles,
  ): Promise<Reply<WasmCalculator>> => {
    try {
      return { ok: true, value: await deps.instantiate(manifest, files) };
    } catch (thrown: unknown) {
      return fromThrown(thrown, "data load error");
    }
  };

  const loadWithin = async (signal: AbortSignal): Promise<Reply<Loaded>> => {
    const manifestBytes = await fetchManifest(signal);
    if (!manifestBytes.ok) return manifestBytes;
    const manifest = readManifest(manifestBytes.value);
    const paths = manifest?.files.map((file) => file.path) ?? [];
    let files = await fetchAll(paths, "force-cache", signal);
    if (!files.ok) return files;
    let engine = await instantiate(manifestBytes.value, files.value);
    if (isDigestError(engine)) {
      files = await fetchAll(paths, "reload", signal);
      if (!files.ok) return files;
      engine = await instantiate(manifestBytes.value, files.value);
    }
    if (!engine.ok) return engine;
    return { ok: true, value: { engine: engine.value, files: files.value, manifest } };
  };

  const load = async (): Promise<Reply<Loaded>> => {
    const deadline = downloadDeadline();
    try {
      return await loadWithin(deadline.signal);
    } finally {
      deadline.clear();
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

  const readFile = <T>(
    { files, manifest }: Loaded,
    name: string,
    parse: (text: string) => T,
  ): Reply<T> => {
    const path = manifest?.files.find((file) => file.name === name)?.path;
    const bytes = path === undefined ? undefined : files.get(path);
    if (bytes === undefined) return violation(name, `the manifest lists no ${name} file`);
    try {
      return { ok: true, value: parse(new TextDecoder().decode(bytes)) };
    } catch (err: unknown) {
      if (err instanceof SyntaxError || err instanceof z.ZodError) return violation(name, err);
      throw err;
    }
  };

  const cached = <T>(name: string, parse: (text: string) => T) => {
    let value: T | undefined;
    return async (): Promise<Reply<T>> => {
      if (value !== undefined) return { ok: true, value };
      const reply = await loaded();
      if (!reply.ok) return reply;
      const read = readFile(reply.value, name, parse);
      if (read.ok) value = read.value;
      return read;
    };
  };

  const run = (invoke: () => unknown): Reply<unknown> => {
    try {
      return { ok: true, value: invoke() };
    } catch (thrown: unknown) {
      return fromThrown(thrown, "calculation error");
    }
  };

  const pathing = async <T>(
    ask: (engine: WasmCalculator) => unknown,
    schema: z.ZodType<T>,
    what: string,
  ): Promise<Reply<T>> => {
    const reply = await loaded();
    if (!reply.ok) return reply;
    let raw: unknown;
    try {
      raw = ask(reply.value.engine);
    } catch (thrown: unknown) {
      return fromThrown(thrown, `${what} error`);
    }
    const parsed = schema.safeParse(raw);
    return parsed.success ? { ok: true, value: parsed.data } : violation(what, parsed.error);
  };

  const edit = (engine: WasmCalculator, xml: string, change: TreeEdit): unknown => {
    switch (change.kind) {
      case "alloc":
        return engine.allocPath(xml, change.node);
      case "dealloc":
        return engine.deallocPath(xml, change.node);
      case "setVariant":
        return engine.setVariant(xml, change.node, change.effect);
    }
  };

  const adapt = (raw: RawCalculation, started: number): Reply<CalcResult> => {
    try {
      return { ok: true, value: toCalcResult(raw, Math.max(0, deps.now() - started)) };
    } catch (err: unknown) {
      if (err instanceof z.ZodError) return violation("calculation output", err);
      throw err;
    }
  };

  const calculateBuild = (engine: WasmCalculator, build: BuildText): Reply<unknown> => {
    const text = build.text.trim();
    return run(() =>
      build.format === "code" ? engine.calculateCode(text) : engine.calculateXml(text),
    );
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
    classes: cached("classes", (text) => parseClasses(JSON.parse(text))),
    configOptions: cached("config_options", parseConfigOptions),
    async calculate(build: BuildText): Promise<Reply<CalcResult>> {
      const reply = await loaded();
      if (!reply.ok) return reply;
      const started = deps.now();
      const ran = calculateBuild(reply.value.engine, build);
      if (!ran.ok) return ran;
      const raw = RawCalculationSchema.safeParse(ran.value);
      if (!raw.success) return violation("calculation", raw.error);
      return adapt(raw.data, started);
    },
    async diff(base: string, candidate: string): Promise<Reply<Comparison>> {
      const reply = await loaded();
      if (!reply.ok) return reply;
      const { engine } = reply.value;
      const started = deps.now();
      const ran = run(() => engine.diffXml(base, candidate));
      if (!ran.ok) return ran;
      const raw = RawComparisonSchema.safeParse(ran.value);
      if (!raw.success) return violation("comparison", raw.error);
      const { deltas, ...calculation } = raw.data;
      const result = adapt(calculation, started);
      return result.ok ? { ok: true, value: { deltas, result: result.value } } : result;
    },
    async tree(): Promise<Reply<unknown>> {
      const reply = await loaded();
      if (!reply.ok) return reply;
      try {
        return { ok: true, value: reply.value.engine.tree() };
      } catch (thrown: unknown) {
        return fromThrown(thrown, "tree error");
      }
    },
    editTree: (xml, change): Promise<Reply<TreeOps>> =>
      pathing((engine) => edit(engine, xml, change), TreeOpsSchema, "tree edit"),
    treePath: (xml, node): Promise<Reply<TreePath>> =>
      pathing((engine) => engine.path(xml, node), TreePathSchema, "tree path"),
    editXml: (xml, edits): Promise<Reply<TreeXml>> =>
      pathing((engine) => engine.editXml(xml, [...edits]), TreeXmlSchema, "tree xml"),
    treeVariant: (xml, node): Promise<Reply<TreeVariant>> =>
      pathing((engine) => engine.variant(xml, node), TreeVariantSchema, "tree variant"),
    treeSpec: (xml): Promise<Reply<TreeSpec>> =>
      pathing((engine) => engine.spec(xml), TreeSpecSchema, "tree spec"),
    async explain(build: BuildText, stat: NumericOutputKey): Promise<Reply<Breakdown>> {
      const reply = await loaded();
      if (!reply.ok) return reply;
      const { engine } = reply.value;
      const text = build.text.trim();
      const ran = run(() =>
        build.format === "code" ? engine.explainCode(text, stat) : engine.explainXml(text, stat),
      );
      if (!ran.ok) return ran;
      const breakdown = BreakdownSchema.safeParse(ran.value);
      return breakdown.success
        ? { ok: true, value: breakdown.data }
        : violation("breakdown", breakdown.error);
    },
  };
}
