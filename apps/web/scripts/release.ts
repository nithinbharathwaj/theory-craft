import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { z } from "zod";

import { type FetchBytes, type LockedFile, fetchLocked } from "./fetch-locked.ts";
import { listFiles } from "./precache.ts";

export const RELEASE_INDEX = "release.json";

const VERSIONED_DIRS = ["assets", "data"] as const;
const SEGMENT = "[A-Za-z0-9_-][A-Za-z0-9._-]*";
const VERSIONED_PATH = new RegExp(`^(${VERSIONED_DIRS.join("|")})(/${SEGMENT})+$`);
const COMMIT = z.string().regex(/^[0-9a-f]{40}$/);
const FilesSchema = z.record(z.string().regex(VERSIONED_PATH), z.string().regex(/^[0-9a-f]{64}$/));

export const ReleaseSchema = z.object({
  schema: z.literal("release.v1"),
  commit: COMMIT,
  files: FilesSchema,
  previous: z.object({ commit: COMMIT, files: FilesSchema }).nullable(),
});

export type Release = z.infer<typeof ReleaseSchema>;
export type ReleaseFiles = Release["files"];
export type PreviousRelease = NonNullable<Release["previous"]>;

export class ReleaseConflictError extends Error {
  override readonly name = "ReleaseConflictError";
}

export function sha256(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

export function versionedFiles(dist: URL): ReleaseFiles {
  const files: ReleaseFiles = {};
  for (const dir of VERSIONED_DIRS) {
    for (const path of listFiles(fileURLToPath(new URL(`${dir}/`, dist))).sort()) {
      files[`${dir}/${path}`] = sha256(readFileSync(new URL(`${dir}/${path}`, dist)));
    }
  }
  return files;
}

export function filesToCarry(
  own: Readonly<ReleaseFiles>,
  previous: PreviousRelease,
  site: URL,
): LockedFile[] {
  const carried: LockedFile[] = [];
  for (const [path, hash] of Object.entries(previous.files)) {
    const ours = own[path];
    if (ours === undefined) {
      carried.push({ path, url: new URL(path, site).href, sha256: hash });
    } else if (ours !== hash) {
      throw new ReleaseConflictError(
        `${path} changed since release ${previous.commit} but kept its name: a versioned path must never change its content`,
      );
    }
  }
  return carried;
}

export async function fetchPreviousRelease(
  site: URL,
  fetchIndex: (url: URL) => Promise<Response>,
): Promise<Release | null> {
  const url = new URL(RELEASE_INDEX, site);
  const response = await fetchIndex(url);
  if (response.status === 404) return null;
  if (!response.ok) throw new Error(`${url.href} answered ${String(response.status)}`);
  const body: unknown = await response.json();
  return ReleaseSchema.parse(body);
}

export interface WriteReleaseDeps {
  readonly dist: URL;
  readonly site: URL;
  readonly commit: string;
  readonly fetchIndex: (url: URL) => Promise<Response>;
  readonly fetchFile?: FetchBytes;
}

const CARRY_BATCH = 16;
const CARRY_TIMEOUT_MS = 60_000;

export async function writeRelease(deps: WriteReleaseDeps): Promise<Release> {
  const own = versionedFiles(deps.dist);
  const live = await fetchPreviousRelease(deps.site, deps.fetchIndex);
  const previous = live?.commit === deps.commit ? live.previous : live;
  const carried = previous === null ? [] : filesToCarry(own, previous, deps.site);
  for (let start = 0; start < carried.length; start += CARRY_BATCH) {
    await fetchLocked(carried.slice(start, start + CARRY_BATCH), deps.dist, {
      timeoutMs: CARRY_TIMEOUT_MS,
      ...(deps.fetchFile === undefined ? {} : { fetch: deps.fetchFile }),
    });
  }
  const release = ReleaseSchema.parse({
    schema: "release.v1",
    commit: deps.commit,
    files: own,
    previous: previous === null ? null : { commit: previous.commit, files: previous.files },
  });
  writeFileSync(new URL(RELEASE_INDEX, deps.dist), `${JSON.stringify(release, null, 2)}\n`);
  return release;
}
