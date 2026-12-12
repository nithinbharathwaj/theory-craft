import { describe, expect, it } from "vitest";

import type { BuildText, Reply } from "../contract.ts";
import { type DataFiles, type WasmCalculator, createWasmEngine } from "./wasmEngine.ts";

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

class FakeCalculator implements WasmCalculator {
  readonly pobCommit = MANIFEST.pob_commit;
  readonly treeVersion = "0_5";
  readonly calls: string[] = [];
  answer: () => unknown = () => RAW_CALCULATION;

  calculateXml(xml: string): unknown {
    this.calls.push(`xml:${xml}`);
    return this.answer();
  }

  calculateCode(code: string): unknown {
    this.calls.push(`code:${code}`);
    return this.answer();
  }
}

interface Setup {
  readonly files?: Readonly<Record<string, unknown>>;
  readonly failing?: Set<string>;
  readonly instantiate?: (manifest: Uint8Array, files: DataFiles) => Promise<WasmCalculator>;
}

function setup({ files, failing = new Set(), instantiate }: Setup = {}) {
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
    fetchBytes: (url, cache) => {
      requested.push(`${cache} ${url.pathname}`);
      const path = url.pathname.replace(`/data/${DATA_DIR}/`, "");
      const body = served[path];
      if (failing.has(path) || body === undefined) {
        return Promise.reject(new Error(`${url.href} answered 404`));
      }
      return Promise.resolve(bytes(body));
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

describe("createWasmEngine", () => {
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
      const { impl, instances } = setup({ failing });

      await expect(impl.load()).resolves.toEqual({
        ok: false,
        error: { source: "data", error: { kind: "Fetch", path } },
      });
      expect(instances).toHaveLength(0);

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
      instantiate: (_, files) => {
        given = files;
        return Promise.resolve().then(() => throwPayload(thrown));
      },
    });

    await expect(impl.load()).resolves.toEqual({ ok: false, error: thrown });
    expect(given?.size).toBe(0);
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
});
