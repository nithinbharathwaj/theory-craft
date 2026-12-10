import { createHash, randomUUID } from "node:crypto";
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { dirname, isAbsolute, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export interface LockedFile {
  readonly path: string;
  readonly url: string;
  readonly sha256: string;
}

export type FetchBytes = (url: string, timeoutMs: number) => Promise<Uint8Array>;

const SAFE_PATH = /^[A-Za-z0-9._-]+(\/[A-Za-z0-9._-]+)*$/;

function parseEntry(entry: unknown, where: string): LockedFile {
  if (typeof entry !== "object" || entry === null) throw new Error(`${where} is not an object`);
  if (!("path" in entry && "url" in entry && "sha256" in entry)) {
    throw new Error(`${where} needs path, url and sha256`);
  }
  const { path, url, sha256: hash } = entry;
  if (typeof path !== "string" || typeof url !== "string" || typeof hash !== "string") {
    throw new Error(`${where} has a field that is not a string`);
  }
  if (!SAFE_PATH.test(path) || path.split("/").some((part) => part === "." || part === "..")) {
    throw new Error(`${where} path escapes`);
  }
  if (!/^[0-9a-f]{64}$/.test(hash)) throw new Error(`${where} sha256 is not 64 hex digits`);
  return { path, url, sha256: hash };
}

export function parseLockedFiles(document: unknown, lockName: string): LockedFile[] {
  if (typeof document !== "object" || document === null || !("files" in document)) {
    throw new Error(`${lockName} has no files list`);
  }
  const { files } = document;
  if (!Array.isArray(files)) throw new Error(`${lockName} files is not a list`);
  return files.map((entry: unknown, index) =>
    parseEntry(entry, `${lockName} file ${String(index)}`),
  );
}

export async function readJson(file: URL): Promise<unknown> {
  const document: unknown = JSON.parse(await readFile(file, "utf8"));
  return document;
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

export const fetchBytes: FetchBytes = async (url, timeoutMs) => {
  const response = await fetch(url, { signal: AbortSignal.timeout(timeoutMs) });
  if (!response.ok) throw new Error(`${url} answered ${String(response.status)}`);
  return new Uint8Array(await response.arrayBuffer());
};

export interface FetchLockedOptions {
  readonly timeoutMs: number;
  readonly fetch?: FetchBytes;
}

function targetPath(dir: URL, path: string): string {
  const root = fileURLToPath(dir);
  const target = resolve(root, path);
  const inside = relative(root, target);
  if (inside === "" || isAbsolute(inside) || inside.startsWith("..")) {
    throw new Error(`${path} escapes ${root}`);
  }
  return target;
}

async function writeAtomically(target: string, bytes: Uint8Array): Promise<void> {
  await mkdir(dirname(target), { recursive: true });
  const temporary = join(dirname(target), `.${randomUUID()}.tmp`);
  try {
    await writeFile(temporary, bytes);
    await rename(temporary, target);
  } catch (err: unknown) {
    await rm(temporary, { force: true });
    throw err;
  }
}

async function ensure(file: LockedFile, dir: URL, options: FetchLockedOptions): Promise<void> {
  const target = targetPath(dir, file.path);
  const existing = await readIfPresent(target);
  if (existing !== undefined && sha256(existing) === file.sha256) return;
  const bytes = await (options.fetch ?? fetchBytes)(file.url, options.timeoutMs);
  const actual = sha256(bytes);
  if (actual !== file.sha256) {
    throw new Error(`${file.path}: sha256 ${actual} is not the pinned one`);
  }
  await writeAtomically(target, bytes);
}

export async function fetchLocked(
  files: readonly LockedFile[],
  dir: URL,
  options: FetchLockedOptions,
): Promise<void> {
  await Promise.all(files.map((file) => ensure(file, dir, options)));
}
