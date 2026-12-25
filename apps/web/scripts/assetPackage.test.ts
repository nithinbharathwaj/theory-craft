// @vitest-environment node

import { mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { zstdCompressSync } from "node:zlib";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { builtAssetsDirectory, parseAssetLock } from "./assetLock.ts";
import { installPackage, unpackPackage } from "./assetPackage.ts";

const COMMIT = "868135ae474ee4014a32e3bd6a4a1d7a6e1ad4e9";
const SHA256 = `e84bf9948060${"0".repeat(52)}`;
const DIR = "pob-868135ae-e84bf9948060";
const ARCHIVE = {
  path: `theory-craft-assets-${DIR}.tar.zst`,
  url: "https://example.test/a.tar.zst",
  sha256: SHA256,
};

/** A ustar header for `path` of `size` bytes and `kind`, as `cargo xtask assets` writes it. */
function header(path: string, size: number, kind: string): Uint8Array {
  const block = new Uint8Array(512);
  const put = (offset: number, text: string) => {
    block.set(new TextEncoder().encode(text), offset);
  };
  put(0, path);
  put(124, `${size.toString(8).padStart(11, "0")}\0`);
  put(148, "        ");
  put(156, kind);
  put(257, "ustar\0");
  const sum = block.reduce((total, byte) => total + byte, 0);
  put(148, `${sum.toString(8).padStart(6, "0")}\0 `);
  return block;
}

function tar(entries: readonly (readonly [string, string, string])[]): Uint8Array {
  const parts: Uint8Array[] = [];
  for (const [path, kind, body] of entries) {
    const bytes = new TextEncoder().encode(body);
    parts.push(
      header(path, bytes.length, kind),
      bytes,
      new Uint8Array((512 - (bytes.length % 512)) % 512),
    );
  }
  parts.push(new Uint8Array(1024));
  return new Uint8Array(zstdCompressSync(Buffer.concat(parts)));
}

describe("unpackPackage", () => {
  it("returns the plain files of the package", () => {
    const zst = tar([
      ["assets-manifest.json", "0", "{}"],
      ["a.0123456789abcdef.webp", "0", "x".repeat(600)],
    ]);
    const files = unpackPackage(zst);
    expect([...files.keys()]).toEqual(["assets-manifest.json", "a.0123456789abcdef.webp"]);
    expect(files.get("a.0123456789abcdef.webp")?.length).toBe(600);
  });

  it.each([
    ["a directory", `${DIR}/`, "5"],
    ["a path that escapes", "../x.webp", "0"],
    ["a nested path", "sub/x.webp", "0"],
    ["an absolute path", "/x.webp", "0"],
    ["a hidden file", ".x", "0"],
    ["a link", "x.webp", "2"],
  ])("rejects %s", (_, path, kind) => {
    expect(() => unpackPackage(tar([[path, kind, "x"]]))).toThrow("is not allowed");
  });

  it("rejects a bad checksum and a missing end marker", () => {
    const entry = header("x", 0, "0");
    entry[0] = 0x41;
    expect(() => unpackPackage(new Uint8Array(zstdCompressSync(entry)))).toThrow("checksum");
    const open = header("x", 0, "0");
    expect(() => unpackPackage(new Uint8Array(zstdCompressSync(open)))).toThrow("end marker");
  });
});

describe("parseAssetLock", () => {
  const lock = (archive: object, commit = COMMIT) => ({ pob: { commit }, files: [archive] });

  it("names the directory by the pin and the archive's sha256", () => {
    expect(parseAssetLock(lock(ARCHIVE))).toEqual({ directory: DIR, archive: ARCHIVE });
  });

  it("rejects an archive of another pin, a bad commit and a second file", () => {
    expect(() => parseAssetLock(lock({ ...ARCHIVE, path: "other.tar.zst" }))).toThrow(
      "is not the one",
    );
    const otherBytes = { ...ARCHIVE, sha256: "f".repeat(64) };
    expect(() => parseAssetLock(lock(otherBytes))).toThrow("is not the one");
    expect(() => parseAssetLock(lock(ARCHIVE, "868135ae"))).toThrow("not a commit id");
    expect(() => parseAssetLock({ pob: { commit: COMMIT }, files: [ARCHIVE, ARCHIVE] })).toThrow(
      "exactly one",
    );
  });

  it("accepts the committed lock", async () => {
    const committed: unknown = JSON.parse(
      await readFile(new URL("../assets.lock.json", import.meta.url), "utf8"),
    );
    expect(parseAssetLock(committed).directory).toMatch(/^pob-[0-9a-f]{8}-[0-9a-f]{12}$/);
  });
});

describe("installPackage", () => {
  let dir: string;
  beforeEach(async () => {
    dir = await mkdtemp(join(tmpdir(), "assets-"));
  });
  afterEach(async () => {
    await rm(dir, { recursive: true, force: true });
  });

  it("replaces the package directory and is then found as built", async () => {
    const assets = pathToFileURL(`${dir}/assets/`);
    const lockFile = pathToFileURL(`${dir}/assets.lock.json`);
    await writeFile(lockFile, JSON.stringify({ pob: { commit: COMMIT }, files: [ARCHIVE] }));
    expect(builtAssetsDirectory(lockFile, assets)).toBeNull();
    await installPackage(new Map([["stale.webp", new Uint8Array(1)]]), assets, DIR);
    const manifest = new TextEncoder().encode("{}");
    await installPackage(new Map([["assets-manifest.json", manifest]]), assets, DIR);
    expect(await readdir(join(dir, "assets", DIR))).toEqual(["assets-manifest.json"]);
    expect(await readdir(join(dir, "assets"))).toEqual([DIR]);
    expect(builtAssetsDirectory(lockFile, assets)).toBe(DIR);
  });
});
