import { afterEach, describe, expect, it, vi } from "vitest";

import { DEFAULT_LOAD_TIMEOUT_MS } from "../client.ts";
import type { BuildText, Reply } from "../contract.ts";
import {
  type DataFiles,
  LOAD_FETCH_BUDGET_MS,
  type WasmCalculator,
  createWasmEngine,
} from "./wasmEngine.ts";

const DATA_DIR = "pob-0ed218c5";
const MANIFEST = {
  pob_commit: "0ed218c5477844352ee8b1465ae895a64245a6e1",
  files: [
    { name: "classes", path: "classes.ed5ac66f6d7774cf.json" },
    { name: "oracle_parse", path: "oracle/parse.be9a3af43bc6f712.jsonl" },
  ],
};
const CLASSES = {
  classes: {
    "#1": {
      integerId: 1,
      name: "Witch",
      base_str: 7,
      base_dex: 7,
      base_int: 15,
      startNodeId: 54447,
      ascendancies: {
        "#0": { name: "None" },
        "#1": { name: "Infernalist", internalId: "Witch1", startNodeId: 32699 },
      },
    },
  },
};
const RAW_TREE = { version: 2, nodes: [], groups: [], edges: [] };
const RAW_CALCULATION = {
  output: { Life: 65, Str: 7, ChaosInoculation: false, Unlisted: 3, EmptyTable: { $t: "empty" } },
  diagnostics: [
    {
      kind: "ModLine",
      origin: { kind: "Custom", block: 0 },
      line: "This line is not a modifier",
      problem: "NotInSource",
      invocation: "setup",
    },
  ],
};
const RAW_BREAKDOWN = [
  { term: "Value", kind: "Base", value: 200, source: "Custom:A", sourceName: null, tags: [] },
  {
    term: "Maximum",
    kind: "More",
    value: 100,
    source: "Tree:7",
    sourceName: "Heart of the Warrior",
    tags: ["Multiplier"],
  },
];
const BUILD_ERROR = { source: "build", error: { kind: "Corrupt" } } as const;

function throwPayload(payload: object): never {
  // eslint-disable-next-line @typescript-eslint/only-throw-error -- tc-wasm throws plain payload objects, never Errors (design note 0005 §3)
  throw payload;
}

function violation(reply: Reply<unknown>): string | undefined {
  return !reply.ok && "violation" in reply ? reply.violation : undefined;
}

function bytes(value: unknown): Uint8Array {
  return new TextEncoder().encode(typeof value === "string" ? value : JSON.stringify(value));
}

async function sha256(value: unknown): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new Uint8Array(bytes(value)));
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

const MANIFEST_SHA256 = await sha256(MANIFEST);
const DIGEST_ERROR = {
  source: "data",
  error: { kind: "Digest", message: "classes.ed5ac66f6d7774cf.json: sha256 mismatch" },
} as const;

class FakeCalculator implements WasmCalculator {
  readonly pobCommit = MANIFEST.pob_commit;
  readonly treeVersion = "0_5";
  readonly calls: string[] = [];
  answer: () => unknown = () => RAW_CALCULATION;
  treeAnswer: () => unknown = () => RAW_TREE;
  explanation: () => unknown = () => RAW_BREAKDOWN;
  items: () => unknown = () => [{ kind: "Unreadable", reason: "NoBase" }];

  calculateXml(xml: string): unknown {
    this.calls.push(`xml:${xml}`);
    return this.answer();
  }

  calculateCode(code: string): unknown {
    this.calls.push(`code:${code}`);
    return this.answer();
  }

  tree(): unknown {
    return this.treeAnswer();
  }

  explainXml(xml: string, stat: string): unknown {
    this.calls.push(`explain xml:${xml}:${stat}`);
    return this.explanation();
  }

  explainCode(code: string, stat: string): unknown {
    this.calls.push(`explain code:${code}:${stat}`);
    return this.explanation();
  }

  readItems(texts: string[]): unknown {
    this.calls.push(`items:${texts.join("|")}`);
    return this.items();
  }
}

interface Setup {
  readonly files?: Readonly<Record<string, unknown>>;
  readonly cached?: Readonly<Record<string, unknown>>;
  readonly manifestSha256?: string;
  readonly failing?: Set<string>;
  readonly hanging?: ReadonlySet<string>;
  readonly latencyMs?: number;
  readonly instantiate?: (manifest: Uint8Array, files: DataFiles) => Promise<WasmCalculator>;
}

function setup({
  files,
  cached = {},
  manifestSha256 = MANIFEST_SHA256,
  failing = new Set(),
  hanging = new Set(),
  latencyMs = 0,
  instantiate,
}: Setup = {}) {
  const served: Readonly<Record<string, unknown>> = files ?? {
    "manifest.json": MANIFEST,
    "classes.ed5ac66f6d7774cf.json": CLASSES,
    "oracle/parse.be9a3af43bc6f712.jsonl": "{}\n",
  };
  const requested: string[] = [];
  const instances: { manifest: string; files: string[] }[] = [];
  const calculator = new FakeCalculator();
  let clock = 0;
  const impl = createWasmEngine({
    dataDir: DATA_DIR,
    manifestSha256,
    fetchBytes: (url, cache, signal) => {
      requested.push(`${cache} ${url.pathname}`);
      const path = url.pathname.replace(`/data/${DATA_DIR}/`, "");
      const body = cache !== "reload" && path in cached ? cached[path] : served[path];
      const answer = (): Promise<Uint8Array> =>
        failing.has(path) || body === undefined || body === null
          ? Promise.reject(new Error(`${url.href} answered 404`))
          : Promise.resolve(bytes(body));
      if (!hanging.has(path) && latencyMs === 0) return answer();
      return new Promise((resolve, reject) => {
        const abort = () => {
          reject(new DOMException("aborted", "TimeoutError"));
        };
        signal.addEventListener("abort", abort, { once: true });
        if (hanging.has(path)) return;
        setTimeout(() => {
          signal.removeEventListener("abort", abort);
          answer().then(resolve, reject);
        }, latencyMs);
      });
    },
    instantiate:
      instantiate ??
      ((manifest, given) => {
        instances.push({ manifest: new TextDecoder().decode(manifest), files: [...given.keys()] });
        return Promise.resolve(calculator);
      }),
    now: () => (clock += 4),
  });
  return { impl, requested, instances, calculator };
}

function settledReply(pending: Promise<Reply<unknown>>): () => Reply<unknown> | undefined {
  let reply: Reply<unknown> | undefined;
  void pending.then((value) => {
    reply = value;
  });
  return () => reply;
}

describe("createWasmEngine", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("load revalidates the manifest, reads every listed file from the HTTP cache, from the base path, once", async () => {
    const { impl, requested, instances } = setup();

    await expect(impl.load()).resolves.toEqual({
      ok: true,
      value: { kind: "wasm", pobCommit: MANIFEST.pob_commit, treeVersion: "0_5" },
    });
    await impl.load();

    expect(requested).toEqual([
      `no-cache /data/${DATA_DIR}/manifest.json`,
      `force-cache /data/${DATA_DIR}/classes.ed5ac66f6d7774cf.json`,
      `force-cache /data/${DATA_DIR}/oracle/parse.be9a3af43bc6f712.jsonl`,
    ]);
    expect(instances).toEqual([
      {
        manifest: JSON.stringify(MANIFEST),
        files: ["classes.ed5ac66f6d7774cf.json", "oracle/parse.be9a3af43bc6f712.jsonl"],
      },
    ]);
  });

  it.each(["manifest.json", "oracle/parse.be9a3af43bc6f712.jsonl"])(
    "load reports a failed download of %s as a data error and retries on the next load",
    async (path) => {
      const failing = new Set([path]);
      const { impl, requested, instances } = setup({ failing });

      await expect(impl.load()).resolves.toEqual({
        ok: false,
        error: { source: "data", error: { kind: "Fetch", path } },
      });
      expect(instances).toHaveLength(0);
      expect(requested.filter((r) => r.endsWith(`/${path}`)).length).toBe(
        path === "manifest.json" ? 1 : 2,
      );

      failing.delete(path);
      await expect(impl.load()).resolves.toMatchObject({ ok: true });
      expect(instances).toHaveLength(1);
    },
  );

  it("load hands an unreadable manifest to the engine with no files and returns its data error", async () => {
    const thrown = { source: "data", error: { kind: "ManifestSyntax", message: "line 1" } };
    let given: DataFiles | undefined;
    const { impl } = setup({
      files: { "manifest.json": "not json" },
      manifestSha256: await sha256("not json"),
      instantiate: (_, files) => {
        given = files;
        return Promise.resolve().then(() => throwPayload(thrown));
      },
    });

    await expect(impl.load()).resolves.toEqual({ ok: false, error: thrown });
    expect(given?.size).toBe(0);
  });

  it("load rereads a listed file that failed from the HTTP cache with a reload", async () => {
    const parse = `/data/${DATA_DIR}/oracle/parse.be9a3af43bc6f712.jsonl`;
    const { impl, requested } = setup({
      cached: { "oracle/parse.be9a3af43bc6f712.jsonl": null },
    });

    await expect(impl.load()).resolves.toMatchObject({ ok: true });
    expect(requested.filter((r) => r.endsWith(parse))).toEqual([
      `force-cache ${parse}`,
      `reload ${parse}`,
    ]);
  });

  it("load stops a download at the budget without a reload and reports a fetch error before the client's load timeout", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    vi.stubGlobal("crypto", {});
    const path = "oracle/parse.be9a3af43bc6f712.jsonl";
    const { impl, requested, instances } = setup({ hanging: new Set([path]) });

    const reply = settledReply(impl.load());
    await vi.advanceTimersByTimeAsync(LOAD_FETCH_BUDGET_MS - 1);
    expect(reply()).toBeUndefined();
    await vi.advanceTimersByTimeAsync(DEFAULT_LOAD_TIMEOUT_MS - LOAD_FETCH_BUDGET_MS);

    expect(reply()).toEqual({
      ok: false,
      error: { source: "data", error: { kind: "Fetch", path } },
    });
    expect(requested.filter((r) => r.endsWith(`/${path}`))).toEqual([
      `force-cache /data/${DATA_DIR}/${path}`,
    ]);
    expect(instances).toHaveLength(0);
  });

  it("load spends one download budget across its retries and reports a fetch error before the client's load timeout", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    vi.stubGlobal("crypto", {});
    const path = "oracle/parse.be9a3af43bc6f712.jsonl";
    const { impl, requested, instances } = setup({
      cached: { [path]: null },
      latencyMs: LOAD_FETCH_BUDGET_MS * 0.4,
    });

    const reply = settledReply(impl.load());
    await vi.advanceTimersByTimeAsync(DEFAULT_LOAD_TIMEOUT_MS - 1);

    expect(reply()).toEqual({
      ok: false,
      error: { source: "data", error: { kind: "Fetch", path } },
    });
    expect(requested).toEqual([
      `no-cache /data/${DATA_DIR}/manifest.json`,
      `force-cache /data/${DATA_DIR}/classes.ed5ac66f6d7774cf.json`,
      `force-cache /data/${DATA_DIR}/${path}`,
      `reload /data/${DATA_DIR}/${path}`,
    ]);
    expect(instances).toHaveLength(0);
  });

  it("load without WebCrypto skips the manifest hash check and loads the revalidated manifest", async () => {
    vi.stubGlobal("crypto", {});
    const { impl, requested, instances } = setup({ manifestSha256: "0".repeat(64) });

    await expect(impl.load()).resolves.toMatchObject({ ok: true });
    expect(requested[0]).toBe(`no-cache /data/${DATA_DIR}/manifest.json`);
    expect(requested.filter((r) => r.endsWith("/manifest.json"))).toHaveLength(1);
    expect(instances[0]?.manifest).toBe(JSON.stringify(MANIFEST));
  });

  it("load without WebCrypto still returns the engine's digest error", async () => {
    vi.stubGlobal("crypto", {});
    const { impl } = setup({
      instantiate: () => Promise.resolve().then(() => throwPayload(DIGEST_ERROR)),
    });

    await expect(impl.load()).resolves.toEqual({ ok: false, error: DIGEST_ERROR });
  });

  it("load refetches every listed file with a reload once when the engine reports a digest mismatch", async () => {
    const answers = [
      () => Promise.resolve().then(() => throwPayload(DIGEST_ERROR)),
      () => Promise.resolve(new FakeCalculator()),
    ];
    const { impl, requested } = setup({
      instantiate: () => answers.shift()?.() ?? Promise.reject(new Error("instantiated again")),
    });

    await expect(impl.load()).resolves.toMatchObject({ ok: true });
    expect(requested.slice(3)).toEqual([
      `reload /data/${DATA_DIR}/classes.ed5ac66f6d7774cf.json`,
      `reload /data/${DATA_DIR}/oracle/parse.be9a3af43bc6f712.jsonl`,
    ]);
  });

  it("load returns the digest error when the reloaded files still mismatch", async () => {
    let attempts = 0;
    const { impl } = setup({
      instantiate: () => {
        attempts += 1;
        return Promise.resolve().then(() => throwPayload(DIGEST_ERROR));
      },
    });

    await expect(impl.load()).resolves.toEqual({ ok: false, error: DIGEST_ERROR });
    expect(attempts).toBe(2);
  });

  it("load rereads a cached manifest that does not match the app with a reload", async () => {
    const { impl, requested, instances } = setup({
      cached: { "manifest.json": { ...MANIFEST, files: [] } },
    });

    await expect(impl.load()).resolves.toMatchObject({ ok: true });
    expect(requested.slice(0, 2)).toEqual([
      `no-cache /data/${DATA_DIR}/manifest.json`,
      `reload /data/${DATA_DIR}/manifest.json`,
    ]);
    expect(instances[0]?.manifest).toBe(JSON.stringify(MANIFEST));
  });

  it("load reports a digest error without instantiating when the manifest never matches the app", async () => {
    const { impl, instances } = setup({ manifestSha256: "0".repeat(64) });

    await expect(impl.load()).resolves.toEqual({
      ok: false,
      error: {
        source: "data",
        error: { kind: "Digest", message: "manifest.json does not match this version of the app" },
      },
    });
    expect(instances).toHaveLength(0);
  });

  it("load reports a thrown value outside the contract as a violation", async () => {
    const { impl } = setup({
      instantiate: () =>
        Promise.resolve().then(() => throwPayload({ source: "data", error: { kind: "Unheard" } })),
    });

    expect(violation(await impl.load())).toMatch(/^data load error: /);
  });

  it("load rejects when instantiating the module throws an Error, and the next load retries", async () => {
    const trap = new WebAssembly.RuntimeError("unreachable");
    let attempts = 0;
    const calculator = new FakeCalculator();
    const { impl } = setup({
      instantiate: () => {
        attempts += 1;
        return attempts === 1 ? Promise.reject(trap) : Promise.resolve(calculator);
      },
    });

    await expect(impl.load()).rejects.toBe(trap);
    await expect(impl.load()).resolves.toMatchObject({ ok: true });
    expect(attempts).toBe(2);
  });

  it("classes reads the class list from the data's classes file", async () => {
    const { impl } = setup();

    await expect(impl.classes()).resolves.toEqual({
      ok: true,
      value: [
        {
          id: 1,
          name: "Witch",
          base: { str: 7, dex: 7, int: 15 },
          startNode: 54447,
          ascendancies: [
            {
              index: 1,
              internalId: "Witch1",
              name: "Infernalist",
              startNode: 32699,
              replaces: null,
            },
          ],
        },
      ],
    });
  });

  it("classes reports a classes file outside its schema as a violation", async () => {
    const { impl } = setup({
      files: {
        "manifest.json": MANIFEST,
        "classes.ed5ac66f6d7774cf.json": { classes: { "#1": { name: "Witch" } } },
        "oracle/parse.be9a3af43bc6f712.jsonl": "{}\n",
      },
    });

    expect(violation(await impl.classes())).toMatch(/^classes: /);
  });

  it("tree hands on the engine's tree payload as it is", async () => {
    const { impl } = setup();

    await expect(impl.tree()).resolves.toEqual({ ok: true, value: RAW_TREE });
  });

  it("tree reports what the engine throws", async () => {
    const { impl, calculator } = setup();
    calculator.treeAnswer = () => throwPayload({ source: "calc", error: { kind: "Projection" } });

    await expect(impl.tree()).resolves.toEqual({
      ok: false,
      error: { source: "calc", error: { kind: "Projection" } },
    });
  });

  it("configOptions reads the option list from the data's config_options file", async () => {
    const path = "config_options.0123456789abcdef.jsonl";
    const manifest = { ...MANIFEST, files: [...MANIFEST.files, { name: "config_options", path }] };
    const { impl } = setup({
      files: {
        "manifest.json": manifest,
        "classes.ed5ac66f6d7774cf.json": CLASSES,
        "oracle/parse.be9a3af43bc6f712.jsonl": "{}\n",
        [path]: '{"col":2,"section":"Enemy Stats"}\n',
      },
      manifestSha256: await sha256(manifest),
    });

    await expect(impl.configOptions()).resolves.toEqual({
      ok: true,
      value: [{ title: "Enemy Stats", column: 2, entries: [] }],
    });
  });

  it("configOptions reports data without a config_options file as a violation", async () => {
    const { impl } = setup();

    expect(violation(await impl.configOptions())).toBe(
      "config_options: the manifest lists no config_options file",
    );
  });

  it.each<[BuildText, string]>([
    [{ format: "code", text: " eJyzCQ==\n" }, "code:eJyzCQ=="],
    [{ format: "xml", text: "\n<PathOfBuilding2/>  " }, "xml:<PathOfBuilding2/>"],
  ])("calculate sends trimmed %o to its entry point and adapts the result", async (build, call) => {
    const { impl, calculator } = setup();

    await expect(impl.calculate(build)).resolves.toEqual({
      ok: true,
      value: {
        output: { Life: 65, Str: 7, ChaosInoculation: false },
        diagnostics: [
          {
            code: "unparsed-mod",
            severity: "warning",
            message:
              "1 custom modifier isn't understood and was ignored: ‘This line is not a modifier’",
            source: "Config · Custom modifiers",
          },
        ],
        timings: { totalMs: 4 },
      },
    });
    expect(calculator.calls).toEqual([call]);
  });

  it("calculate returns the engine's thrown build error", async () => {
    const { impl, calculator } = setup();
    calculator.answer = () => throwPayload(BUILD_ERROR);

    await expect(impl.calculate({ format: "code", text: "x" })).resolves.toEqual({
      ok: false,
      error: BUILD_ERROR,
    });
  });

  it("calculate rejects when the engine traps, so the worker is replaced", async () => {
    const { impl, calculator } = setup();
    const trap = new WebAssembly.RuntimeError("unreachable");
    calculator.answer = () => {
      throw trap;
    };

    await expect(impl.calculate({ format: "code", text: "x" })).rejects.toBe(trap);
  });

  it.each<[string, unknown]>([
    ["an unknown top-level field", { ...RAW_CALCULATION, extra: 1 }],
    ["a stat of the wrong type", { output: { Life: true }, diagnostics: [] }],
  ])("calculate reports a result with %s as a violation", async (_, answer) => {
    const { impl, calculator } = setup();
    calculator.answer = () => answer;

    expect(violation(await impl.calculate({ format: "code", text: "x" }))).toMatch(/^calculation/);
  });

  it.each<[BuildText, string]>([
    [{ format: "code", text: " eJyzCQ==\n" }, "explain code:eJyzCQ==:Life"],
    [{ format: "xml", text: "\n<PathOfBuilding2/>  " }, "explain xml:<PathOfBuilding2/>:Life"],
  ])("explain sends trimmed %o and the stat to its entry point", async (build, call) => {
    const { impl, calculator } = setup();

    await expect(impl.explain(build, "Life")).resolves.toEqual({ ok: true, value: RAW_BREAKDOWN });
    expect(calculator.calls).toEqual([call]);
  });

  it("explain passes on a stat the engine cannot explain as null", async () => {
    const { impl, calculator } = setup();
    calculator.explanation = () => null;

    await expect(impl.explain({ format: "code", text: "x" }, "Armour")).resolves.toEqual({
      ok: true,
      value: null,
    });
  });

  it("explain returns the engine's thrown build error", async () => {
    const { impl, calculator } = setup();
    calculator.explanation = () => throwPayload(BUILD_ERROR);

    await expect(impl.explain({ format: "code", text: "x" }, "Life")).resolves.toEqual({
      ok: false,
      error: BUILD_ERROR,
    });
  });

  it("explain reports a contribution of an unknown kind as a violation", async () => {
    const { impl, calculator } = setup();
    calculator.explanation = () => [
      { term: "Value", kind: "Flag", value: 1, source: null, sourceName: null, tags: [] },
    ];

    expect(violation(await impl.explain({ format: "code", text: "x" }, "Life"))).toMatch(
      /^breakdown: /,
    );
  });
  it("readItems sends the texts to its entry point and returns each read", async () => {
    const { impl, calculator } = setup();

    await expect(impl.readItems(["a", "b"])).resolves.toEqual({
      ok: true,
      value: [{ kind: "Unreadable", reason: "NoBase" }],
    });
    expect(calculator.calls).toEqual(["items:a|b"]);
  });

  it("readItems reports an item of an unknown shape as a violation", async () => {
    const { impl, calculator } = setup();
    calculator.items = () => [{ kind: "Unreadable", reason: "Lost" }];

    expect(violation(await impl.readItems(["a"]))).toMatch(/^items: /);
  });
});
