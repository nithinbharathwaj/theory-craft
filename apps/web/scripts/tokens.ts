export type TokenValue = string | number | readonly (string | number)[];

export interface Token {
  readonly path: string;
  readonly type: string;
  readonly value: TokenValue;
}

const NON_TOKEN_GROUPS = new Set(["contrast"]);
const PROSE_TOKENS = new Set(["effect.noise", "motion.reduced"]);
const ALIAS = /^\{([^}]+)\}$/;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isTokenValue(value: unknown): value is TokenValue {
  if (typeof value === "string" || typeof value === "number") return true;
  return Array.isArray(value) && value.every((v) => typeof v === "string" || typeof v === "number");
}

function collect(node: Record<string, unknown>, path: readonly string[], inherited: string) {
  const own = node.$type;
  const type = typeof own === "string" ? own : inherited;
  if ("$value" in node) {
    const value = node.$value;
    if (!isTokenValue(value)) throw new Error(`token ${path.join(".")} has an invalid $value`);
    return [{ path: path.join("."), type, value }];
  }
  const tokens: Token[] = [];
  for (const [key, child] of Object.entries(node)) {
    if (key.startsWith("$") || !isRecord(child)) continue;
    if (path.length === 0 && NON_TOKEN_GROUPS.has(key)) continue;
    tokens.push(...collect(child, [...path, key], type));
  }
  return tokens;
}

export function flattenTokens(document: unknown): Token[] {
  if (!isRecord(document)) throw new Error("tokens.json must hold an object");
  const all = collect(document, [], "");
  const byPath = new Map(all.map((t) => [t.path, t]));
  const resolve = (token: Token, seen: ReadonlySet<string>): Token => {
    if (typeof token.value !== "string") return token;
    const alias = ALIAS.exec(token.value)?.[1];
    if (alias === undefined) return token;
    if (seen.has(alias)) throw new Error(`alias cycle at ${token.path}`);
    const target = byPath.get(alias);
    if (target === undefined) throw new Error(`token ${token.path} aliases unknown ${alias}`);
    return { ...token, value: resolve(target, new Set([...seen, token.path])).value };
  };
  return all.filter((t) => !PROSE_TOKENS.has(t.path)).map((t) => resolve(t, new Set()));
}

export function cssName(path: string): string {
  return `--tc-${path.replaceAll(".", "-")}`;
}

function quoteFamily(name: string | number): string {
  const text = String(name);
  return /^[a-z-]+$/.test(text) ? text : `"${text}"`;
}

export function cssValue(token: Token): string {
  const { type, value } = token;
  if (!Array.isArray(value)) return String(value);
  if (type === "fontFamily") return value.map(quoteFamily).join(", ");
  if (type === "cubicBezier") return `cubic-bezier(${value.join(", ")})`;
  throw new Error(`token ${token.path} has a list value of type ${type}`);
}

function durationMs(token: Token): number | undefined {
  if (token.type !== "duration" || typeof token.value !== "string") return undefined;
  const match = /^(\d+)ms$/.exec(token.value);
  return match?.[1] === undefined ? undefined : Number(match[1]);
}

const VAR_REFERENCE = /var\(\s*(--[\w-]+)/g;

export const RUNTIME_SELECTOR = "*, ::before, ::after";

export function runtimeVars(token: Token, tokenNames: ReadonlySet<string>): string[] {
  if (typeof token.value !== "string") return [];
  return [...token.value.matchAll(VAR_REFERENCE)]
    .map((match) => match[1] ?? "")
    .filter((name) => !tokenNames.has(name));
}

export function renderCss(tokens: readonly Token[], header: string): string {
  const fastToken = tokens.find((t) => t.path === "motion.duration.fast");
  const fast = fastToken === undefined ? undefined : durationMs(fastToken);
  if (fast === undefined) throw new Error("motion.duration.fast must be a duration in ms");
  const tokenNames = new Set(tokens.map((t) => cssName(t.path)));
  const isRuntime = (t: Token) => runtimeVars(t, tokenNames).length > 0;
  const declare = (t: Token) => `  ${cssName(t.path)}: ${cssValue(t)};`;
  const reduced = tokens
    .filter((t) => (durationMs(t) ?? 0) > fast)
    .map((t) => `${cssName(t.path)}: 0ms;`);
  return [
    `/* ${header} */`,
    ":root {",
    ...tokens.filter((t) => !isRuntime(t)).map(declare),
    "}",
    "",
    `${RUNTIME_SELECTOR} {`,
    ...tokens.filter(isRuntime).map(declare),
    "}",
    "",
    ':root[data-motion="reduce"] {',
    ...reduced.map((line) => `  ${line}`),
    "}",
    "",
    "@media (prefers-reduced-motion: reduce) {",
    "  :root:not([data-motion]) {",
    ...reduced.map((line) => `    ${line}`),
    "  }",
    "}",
    "",
  ].join("\n");
}

const HEX = /#[0-9a-f]{6}\b/gi;
const GRADIENT_GROUPS = ["effect.gradient.", "effect.aurora.", "effect.glow."];
const FLOOR_GROUPS = ["color.glass.", "color.backdrop."];

function isGradientToken(path: string): boolean {
  return path === "elevation.lift" || GRADIENT_GROUPS.some((group) => path.startsWith(group));
}

export function offPaletteHexes(tokens: readonly Token[]): string[] {
  const palette = new Set(
    tokens.flatMap((t) =>
      t.type === "color" && typeof t.value === "string" ? [t.value.toLowerCase()] : [],
    ),
  );
  return tokens.flatMap(({ path, value }) => {
    if (!isGradientToken(path) || typeof value !== "string") return [];
    return [...value.matchAll(HEX)]
      .map((match) => match[0].toLowerCase())
      .filter((hex) => !palette.has(hex))
      .map((hex) => `${path}: ${hex}`);
  });
}

export function floorsMissingFromContrast(document: unknown, tokens: readonly Token[]): string[] {
  const contrast = isRecord(document) ? document.contrast : undefined;
  const surfaces = isRecord(contrast) ? contrast.surfaces : undefined;
  const listed = new Set<unknown>(Array.isArray(surfaces) ? surfaces : []);
  return tokens
    .filter((t) => FLOOR_GROUPS.some((group) => t.path.startsWith(group)))
    .map((t) => t.path)
    .filter((path) => !listed.has(path));
}

export function renderTs(tokens: readonly Token[], header: string): string {
  const colours = tokens
    .filter((t) => t.type === "color")
    .map((t) => {
      const hex = typeof t.value === "string" ? /^#([0-9a-f]{6})$/i.exec(t.value)?.[1] : undefined;
      if (hex === undefined) throw new Error(`colour ${t.path} is not #rrggbb`);
      return `  "${t.path.replace(/^color\./, "")}": 0x${hex.toLowerCase()},`;
    });
  const numbers = tokens
    .filter((t) => t.type === "number")
    .map((t) => {
      if (typeof t.value !== "number") throw new Error(`number ${t.path} is not a number`);
      return `  "${t.path}": ${String(t.value)},`;
    });
  return [
    `// ${header}`,
    "export const COLOR = {",
    ...colours,
    "} as const;",
    "",
    "export const NUMBER = {",
    ...numbers,
    "} as const;",
    "",
  ].join("\n");
}
