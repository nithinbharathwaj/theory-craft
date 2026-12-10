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

export function renderCss(tokens: readonly Token[], header: string): string {
  const fastToken = tokens.find((t) => t.path === "motion.duration.fast");
  const fast = fastToken === undefined ? undefined : durationMs(fastToken);
  if (fast === undefined) throw new Error("motion.duration.fast must be a duration in ms");
  const declarations = tokens.map((t) => `  ${cssName(t.path)}: ${cssValue(t)};`);
  const reduced = tokens
    .filter((t) => (durationMs(t) ?? 0) > fast)
    .map((t) => `    ${cssName(t.path)}: 0ms;`);
  return [
    `/* ${header} */`,
    ":root {",
    ...declarations,
    "}",
    "",
    "@media (prefers-reduced-motion: reduce) {",
    "  :root {",
    ...reduced,
    "  }",
    "}",
    "",
  ].join("\n");
}

export function renderTs(tokens: readonly Token[], header: string): string {
  const colours = tokens
    .filter((t) => t.type === "color")
    .map((t) => {
      const hex = typeof t.value === "string" ? /^#([0-9a-f]{6})$/i.exec(t.value)?.[1] : undefined;
      if (hex === undefined) throw new Error(`colour ${t.path} is not #rrggbb`);
      return `  "${t.path.replace(/^color\./, "")}": 0x${hex.toLowerCase()},`;
    });
  return [`// ${header}`, "export const COLOR = {", ...colours, "} as const;", ""].join("\n");
}
