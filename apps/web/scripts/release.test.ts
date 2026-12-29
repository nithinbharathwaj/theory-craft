// @vitest-environment node

import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { ZodError } from "zod";

import type { FetchBytes } from "./fetch-locked.ts";
import {
  type Release,
  ReleaseConflictError,
  ReleaseSchema,
  fetchPreviousRelease,
  filesToCarry,
  sha256,
  versionedFiles,
  writeRelease,
} from "./release.ts";

const SITE = new URL("https://example.test/theory-craft/");
const OLD = "1".repeat(40);
const NEW = "2".repeat(40);
const OLDER = "3".repeat(40);
const bytes = (text: string) => new TextEncoder().encode(text);
const hash = (text: string) => sha256(bytes(text));

let dist: string;

beforeEach(async () => {
  dist = await mkdtemp(join(tmpdir(), "release-"));
});

afterEach(async () => {
  await rm(dist, { recursive: true, force: true });
});

async function put(files: Readonly<Record<string, string>>): Promise<void> {
  for (const [path, body] of Object.entries(files)) {
    await mkdir(dirname(join(dist, path)), { recursive: true });
    await writeFile(join(dist, path), body);
  }
}

const distUrl = () => pathToFileURL(`${dist}/`);

function answer(status: number, body: unknown = null): () => Promise<Response> {
  return () => Promise.resolve(Response.json(body, { status }));
}

function release(commit: string, files: Readonly<Record<string, string>>): Release {
  const hashed = Object.fromEntries(Object.entries(files).map(([p, body]) => [p, hash(body)]));
  return { schema: "release.v1", commit, files: hashed, previous: null };
}

function servedFrom(files: Readonly<Record<string, string>>): FetchBytes {
  return (url) => {
    const body = files[url.slice(SITE.href.length)];
    return body === undefined
      ? Promise.reject(new Error(`${url} answered 404`))
      : Promise.resolve(bytes(body));
  };
}

describe("versionedFiles", () => {
  it("hashes every file under assets/ and data/ and nothing else", async () => {
    await put({
      "index.html": "shell",
      "art/pob-1/manifest.json": "art",
      "assets/index-a.js": "js",
      "data/pob-1-abc/manifest.json": "data",
    });

    expect(versionedFiles(distUrl())).toEqual({
      "assets/index-a.js": hash("js"),
      "data/pob-1-abc/manifest.json": hash("data"),
    });
  });
});

describe("filesToCarry", () => {
  it("carries only the previous release's paths this one does not have", () => {
    const previous = release(OLD, { "assets/old-a.js": "old", "assets/same-b.js": "same" });

    expect(filesToCarry({ "assets/same-b.js": hash("same") }, previous, SITE)).toEqual([
      {
        path: "assets/old-a.js",
        url: "https://example.test/theory-craft/assets/old-a.js",
        sha256: hash("old"),
      },
    ]);
  });

  it("throws a ReleaseConflictError for a path whose content changed", () => {
    const previous = release(OLD, { "data/pob-1-abc/manifest.json": "old" });

    expect(() =>
      filesToCarry({ "data/pob-1-abc/manifest.json": hash("new") }, previous, SITE),
    ).toThrow(ReleaseConflictError);
  });
});

describe("fetchPreviousRelease", () => {
  it("returns null when the site has no release index", async () => {
    await expect(fetchPreviousRelease(SITE, answer(404))).resolves.toBeNull();
  });

  it("throws when the site answers another error", async () => {
    await expect(fetchPreviousRelease(SITE, answer(503))).rejects.toThrow(
      "https://example.test/theory-craft/release.json answered 503",
    );
  });

  it.each([
    ["a path outside the versioned directories", { "index.html": hash("x") }],
    ["a path that climbs out of its directory", { "data/../index.html": hash("x") }],
    ["a hash that is not a sha256", { "assets/a.js": "abc" }],
  ])("rejects an index with %s", async (_name, files) => {
    const body = { schema: "release.v1", commit: OLD, files, previous: null };

    await expect(fetchPreviousRelease(SITE, answer(200, body))).rejects.toThrow(ZodError);
  });
});

describe("writeRelease", () => {
  it("carries the live release's files and indexes its own with the live one as previous", async () => {
    await put({ "assets/new-a.js": "new" });
    const live = { ...release(OLD, { "assets/old-a.js": "old" }), previous: release(OLDER, {}) };

    const written = await writeRelease({
      dist: distUrl(),
      site: SITE,
      commit: NEW,
      fetchIndex: answer(200, live),
      fetchFile: servedFrom({ "assets/old-a.js": "old" }),
    });

    expect(await readFile(join(dist, "assets/old-a.js"), "utf8")).toBe("old");
    expect(written).toEqual({
      schema: "release.v1",
      commit: NEW,
      files: { "assets/new-a.js": hash("new") },
      previous: { commit: OLD, files: { "assets/old-a.js": hash("old") } },
    });
    expect(
      ReleaseSchema.parse(JSON.parse(await readFile(join(dist, "release.json"), "utf8"))),
    ).toEqual(written);
  });

  it("keeps the live release's previous one when it redeploys the live commit", async () => {
    await put({ "assets/a.js": "a" });
    const live = {
      ...release(NEW, { "assets/a.js": "a" }),
      previous: release(OLD, { "assets/old-a.js": "old" }),
    };

    const written = await writeRelease({
      dist: distUrl(),
      site: SITE,
      commit: NEW,
      fetchIndex: answer(200, live),
      fetchFile: servedFrom({ "assets/old-a.js": "old" }),
    });

    expect(written.previous?.commit).toBe(OLD);
    expect(await readFile(join(dist, "assets/old-a.js"), "utf8")).toBe("old");
  });

  it("indexes no previous release on the first deploy", async () => {
    await put({ "assets/a.js": "a" });

    const written = await writeRelease({
      dist: distUrl(),
      site: SITE,
      commit: NEW,
      fetchIndex: answer(404),
    });

    expect(written.previous).toBeNull();
  });

  it.each([
    [
      "a carried file the live site does not serve",
      answer(200, release(OLD, { "assets/old-a.js": "old" })),
      servedFrom({}),
      "answered 404",
    ],
    [
      "a carried file with other bytes than the live index lists",
      answer(200, release(OLD, { "assets/old-a.js": "old" })),
      servedFrom({ "assets/old-a.js": "tampered" }),
      "is not the pinned one",
    ],
    [
      "a live index that is not JSON",
      () => Promise.resolve(new Response("<html></html>", { status: 200 })),
      servedFrom({}),
      SyntaxError,
    ],
    [
      "a path whose content changed since the live release",
      answer(200, release(OLD, { "assets/a.js": "old" })),
      servedFrom({}),
      ReleaseConflictError,
    ],
  ] as const)(
    "rejects %s and writes no release index",
    async (_name, fetchIndex, fetchFile, error) => {
      await put({ "assets/a.js": "new" });

      await expect(
        writeRelease({ dist: distUrl(), site: SITE, commit: NEW, fetchIndex, fetchFile }),
      ).rejects.toThrow(error);
      await expect(readFile(join(dist, "release.json"))).rejects.toThrow("ENOENT");
    },
  );
});
