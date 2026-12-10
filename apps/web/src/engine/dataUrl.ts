export function dataUrl(
  path: string,
  base: string = import.meta.env.BASE_URL,
  location: string = globalThis.location.href,
): URL {
  if (path.startsWith("/") || /^[a-z]+:/i.test(path)) {
    throw new Error(`data path ${path} must be relative to the base path`);
  }
  return new URL(`${base.endsWith("/") ? base : `${base}/`}${path}`, location);
}
