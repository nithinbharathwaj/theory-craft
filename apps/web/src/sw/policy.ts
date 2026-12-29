import { isGameArt } from "./gameArt.ts";

export const SHELL = "index.html";
export const PRECACHE = "precache.json";
export const CACHE_PREFIX = "theory-craft-";

export type Route = "shell" | "cached" | "art" | "network";

export interface RequestInfo {
  readonly method: string;
  readonly mode: RequestMode;
  readonly url: string;
}

export function cacheName(version: string): string {
  return `${CACHE_PREFIX}${version}`;
}

export function routeFor({ method, mode, url }: RequestInfo, scope: string): Route {
  if (method !== "GET" || !url.startsWith(scope)) return "network";
  const path = new URL(url).pathname.slice(new URL(scope).pathname.length);
  if (mode === "navigate") {
    const last = path.split("/").at(-1) ?? "";
    return last.includes(".") ? "network" : "shell";
  }
  if (path === PRECACHE) return "network";
  return isGameArt(path) ? "art" : "cached";
}

const HASHED_DATA = /^data\/.+\.[0-9a-f]{16}\.[a-z]+$/;

export function reusable(path: string): boolean {
  return path.startsWith("assets/") || HASHED_DATA.test(path);
}

export function parsePrecache(value: unknown): readonly string[] {
  const items: readonly unknown[] = Array.isArray(value) ? value : [];
  const paths = items.filter((item) => typeof item === "string");
  if (!Array.isArray(value) || paths.length !== items.length) {
    throw new Error(`${PRECACHE} is not a list of paths`);
  }
  return paths;
}

export function isSkipWaiting(data: unknown): boolean {
  return (
    typeof data === "object" && data !== null && "type" in data && data.type === "skip-waiting"
  );
}

export function staleCaches(names: readonly string[], current: string): readonly string[] {
  return names.filter((name) => name.startsWith(CACHE_PREFIX) && name !== current);
}
