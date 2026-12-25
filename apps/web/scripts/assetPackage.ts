import { randomUUID } from "node:crypto";
import { mkdir, rename, rm, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { zstdDecompressSync } from "node:zlib";

const BLOCK = 512;
const PLAIN_NAME = /^[A-Za-z0-9_-][A-Za-z0-9._-]*$/;

function field(header: Uint8Array, offset: number, length: number): string {
  const bytes = header.subarray(offset, offset + length);
  const end = bytes.indexOf(0);
  return new TextDecoder().decode(end === -1 ? bytes : bytes.subarray(0, end));
}

function checksumOk(header: Uint8Array): boolean {
  let sum = 0;
  header.forEach((byte, index) => {
    sum += index >= 148 && index < 156 ? 32 : byte;
  });
  return Number.parseInt(field(header, 148, 8).trim(), 8) === sum;
}

/** Unpack a `.tar.zst` asset package of plain files, as `cargo xtask assets` writes it. */
export function unpackPackage(zst: Uint8Array): Map<string, Uint8Array> {
  const tar = new Uint8Array(zstdDecompressSync(zst));
  const files = new Map<string, Uint8Array>();
  for (let at = 0; at + BLOCK <= tar.length;) {
    const header = tar.subarray(at, at + BLOCK);
    if (header.every((byte) => byte === 0)) return files;
    if (!checksumOk(header)) throw new Error(`entry at ${String(at)} has a bad checksum`);
    const name = field(header, 0, 100);
    const size = Number.parseInt(field(header, 124, 12).trim(), 8);
    at += BLOCK;
    if (header[156] !== 0x30 || !PLAIN_NAME.test(name)) {
      throw new Error(`entry ${name} is not allowed`);
    }
    if (!Number.isSafeInteger(size) || at + size > tar.length) {
      throw new Error(`entry ${name} runs past the archive`);
    }
    files.set(name, tar.slice(at, at + size));
    at += Math.ceil(size / BLOCK) * BLOCK;
  }
  throw new Error("the archive has no end marker");
}

/** Replace `<assets>/<directory>/` with `files`, so a reader never sees a half-written package. */
export async function installPackage(
  files: ReadonlyMap<string, Uint8Array>,
  assets: URL,
  directory: string,
): Promise<void> {
  const root = fileURLToPath(assets);
  const staging = `${root}.${randomUUID()}.tmp`;
  const target = `${root}${directory}`;
  try {
    await mkdir(staging, { recursive: true });
    for (const [name, bytes] of files) await writeFile(`${staging}/${name}`, bytes);
    await rm(target, { recursive: true, force: true });
    await rename(staging, target);
  } finally {
    await rm(staging, { recursive: true, force: true });
  }
}
