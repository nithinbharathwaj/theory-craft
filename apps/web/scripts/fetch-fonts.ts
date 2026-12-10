import { createHash } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";

interface LockedFile {
  readonly path: string;
  readonly url: string;
  readonly sha256: string;
}

const FETCH_TIMEOUT_MS = 60_000;
const lockFile = new URL("../fonts.lock.json", import.meta.url);
const fontsDir = new URL("../public/fonts/", import.meta.url);

function parseEntry(entry: unknown, index: number): LockedFile {
  const where = `fonts.lock.json file ${String(index)}`;
  if (typeof entry !== "object" || entry === null) throw new Error(`${where} is not an object`);
  if (!("path" in entry && "url" in entry && "sha256" in entry)) {
    throw new Error(`${where} needs path, url and sha256`);
  }
  const { path, url, sha256: hash } = entry;
  if (typeof path !== "string" || typeof url !== "string" || typeof hash !== "string") {
    throw new Error(`${where} has a field that is not a string`);
  }
  if (path.includes("..") || path.startsWith("/")) throw new Error(`${where} path escapes`);
  return { path, url, sha256: hash };
}

function parseLock(document: unknown): LockedFile[] {
  if (typeof document !== "object" || document === null || !("files" in document)) {
    throw new Error("fonts.lock.json has no files list");
  }
  const { files } = document;
  if (!Array.isArray(files)) throw new Error("fonts.lock.json files is not a list");
  return files.map((entry: unknown, index) => parseEntry(entry, index));
}

function sha256(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

async function readIfPresent(file: string): Promise<Uint8Array | undefined> {
  try {
    return await readFile(file);
  } catch (err: unknown) {
    if (err instanceof Error && "code" in err && err.code === "ENOENT") return undefined;
    throw err;
  }
}

async function ensure(file: LockedFile): Promise<void> {
  const target = fileURLToPath(new URL(file.path, fontsDir));
  const existing = await readIfPresent(target);
  if (existing !== undefined && sha256(existing) === file.sha256) return;
  const response = await fetch(file.url, { signal: AbortSignal.timeout(FETCH_TIMEOUT_MS) });
  if (!response.ok) throw new Error(`${file.url} answered ${String(response.status)}`);
  const bytes = new Uint8Array(await response.arrayBuffer());
  const actual = sha256(bytes);
  if (actual !== file.sha256)
    throw new Error(`${file.path}: sha256 ${actual} is not the pinned one`);
  await mkdir(dirname(target), { recursive: true });
  await writeFile(target, bytes);
}

const files = parseLock(JSON.parse(await readFile(lockFile, "utf8")));
await Promise.all(files.map(ensure));
