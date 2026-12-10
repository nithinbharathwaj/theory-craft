// @vitest-environment node

import { createHash } from "node:crypto";
import { mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { type FetchBytes, type LockedFile, fetchLocked, parseLockedFiles } from "./fetch-locked.ts";

const BYTES = new TextEncoder().encode("pinned bytes");
const HASH = createHash("sha256").update(BYTES).digest("hex");
const FILE: LockedFile = {
  path: "sub/file.bin",
  url: "https://example.test/file.bin",
  sha256: HASH,
};

let dir: string;

beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), "fetch-locked-"));
});

afterEach(async () => {
  await rm(dir, { recursive: true, force: true });
});

function recordingFetch(answer: Uint8Array): { urls: string[]; fetch: FetchBytes } {
  const urls: string[] = [];
  return {
    urls,
    fetch: (url) => {
      urls.push(url);
      return Promise.resolve(answer);
    },
  };
}

const dirUrl = () => pathToFileURL(`${dir}/`);

describe("parseLockedFiles", () => {
  it("reads every locked file", () => {
    expect(parseLockedFiles({ files: [FILE] }, "x.lock.json")).toEqual([FILE]);
  });

  it.each([
    ["a path that climbs out of the target", { ...FILE, path: "../file.bin" }, "path escapes"],
    ["an absolute path", { ...FILE, path: "/etc/file.bin" }, "path escapes"],
    ["a percent-encoded climb", { ...FILE, path: "%2e%2e/file.bin" }, "path escapes"],
    ["a file URL", { ...FILE, path: "file:///etc/file.bin" }, "path escapes"],
    ["a dot segment", { ...FILE, path: "sub/./file.bin" }, "path escapes"],
    ["a backslash climb", { ...FILE, path: "..\\file.bin" }, "path escapes"],
    ["a hash that is not sha256 hex", { ...FILE, sha256: "abc" }, "64 hex digits"],
    ["a missing url", { path: FILE.path, sha256: FILE.sha256 }, "needs path, url and sha256"],
  ])("rejects %s", (_name, entry, message) => {
    expect(() => parseLockedFiles({ files: [entry] }, "x.lock.json")).toThrow(message);
  });
});

describe("fetchLocked", () => {
  it("writes a downloaded file whose hash matches the lock", async () => {
    const { urls, fetch } = recordingFetch(BYTES);

    await fetchLocked([FILE], dirUrl(), { timeoutMs: 1, fetch });

    expect(urls).toEqual([FILE.url]);
    expect(await readFile(join(dir, FILE.path))).toEqual(Buffer.from(BYTES));
  });

  it("skips the download when the cached file already has the pinned hash", async () => {
    await fetchLocked([FILE], dirUrl(), { timeoutMs: 1, fetch: recordingFetch(BYTES).fetch });
    const { urls, fetch } = recordingFetch(BYTES);

    await fetchLocked([FILE], dirUrl(), { timeoutMs: 1, fetch });

    expect(urls).toEqual([]);
  });

  it("refuses bytes whose hash is not the pinned one and writes nothing", async () => {
    const { fetch } = recordingFetch(new TextEncoder().encode("tampered"));

    await expect(fetchLocked([FILE], dirUrl(), { timeoutMs: 1, fetch })).rejects.toThrow(
      "is not the pinned one",
    );
    await expect(readFile(join(dir, FILE.path))).rejects.toThrow("ENOENT");
  });

  it("refuses a path that resolves outside the target", async () => {
    const { urls, fetch } = recordingFetch(BYTES);

    await expect(
      fetchLocked([{ ...FILE, path: "../outside.bin" }], dirUrl(), { timeoutMs: 1, fetch }),
    ).rejects.toThrow("escapes");
    expect(urls).toEqual([]);
  });

  it("leaves only the final file in the folder after writing", async () => {
    await fetchLocked([FILE], dirUrl(), { timeoutMs: 1, fetch: recordingFetch(BYTES).fetch });

    expect(await readdir(join(dir, "sub"))).toEqual(["file.bin"]);
  });

  it("downloads again over a cached file with the wrong hash", async () => {
    await fetchLocked([FILE], dirUrl(), { timeoutMs: 1, fetch: recordingFetch(BYTES).fetch });
    await writeFile(join(dir, FILE.path), "stale");
    const { urls, fetch } = recordingFetch(BYTES);

    await fetchLocked([FILE], dirUrl(), { timeoutMs: 1, fetch });

    expect(urls).toEqual([FILE.url]);
    expect(await readFile(join(dir, FILE.path))).toEqual(Buffer.from(BYTES));
  });
});
