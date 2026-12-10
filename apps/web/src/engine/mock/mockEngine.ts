import { z } from "zod";

import { dataUrl } from "../dataUrl.ts";
import {
  type BuildText,
  type CalcResult,
  type ClassInfo,
  ClassListSchema,
  DiagnosticSchema,
  type EngineImpl,
  type EngineInfo,
  type ErrorPayload,
  OutputSchema,
  type Reply,
} from "../contract.ts";

export const MOCK_DATA_PATH = "mock/fixtures.json";
export const MOCK_CLASSES_PATH = "mock/classes.json";
export const MAX_CODE_BYTES = 2 * 1024 * 1024;
export const MAX_XML_BYTES = 16 * 1024 * 1024;

const CODE = /^[A-Za-z0-9+/_-]+=*$/;
const BUILD_XML = /^(<\?xml[^>]*\?>\s*)?<PathOfBuilding2[\s/>]/;
const FETCH_TIMEOUT_MS = 30_000;

export const MockDataSchema = z.object({
  pobCommit: z.string(),
  treeVersion: z.string(),
  builds: z.array(
    z.object({
      hashes: z.array(z.string()),
      output: OutputSchema,
      diagnostics: z.array(DiagnosticSchema),
    }),
  ),
});

type MockData = z.infer<typeof MockDataSchema>;

export interface MockEngineDeps {
  readonly fetchJson: (url: URL) => Promise<unknown>;
  readonly now: () => number;
}

async function fetchJson(url: URL): Promise<unknown> {
  const response = await fetch(url, { signal: AbortSignal.timeout(FETCH_TIMEOUT_MS) });
  if (!response.ok) throw new Error(`mock data ${url.href} answered ${String(response.status)}`);
  const body: unknown = await response.json();
  return body;
}

const defaultDeps: MockEngineDeps = { fetchJson, now: () => performance.now() };

export async function sha256Hex(text: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

function rejectInput(build: BuildText): ErrorPayload | undefined {
  const text = build.text.trim();
  const bytes = new TextEncoder().encode(text).length;
  if (build.format === "code") {
    if (bytes > MAX_CODE_BYTES) {
      return { source: "build", error: { kind: "CodeTooLarge", len: bytes, max: MAX_CODE_BYTES } };
    }
    return CODE.test(text) ? undefined : { source: "build", error: { kind: "Corrupt" } };
  }
  if (bytes > MAX_XML_BYTES) {
    return { source: "build", error: { kind: "XmlTooLarge", max: MAX_XML_BYTES } };
  }
  return BUILD_XML.test(text) ? undefined : { source: "build", error: { kind: "NotABuild" } };
}

export function createMockEngine(deps: MockEngineDeps = defaultDeps): EngineImpl {
  let data: MockData | undefined;
  let classes: readonly ClassInfo[] | undefined;

  const info = (loaded: MockData): EngineInfo => ({
    kind: "mock",
    pobCommit: loaded.pobCommit,
    treeVersion: loaded.treeVersion,
  });

  const load = async (): Promise<MockData> => {
    data ??= MockDataSchema.parse(await deps.fetchJson(dataUrl(MOCK_DATA_PATH)));
    return data;
  };

  return {
    async load(): Promise<Reply<EngineInfo>> {
      return { ok: true, value: info(await load()) };
    },
    async classes(): Promise<Reply<readonly ClassInfo[]>> {
      classes ??= ClassListSchema.parse(await deps.fetchJson(dataUrl(MOCK_CLASSES_PATH)));
      return { ok: true, value: classes };
    },
    async calculate(build: BuildText): Promise<Reply<CalcResult>> {
      const started = deps.now();
      const rejected = rejectInput(build);
      if (rejected !== undefined) return { ok: false, error: rejected };
      const hash = await sha256Hex(build.text.trim());
      const match = (await load()).builds.find((b) => b.hashes.includes(hash));
      if (match === undefined) {
        const feature = "content the mock engine has no canned result for";
        return { ok: false, error: { source: "build", error: { kind: "Unsupported", feature } } };
      }
      const totalMs = Math.max(0, deps.now() - started);
      return {
        ok: true,
        value: { output: match.output, diagnostics: match.diagnostics, timings: { totalMs } },
      };
    },
  };
}
