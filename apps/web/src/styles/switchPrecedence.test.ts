import { describe, expect, it } from "vitest";

const sheets = import.meta.glob<string>("/src/**/*.css", {
  query: "?raw",
  import: "default",
  eager: true,
});

const FALLBACKS = [
  ["(prefers-reduced-motion: reduce)", ":root:not([data-motion])"],
  ["(prefers-reduced-transparency: reduce)", ":root:not([data-glass])"],
] as const;

function unscopedSelectors(css: string, query: string, scope: string): string[] {
  const found: string[] = [];
  let start = css.indexOf(`@media ${query} {`);
  while (start >= 0) {
    const end = css.indexOf("\n}\n", start);
    const body = css.slice(start, end < 0 ? undefined : end);
    for (const line of body.split("\n").slice(1)) {
      if (/^ {2}\S.*[{,]$/.test(line) && !line.trimStart().startsWith(scope))
        found.push(line.trim());
    }
    start = css.indexOf(`@media ${query} {`, start + 1);
  }
  return found;
}

describe("stylesheets", () => {
  it("finds the stylesheets", () => {
    expect(Object.keys(sheets).length).toBeGreaterThan(5);
  });

  it.each(FALLBACKS)("scope every %s rule to %s so the html switch wins", (query, scope) => {
    const unscoped = Object.entries(sheets).flatMap(([path, css]) =>
      unscopedSelectors(css, query, scope).map((selector) => `${path}: ${selector}`),
    );

    expect(unscoped).toEqual([]);
  });
});
