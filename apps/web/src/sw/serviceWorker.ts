import {
  PRECACHE,
  type Route,
  SHELL,
  cacheName,
  isSkipWaiting,
  parsePrecache,
  reusable,
  routeFor,
  staleCaches,
} from "./policy.ts";

declare const self: ServiceWorkerGlobalScope;

const VERSION = "__THEORY_CRAFT_PRECACHE_VERSION__";
const CACHE = cacheName(VERSION);
const scoped = (path: string) => new URL(path, self.registration.scope);

async function precache(): Promise<void> {
  const response = await fetch(scoped(PRECACHE), { cache: "no-store" });
  if (!response.ok) throw new Error(`${PRECACHE} answered ${String(response.status)}`);
  const body: unknown = await response.json();
  const cache = await caches.open(CACHE);
  await Promise.all(parsePrecache(body).map((path) => fill(cache, path)));
}

async function fill(cache: Cache, path: string): Promise<void> {
  const url = scoped(path);
  const kept = reusable(path) ? await caches.match(url, { ignoreVary: true }) : undefined;
  if (kept !== undefined) {
    await cache.put(url, kept);
    return;
  }
  const response = await fetch(url, { cache: "no-cache" });
  if (!response.ok) throw new Error(`${path} answered ${String(response.status)}`);
  await cache.put(url, response);
}

async function activate(): Promise<void> {
  const stale = staleCaches(await caches.keys(), CACHE);
  await Promise.all(stale.map((name) => caches.delete(name)));
  await self.clients.claim();
}

async function respond(request: Request, route: Exclude<Route, "network">): Promise<Response> {
  const cache = await caches.open(CACHE);
  const hit = await cache.match(route === "shell" ? scoped(SHELL).href : request, {
    ignoreVary: true,
  });
  if (hit !== undefined) return hit;
  const response = await fetch(request);
  if (route === "art" && response.ok) await cache.put(request, response.clone());
  return response;
}

self.addEventListener("install", (event) => {
  event.waitUntil(precache());
});

self.addEventListener("activate", (event) => {
  event.waitUntil(activate());
});

self.addEventListener("message", (event) => {
  if (isSkipWaiting(event.data)) event.waitUntil(self.skipWaiting());
});

self.addEventListener("fetch", (event) => {
  const route = routeFor(event.request, self.registration.scope);
  if (route === "network") return;
  event.respondWith(respond(event.request, route));
});
